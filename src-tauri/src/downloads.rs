//! Downloads manager (Stage 11, D-024). The engine replaces WebView2's flyout with events; this module keeps
//! each profile's list in its `nova.db`, emits changes to the UI and runs the panel's commands.
//! Files are saved where WebView2 puts them (the user's Downloads folder); Windows applies Mark-of-the-Web
//! and SmartScreen as usual. NOVA never deletes a downloaded file.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use nova_data::downloads::{self, Download, DownloadStatus};
use nova_engine::{DownloadAction, DownloadState, EngineEvent, ViewId};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::bridge;
use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};

pub const CHANGED_EVENT: &str = "downloads://changed";

/// A change for the UI: the profile it belongs to, the entry, and whether it just started (shows the notice).
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DownloadChange {
    pub profile_id: Uuid,
    pub download: Download,
    pub started: bool,
}

/// Running downloads: engine id → (profile, row id).
#[derive(Default)]
pub struct DlState {
    running: Mutex<HashMap<u64, (Uuid, i64)>>,
}

impl DlState {
    fn get(&self, engine: u64) -> Option<(Uuid, i64)> {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).get(&engine).copied()
    }
    fn engine_id(&self, profile: Uuid, row: i64) -> Option<u64> {
        let m = self.running.lock().unwrap_or_else(|e| e.into_inner());
        m.iter().find(|(_, v)| **v == (profile, row)).map(|(k, _)| *k)
    }
    fn set(&self, engine: u64, v: Option<(Uuid, i64)>) {
        let mut m = self.running.lock().unwrap_or_else(|e| e.into_inner());
        match v {
            Some(v) => m.insert(engine, v),
            None => m.remove(&engine),
        };
    }
}

/// Startup: entries left running by the previous run are marked failed ("shutdown").
pub fn start(app: &AppHandle) {
    let core = app.state::<AppCore>();
    for p in core.profiles().unwrap_or_default() {
        if let Ok(db) = core.profile_db(p.id) {
            if let Err(e) = downloads::mark_interrupted(&db) {
                tracing::warn!(error = %e, "downloads: could not close old entries");
            }
        }
    }
}

fn profile_of(app: &AppHandle, view: ViewId) -> Option<Uuid> {
    let core = app.state::<AppCore>();
    let b = core.browser();
    b.strip
        .tab_for_view(view)
        .map(|t| t.profile)
        .or_else(|| b.current_profile())
        .or_else(|| core.default_profile().ok())
}

/// Maps the engine's state and reason to the list's status.
pub fn status_of(state: DownloadState, reason: &str) -> DownloadStatus {
    match (state, reason) {
        (DownloadState::Completed, _) => DownloadStatus::Completed,
        (DownloadState::InProgress, _) => DownloadStatus::InProgress,
        (DownloadState::Interrupted, "paused") => DownloadStatus::Paused,
        (DownloadState::Interrupted, "canceled") => DownloadStatus::Canceled,
        (DownloadState::Interrupted, _) => DownloadStatus::Failed,
    }
}

fn emit(app: &AppHandle, profile_id: Uuid, download: Download, started: bool) {
    let _ = app.emit_to("main", CHANGED_EVENT, DownloadChange { profile_id, download, started });
}

/// Handles download events (main thread). Returns true when the event was a download event.
pub fn on_event(app: &AppHandle, ev: &EngineEvent) -> bool {
    let st = app.state::<DlState>();
    let core = app.state::<AppCore>();
    match ev {
        EngineEvent::DownloadStarted { view, id, url, path, mime, total } => {
            let Some(profile) = profile_of(app, *view) else { return true };
            match core
                .profile_db(profile)
                .map_err(|e| e.message)
                .and_then(|db| downloads::start(&db, url, path, mime, *total).map_err(|e| e.to_string()))
            {
                Ok(d) => {
                    tracing::info!(row = d.id, total = ?total, "download started");
                    st.set(*id, Some((profile, d.id)));
                    emit(app, profile, d, true);
                }
                Err(e) => tracing::error!(error = %e, "download could not be recorded"),
            }
            true
        }
        EngineEvent::DownloadProgress { id, received, total } => {
            if let Some((profile, row)) = st.get(*id) {
                if let Ok(db) = core.profile_db(profile) {
                    let _ = downloads::progress(&db, row, *received, *total);
                    if let Ok(Some(d)) = downloads::get(&db, row) {
                        emit(app, profile, d, false);
                    }
                }
            }
            true
        }
        EngineEvent::DownloadStateChanged { id, state, reason, received, path } => {
            if let Some((profile, row)) = st.get(*id) {
                let status = status_of(*state, reason);
                if !status.is_active() {
                    st.set(*id, None);
                }
                let reason =
                    if matches!(status, DownloadStatus::Paused | DownloadStatus::Canceled) { "none" } else { reason };
                if let Ok(db) = core.profile_db(profile) {
                    match downloads::set_state(&db, row, status, reason, *received, path) {
                        Ok(Some(d)) => {
                            tracing::info!(row, ?status, reason, "download state");
                            emit(app, profile, d, false);
                        }
                        Ok(None) => {}
                        Err(e) => tracing::error!(error = %e, "download state not saved"),
                    }
                }
            }
            true
        }
        _ => false,
    }
}

