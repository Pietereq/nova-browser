//! Bridge between async IPC commands (Tokio threads) and the engine host, which must live on the UI thread.
//!
//! The `EngineHost` is stored in a thread-local of the main thread. Commands send closures there with
//! `run_on_main_thread` and wait for the result; engine events go to the tab model (`browser.rs`).

use std::cell::RefCell;
use std::time::Duration;

use nova_engine::{EngineEvent, EngineHost};
use tauri::{AppHandle, Manager};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows::Win32::Foundation::HWND;

use crate::browser;
use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};

thread_local! {
    static HOST: RefCell<Option<EngineHost>> = const { RefCell::new(None) };
}

/// Debug-only tap so the self-test can observe raw engine events.
#[cfg(debug_assertions)]
pub static EVENT_TAP: std::sync::Mutex<Option<std::sync::mpsc::Sender<EngineEvent>>> = std::sync::Mutex::new(None);

/// Creates the host. Must run on the main thread (Tauri `setup`).
pub fn install(app: AppHandle, env: ICoreWebView2Environment, parent: HWND) {
    let sink_app = app.clone();
    let host = EngineHost::new(env, parent, move |ev: EngineEvent| {
        #[cfg(debug_assertions)]
        if let Some(tx) = EVENT_TAP.lock().ok().and_then(|g| g.clone()) {
            let _ = tx.send(ev.clone());
        }
        // Engine events arrive inside WebView2 callbacks. Handle them on a later turn of the UI loop so the
        // tab logic can call back into the engine (create/close views) without re-entering it.
        let app = sink_app.clone();
        let _ = sink_app.run_on_main_thread(move || {
            if let EngineEvent::LoginSubmitted { view, url, username, password } = ev {
                crate::vault::on_login_submitted(&app, view, &url, username, password);
                return;
            }
            if crate::downloads::on_event(&app, &ev) {
                return;
            }
            // Extension popups and helper views are not tabs.
            if crate::extensions::on_side_view_event(&app, &ev) {
                return;
            }
            if let EngineEvent::DomContentLoaded { view } = ev {
                crate::adblock::on_dom_ready(&app, view);
                return;
            }
            let fx = app.state::<AppCore>().browser().on_engine_event(&ev);
            with_host_on_main(|h| browser::run_effects(&app, h, fx));
        });
    });
    let settings = app.state::<AppCore>().settings();
    host.set_color_scheme(crate::commands::color_scheme(&settings));
    host.set_corner_radius(crate::commands::page_radius(&app, &settings));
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
