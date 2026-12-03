//! NOVA Browser application crate: Tauri setup, IPC commands and the bridge to the engine.

mod bridge;
mod browser;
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
            commands::window_set_caption_buttons,
            commands::browser_state,
            commands::content_set_rect,
            commands::content_set_overlay,
            commands::content_capture,
            commands::tab_new,
            commands::tab_navigate,
            commands::tab_activate,
            commands::tab_close,
            commands::tab_move,
            commands::tab_set_pinned,
            commands::tab_set_profile,
            commands::tab_history,
            commands::tab_shortcut,
            commands::history_search,
            commands::history_list,
            commands::history_delete,
            commands::history_clear,
            commands::bookmarks_list,
            commands::bookmark_toggle_active,
            commands::bookmark_remove,
            commands::bookmark_rename,
            commands::suggest,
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
            // Mica trial (D-015): opt-in through NOVA_BACKDROP=mica until the user decides whether to keep it.
            let mica = std::env::var("NOVA_BACKDROP").is_ok_and(|v| v.eq_ignore_ascii_case("mica"));
            let theme = core.settings().appearance.theme;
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
                .with_environment(env.clone());
            let window = if mica {
                // Transparent UI webview: the body paints a translucent tint over the backdrop (theme.css).
                window.transparent(true).initialization_script("document.documentElement.dataset.backdrop = \"mica\";")
            } else {
                window
            };
            let window = window.build()?;
            if mica {
                // Applied after creation: the builder option failed silently here (backdrop type stayed 0),
                // and it swallows the error. Verified with DwmGetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE) = 2.
                use nova_data::settings::Theme;
                use tauri::window::{Effect, EffectsBuilder};
                let effect = match theme {
                    Theme::Dark => Effect::MicaDark,
                    Theme::Light => Effect::MicaLight,
                    Theme::System => Effect::Mica,
                };
                match window.set_effects(EffectsBuilder::new().effect(effect).build()) {
                    Ok(()) => tracing::info!(?effect, "Mica backdrop trial applied"),
                    Err(e) => tracing::error!(error = %e, "Mica backdrop could not be applied"),
                }
            }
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

            // Session autosave: the tab list is written at most every 1.5 s, and once more on exit.
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                handle.state::<AppCore>().save_session_if_dirty();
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
            _app.state::<AppCore>().save_session_if_dirty();
            bridge::shutdown_on_main();
            tracing::info!("NOVA exited");
        }
    });
}