#[tauri::command]
pub async fn downloads_list(core: State<'_, AppCore>, profile_id: Uuid) -> AppResult<Vec<Download>> {
    let db = core.profile_db(profile_id)?;
    Ok(downloads::list(&db)?)
}

#[derive(Debug, Clone, Copy, serde::Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum DownloadCommand {
    Pause,
    Resume,
    Cancel,
}

#[tauri::command]
pub async fn download_control(
    app: AppHandle,
    st: State<'_, DlState>,
    profile_id: Uuid,
    id: i64,
    command: DownloadCommand,
) -> AppResult<()> {
    let engine = st
        .engine_id(profile_id, id)
        .ok_or_else(|| AppError::new(ErrorCode::Conflict, "This download is no longer running."))?;
    let action = match command {
        DownloadCommand::Pause => DownloadAction::Pause,
        DownloadCommand::Resume => DownloadAction::Resume,
        DownloadCommand::Cancel => DownloadAction::Cancel,
    };
    bridge::call(&app, move |h| h.download_action(engine, action)).await?.map_err(|e| match e {
        nova_engine::EngineError::WebView2(m) if m.contains("cannot be resumed") => {
            AppError::new(ErrorCode::Conflict, "The server does not allow resuming this download.")
        }
        other => other.into(),
    })
}

fn finished_file(core: &AppCore, profile_id: Uuid, id: i64) -> AppResult<String> {
    let db = core.profile_db(profile_id)?;
    let d = downloads::get(&db, id)?.ok_or_else(|| AppError::new(ErrorCode::NotFound, "download not found"))?;
    if d.status != DownloadStatus::Completed {
        return Err(AppError::new(ErrorCode::Conflict, "The download has not finished."));
    }
    if !Path::new(&d.path).is_file() {
        return Err(AppError::new(ErrorCode::NotFound, "The file was moved or deleted."));
    }
    Ok(d.path)
}

/// Opens a finished download with its default program (Windows asks for confirmation of downloaded
/// executables through Mark-of-the-Web / SmartScreen).
#[tauri::command]
pub async fn download_open(core: State<'_, AppCore>, profile_id: Uuid, id: i64) -> AppResult<()> {
    let path = finished_file(&core, profile_id, id)?;
    shell_execute(None, &path)
}

/// Opens Explorer with the file selected.
#[tauri::command]
pub async fn download_show(core: State<'_, AppCore>, profile_id: Uuid, id: i64) -> AppResult<()> {
    let db = core.profile_db(profile_id)?;
    let d = downloads::get(&db, id)?.ok_or_else(|| AppError::new(ErrorCode::NotFound, "download not found"))?;
    let p = Path::new(&d.path);
    if p.is_file() {
        shell_execute(Some("explorer.exe"), &format!("/select,\"{}\"", d.path))
    } else if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
        shell_execute(None, &dir.to_string_lossy())
    } else {
        Err(AppError::new(ErrorCode::NotFound, "The folder no longer exists."))
    }
}

/// Removes an entry from the list (the file stays). A running download is cancelled first.
#[tauri::command]
pub async fn download_remove(
    app: AppHandle,
    core: State<'_, AppCore>,
    st: State<'_, DlState>,
    profile_id: Uuid,
    id: i64,
) -> AppResult<()> {
    if let Some(engine) = st.engine_id(profile_id, id) {
        st.set(engine, None);
        let _ = bridge::call(&app, move |h| h.download_action(engine, DownloadAction::Cancel)).await;
    }
    let db = core.profile_db(profile_id)?;
    Ok(downloads::remove(&db, id)?)
}

#[tauri::command]
pub async fn downloads_clear(core: State<'_, AppCore>, profile_id: Uuid) -> AppResult<usize> {
    let db = core.profile_db(profile_id)?;
    Ok(downloads::clear_finished(&db)?)
}

pub(crate) fn shell_execute(program: Option<&str>, arg: &str) -> AppResult<()> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (file, params) = match program {
        Some(p) => (HSTRING::from(p), Some(HSTRING::from(arg))),
        None => (HSTRING::from(arg), None),
    };
    // SAFETY: plain Win32 call with valid, NUL-terminated strings that outlive it.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &file,
            params.as_ref().map(|p| PCWSTR(p.as_ptr())).unwrap_or(PCWSTR::null()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value > 32 on success.
    if r.0 as isize > 32 {
        Ok(())
    } else {
        tracing::warn!(code = r.0 as isize, "ShellExecute failed");
        Err(AppError::new(ErrorCode::Internal, "Windows could not open the file."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert_eq!(status_of(DownloadState::Interrupted, "paused"), DownloadStatus::Paused);
        assert_eq!(status_of(DownloadState::Interrupted, "canceled"), DownloadStatus::Canceled);
        assert_eq!(status_of(DownloadState::Interrupted, "network"), DownloadStatus::Failed);
        assert_eq!(status_of(DownloadState::Completed, "none"), DownloadStatus::Completed);
        assert_eq!(status_of(DownloadState::InProgress, "none"), DownloadStatus::InProgress);
    }
}
