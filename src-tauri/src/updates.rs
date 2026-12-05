//! Update check (D-030). Once a day, and when asked in Settings → Inne, NOVA reads the newest release of its own
//! GitHub repository (one HTTPS GET through WinHTTP, generic user agent, no cookies, nothing about the user) and
//! tells the interface when a newer version exists. Installing stays the user's step: the setup program is
//! downloaded in a tab like any other file, and Windows runs it only when the user opens it.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};

const LATEST: &str = "https://api.github.com/repos/Pietereq/nova-browser/releases/latest";
const RELEASES: &str = "https://github.com/Pietereq/nova-browser/releases/";
pub const UPDATE_EVENT: &str = "updates://available";

#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateInfo {
    pub current: String,
    /// Newest published version, without the leading `v`.
    pub latest: Option<String>,
    pub newer: bool,
    /// Release page (notes) and the setup program, both on github.com under NOVA's repository.
    pub page_url: Option<String>,
    pub installer_url: Option<String>,
    /// Unix seconds of the last finished check.
    #[ts(type = "number | null")]
    pub checked_at: Option<i64>,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct UpdateState(Mutex<UpdateInfo>);

/// `x.y.z` (an optional `v` in front, anything after `-` ignored) as numbers; `None` when it is not a version.
pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let r = (it.next()??, it.next().unwrap_or(Some(0))?, it.next().unwrap_or(Some(0))?);
    it.next().is_none().then_some(r)
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(l), Some(c)) if l > c)
}

/// Reads GitHub's answer. Only addresses under NOVA's own release pages are kept.
pub fn parse_release(json: &[u8], current: &str) -> Result<UpdateInfo, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no tag_name")?;
    let latest = parse_version(tag).map(|(a, b, c)| format!("{a}.{b}.{c}")).ok_or("not a version tag")?;
    let ours = |u: &str| u.starts_with(RELEASES).then(|| u.to_string());
    let page_url = v["html_url"].as_str().and_then(ours);
    let installer_url = v["assets"].as_array().and_then(|a| {
        a.iter().filter_map(|x| x["browser_download_url"].as_str()).find(|u| u.ends_with("-setup.exe")).and_then(ours)
    });
    Ok(UpdateInfo {
        current: current.into(),
        newer: is_newer(&latest, current),
        latest: Some(latest),
        page_url,
        installer_url,
        checked_at: None,
        error: None,
    })
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// One check (blocking). Stores and returns the result; tells the UI when a newer version appeared.
pub fn check(app: &AppHandle) -> UpdateInfo {
    let current = app.package_info().version.to_string();
    let mut info = match crate::os::https_get(LATEST, 512 * 1024).and_then(|b| parse_release(&b, &current)) {
        Ok(i) => i,
        Err(e) => {
            tracing::warn!(error = %e, "update check failed");
            UpdateInfo { current: current.clone(), error: Some(e), ..Default::default() }
        }
    };
    info.checked_at = Some(now());
    let st = app.state::<UpdateState>();
    let was = st.0.lock().unwrap_or_else(|e| e.into_inner()).latest.clone();
    *st.0.lock().unwrap_or_else(|e| e.into_inner()) = info.clone();
    if info.newer && was != info.latest {
        tracing::info!(latest = ?info.latest, "newer version available");
        let _ = app.emit_to("main", UPDATE_EVENT, info.clone());
    }
    info
}

/// Daily check in the background while it is switched on (first one a minute after start).
pub fn start(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if a.state::<AppCore>().settings().updates.check {
                check(&a);
            }
            std::thread::sleep(Duration::from_secs(24 * 3600));
        }
    });
}

#[tauri::command]
pub async fn update_status(app: AppHandle, st: State<'_, UpdateState>) -> AppResult<UpdateInfo> {
    let mut i = st.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    i.current = app.package_info().version.to_string();
    Ok(i)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> AppResult<UpdateInfo> {
    tauri::async_runtime::spawn_blocking(move || check(&app)).await.map_err(|e| AppError::internal("join", e))
}

/// Opens NOVA's data folder in Explorer (Settings → Inne).
#[tauri::command]
pub async fn app_open_data_folder(core: State<'_, AppCore>) -> AppResult<()> {
    let dir = core.paths.root.clone();
    if !dir.is_dir() {
        return Err(AppError::new(ErrorCode::NotFound, "The data folder does not exist."));
    }
    crate::downloads::shell_execute(None, &dir.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v2.10.0", "2.9.3"));
        assert!(is_newer("2.1.1", "2.1.0"));
        assert!(!is_newer("v2.1.0", "2.1.0"));
        assert!(!is_newer("2.0.9", "2.1.0"));
        assert!(!is_newer("nightly", "2.1.0"));
        assert_eq!(parse_version("v3"), Some((3, 0, 0)));
        assert_eq!(parse_version("2.2.0-beta.1"), Some((2, 2, 0)));
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn release_answer_keeps_only_our_addresses() {
        let json = br#"{"tag_name":"v2.2.0","html_url":"https://github.com/Pietereq/nova-browser/releases/tag/v2.2.0",
          "assets":[{"browser_download_url":"https://github.com/Pietereq/nova-browser/releases/download/v2.2.0/NOVA-Browser-2.2.0-setup.exe.sha256"},
                    {"browser_download_url":"https://github.com/Pietereq/nova-browser/releases/download/v2.2.0/NOVA-Browser-2.2.0-setup.exe"}]}"#;
        let i = parse_release(json, "2.1.0").unwrap();
        assert!(i.newer);
        assert_eq!(i.latest.as_deref(), Some("2.2.0"));
        assert!(i.installer_url.unwrap().ends_with("NOVA-Browser-2.2.0-setup.exe"));
        let evil = br#"{"tag_name":"v9.0.0","html_url":"https://evil.example/x","assets":[{"browser_download_url":"https://evil.example/NOVA-setup.exe"}]}"#;
        let i = parse_release(evil, "2.1.0").unwrap();
        assert!(i.page_url.is_none() && i.installer_url.is_none());
        assert!(parse_release(b"{}", "2.1.0").is_err());
    }
}
