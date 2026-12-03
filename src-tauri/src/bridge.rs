//! Bridge between async IPC commands (Tokio threads) and the engine host, which must live on the UI thread.
//!
//! The `EngineHost` is stored in a thread-local of the main thread. Commands send closures there with
//! `run_on_main_thread` and wait for the result; engine events are forwarded to the UI as Tauri events.

use std::cell::RefCell;
use std::time::Duration;

use nova_engine::{EngineEvent, EngineHost, ViewId};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::HWND;

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};

thread_local! {
    static HOST: RefCell<Option<EngineHost>> = const { RefCell::new(None) };
}

pub const VIEW_EVENT: &str = "view://event";

/// Engine events as the UI sees them.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum ViewEvent {
    Ready { view: ViewId },
    CreateFailed { view: ViewId },
    Loading { view: ViewId, url: String },
    Loaded { view: ViewId, success: bool, http_status: i32 },
    UrlChanged { view: ViewId, url: String },
    History { view: ViewId, can_go_back: bool, can_go_forward: bool },
    TitleChanged { view: ViewId, title: String },
    Blocked { view: ViewId, url: String, reason: String },
    NewWindowRequested { view: ViewId, url: String },
    Crashed { view: ViewId },
}

impl From<&EngineEvent> for ViewEvent {
    fn from(e: &EngineEvent) -> Self {
        match e.clone() {
            EngineEvent::Ready { view } => Self::Ready { view },
            EngineEvent::CreateFailed { view, .. } => Self::CreateFailed { view },
            EngineEvent::NavigationStarting { view, url } => Self::Loading { view, url },
            EngineEvent::NavigationCompleted { view, success, http_status } => {
                Self::Loaded { view, success, http_status }
            }
            EngineEvent::SourceChanged { view, url } => Self::UrlChanged { view, url },
            EngineEvent::HistoryChanged { view, can_go_back, can_go_forward } => {
                Self::History { view, can_go_back, can_go_forward }
            }
            EngineEvent::TitleChanged { view, title } => Self::TitleChanged { view, title },
            EngineEvent::NavigationBlocked { view, url, reason } => Self::Blocked { view, url, reason: reason.into() },
            EngineEvent::NewWindowRequested { view, url } => Self::NewWindowRequested { view, url },
            EngineEvent::ProcessFailed { view, .. } => Self::Crashed { view },
            // Internal tripwire; already logged by the engine. The UI has nothing to show for it.
            EngineEvent::WebMessageDropped { view } => {
                Self::Blocked { view, url: String::new(), reason: "web-message".into() }
            }
        }
    }
}

/// Debug-only tap so the self-test can observe raw engine events.
#[cfg(debug_assertions)]
pub static EVENT_TAP: std::sync::Mutex<Option<std::sync::mpsc::Sender<EngineEvent>>> = std::sync::Mutex::new(None);

/// Creates the host. Must run on the main thread (Tauri `setup`).
pub fn install(app: AppHandle, env: ICoreWebView2Environment, parent: HWND) {
    let sink_app = app.clone();
    let host = EngineHost::new(env, parent, move |ev: EngineEvent| {
        if let EngineEvent::CreateFailed { view, .. } = &ev {
            sink_app.state::<AppCore>().unregister_view(*view);
        }
        #[cfg(debug_assertions)]
        if let Some(tx) = EVENT_TAP.lock().ok().and_then(|g| g.clone()) {
            let _ = tx.send(ev.clone());
        }
        let _ = sink_app.emit_to("main", VIEW_EVENT, ViewEvent::from(&ev));
    });
    HOST.with(|h| *h.borrow_mut() = Some(host));
}

/// Runs `f` with the host on the main thread and returns its result. Never call from the main thread.
pub async fn call<R: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&EngineHost) -> R + Send + 'static,
) -> AppResult<R> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let r = HOST.with(|h| h.borrow().as_ref().map(f));
        let _ = tx.send(r);
    })
    .map_err(|e| AppError::internal("run_on_main_thread", e))?;
    let r = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(15)))
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Engine, "The browser engine did not respond."))?;
    r.ok_or_else(|| AppError::new(ErrorCode::Engine, "The browser engine is not running."))
}

/// For code already on the main thread (window events, shutdown).
pub fn with_host_on_main<R>(f: impl FnOnce(&EngineHost) -> R) -> Option<R> {
    HOST.with(|h| h.borrow().as_ref().map(f))
}

/// Closes every content view before the window and environment go away (main thread).
pub fn shutdown_on_main() {
    HOST.with(|h| {
        if let Some(host) = h.borrow_mut().take() {
            host.close_all();
        }
    });
}
