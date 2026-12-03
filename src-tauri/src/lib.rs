//! NOVA Browser application crate: Tauri setup, IPC commands and the bridge to the engine.

mod bridge;
mod commands;
mod core;
#[cfg(debug_assertions)]
mod diag;
mod error;
mod logging;
mod paths;
#[cfg(debug_assertions)]
mod selftest;
mod window_chrome;

use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::core::AppCore;
use crate::paths::AppPaths;

/// Keeps the non-blocking log writer alive for the whole process.
struct LogGuard(#[allow(dead_code)] Option<tracing_appender::non_blocking::WorkerGuard>);

pub fn run() {
    #[cfg(debug_assertions)]
    let selftest = std::env::args().any(|a| a == "--selftest");
    #[cfg(not(debug_assertions))]
    let selftest = false;

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::ui_ready,
            commands::log_from_ui,
            commands::settings_get,
            commands::settings_update,
            commands::profiles_list,
            commands::profile_create,
            commands::profile_rename,
            commands::profile_delete,
            commands::view_create,
            commands::view_navigate,
            commands::view_close,
            commands::view_set_bounds,
            commands::view_set_visible,
            commands::window_set_caption_buttons,
            commands::view_history,
            commands::view_capture,
        ])
        .setup(move |app| {
            // The self-test uses a throwaway data folder so it never touches real user data.
            let root = if selftest {
                std::env::temp_dir().join(format!("nova-selftest-{}", std::process::id()))
            } else {
                app.path().app_local_data_dir()?
            };
            let paths = AppPaths::new(&root);
            paths.ensure()?;
            app.manage(LogGuard(logging::init(&paths.logs)));
            tracing::info!(version = env!("CARGO_PKG_VERSION"), selftest, "NOVA starting");

            let core = AppCore::open(paths.clone())?;
            if core.settings_recovered {
                tracing::warn!("settings were unreadable; running with defaults");
            }
            app.manage(core);

            // One WebView2 environment for the UI and every content profile → one engine process set.
            let env = nova_engine::create_environment(nova_engine::EnvironmentConfig {
                user_data_dir: &paths.webview2,
                extensions_enabled: true,
            })?;
            let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("NOVA Browser")
                .inner_size(1280.0, 800.0)
                .min_inner_size(800.0, 500.0)
                .decorations(false)
                .with_environment(env.clone())
                .build()?;
            bridge::install(app.handle().clone(), env, window.hwnd()?);
            if let Err(e) = window_chrome::install(app.handle().clone(), window.hwnd()?) {
                // Not fatal: the window still works, only Snap Layouts / native button behaviour is missing.
                tracing::error!(error = %e, "custom caption buttons unavailable");
            }

            window.on_window_event(|event| {
                // Window events are delivered on the main thread.
                if let WindowEvent::Moved(_) = event {
                    bridge::with_host_on_main(|h| h.notify_parent_moved());
                }
            });

            #[cfg(debug_assertions)]
            if selftest {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move { selftest::run(handle).await });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build NOVA");

    app.run(|_app, event| {
        if let RunEvent::Exit = event {
            bridge::shutdown_on_main();
            tracing::info!("NOVA exited");
        }
    });
}
