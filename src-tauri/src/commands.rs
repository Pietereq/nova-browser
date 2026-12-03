//! IPC commands. Thin by design: convert and validate input, call `AppCore` / the engine bridge, map errors.
//! Only the UI webview can call these (capabilities/ui.json); web content runs outside Tauri entirely.

use nova_data::profiles::Profile;
use nova_data::settings::Settings;
use nova_engine::ViewId;
use serde::Deserialize;
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::bridge;
use crate::core::{AppCore, AppInfo, CssRect};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::logging::sanitize_ui_message;
use crate::window_chrome::{self, CaptionRects};

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiLogLevel {
    Error,
    Warn,
    Info,
}

fn scale_factor(app: &AppHandle) -> AppResult<f64> {
    app.get_webview_window("main")
        .ok_or_else(|| AppError::new(ErrorCode::Internal, "main window missing"))?
        .scale_factor()
        .map_err(|e| AppError::internal("scale_factor", e))
}

#[tauri::command]
pub async fn app_info(core: State<'_, AppCore>) -> AppResult<AppInfo> {
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        webview2_version: tauri::webview_version().unwrap_or_else(|_| "unknown".into()),
        data_dir: core.paths.root.display().to_string(),
        log_dir: core.paths.logs.display().to_string(),
        settings_recovered: core.settings_recovered,
    })
}

#[tauri::command]
pub async fn ui_ready(core: State<'_, AppCore>) -> AppResult<()> {
    core.set_ui_ready();
    tracing::info!("UI ready");
    Ok(())
}

#[tauri::command]
pub async fn log_from_ui(level: UiLogLevel, message: String) -> AppResult<()> {
    let msg = sanitize_ui_message(&message);
    match level {
        UiLogLevel::Error => tracing::error!(target: "ui", "{msg}"),
        UiLogLevel::Warn => tracing::warn!(target: "ui", "{msg}"),
        UiLogLevel::Info => tracing::info!(target: "ui", "{msg}"),
    }
    Ok(())
}

#[tauri::command]
pub async fn settings_get(core: State<'_, AppCore>) -> AppResult<Settings> {
    Ok(core.settings())
}

#[tauri::command]
pub async fn settings_update(core: State<'_, AppCore>, patch: serde_json::Value) -> AppResult<Settings> {
    core.update_settings(&patch)
}

#[tauri::command]
pub async fn profiles_list(core: State<'_, AppCore>) -> AppResult<Vec<Profile>> {
    core.profiles()
}

#[tauri::command]
pub async fn profile_create(core: State<'_, AppCore>, name: String, color: Option<String>) -> AppResult<Profile> {
    core.create_profile(&name, color.as_deref())
}

#[tauri::command]
pub async fn profile_rename(core: State<'_, AppCore>, id: Uuid, name: String) -> AppResult<Profile> {
    core.rename_profile(&id, &name)
}

#[tauri::command]
pub async fn profile_delete(core: State<'_, AppCore>, id: Uuid) -> AppResult<Profile> {
    core.delete_profile(&id)
}

/// Opens a content view for address-bar text (URL, host or search) in a profile, at a UI rectangle.
#[tauri::command]
pub async fn view_create(
    app: AppHandle,
    core: State<'_, AppCore>,
    input: String,
    profile_id: Option<Uuid>,
    rect: CssRect,
) -> AppResult<ViewId> {
    let url = core.resolve_input(&input)?;
    let (pid, spec) = core.profile_for_view(profile_id)?;
    let bounds = rect.to_physical(scale_factor(&app)?)?;
    let view = bridge::call(&app, move |h| h.create_view(&spec, &url, bounds, true)).await??;
    core.register_view(view, pid);
    Ok(view)
}

#[tauri::command]
pub async fn view_navigate(app: AppHandle, core: State<'_, AppCore>, view: ViewId, input: String) -> AppResult<()> {
    let url = core.resolve_input(&input)?;
    Ok(bridge::call(&app, move |h| h.navigate(view, &url)).await??)
}

#[tauri::command]
pub async fn view_close(app: AppHandle, core: State<'_, AppCore>, view: ViewId) -> AppResult<()> {
    bridge::call(&app, move |h| h.close(view)).await??;
    core.unregister_view(view);
    Ok(())
}

#[tauri::command]
pub async fn view_set_bounds(app: AppHandle, view: ViewId, rect: CssRect) -> AppResult<()> {
    let bounds = rect.to_physical(scale_factor(&app)?)?;
    Ok(bridge::call(&app, move |h| h.set_bounds(view, bounds)).await??)
}

/// Reports where the UI draws the caption buttons (`None` when the layout shows none).
#[tauri::command]
pub async fn window_set_caption_buttons(app: AppHandle, rects: Option<CaptionRects>) -> AppResult<()> {
    let scale = scale_factor(&app)?;
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(window_chrome::set_buttons(rects, scale));
    })
    .map_err(|e| AppError::internal("run_on_main_thread", e))?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(std::time::Duration::from_secs(5)))
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Internal, "window did not respond"))?
}

#[tauri::command]
pub async fn view_set_visible(app: AppHandle, view: ViewId, visible: bool) -> AppResult<()> {
    Ok(bridge::call(&app, move |h| h.set_visible(view, visible)).await??)
}
