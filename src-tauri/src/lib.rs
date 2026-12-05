//! NOVA Browser application crate: Tauri setup, IPC commands and the bridge to the engine.
// A release build with the `bench` feature carries diagnostics whose self-test callers are debug-only.
#![cfg_attr(all(feature = "bench", not(debug_assertions)), allow(dead_code))]

mod adblock;
#[cfg(any(debug_assertions, feature = "bench"))]
mod bench;
mod bridge;
mod browser;
mod commands;
mod core;
#[cfg(any(debug_assertions, feature = "bench"))]
mod diag;
mod downloads;
mod error;
mod extensions;
mod logging;
mod look;
mod os;
mod paths;
mod reader;
#[cfg(debug_assertions)]
mod selftest;
mod themes;
mod updates;
mod vault;
mod window_chrome;

use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

use crate::core::AppCore;
use crate::paths::AppPaths;

/// Keeps the non-blocking log writer alive for the whole process.
struct LogGuard(#[allow(dead_code)] Option<tracing_appender::non_blocking::WorkerGuard>);

pub fn run() {
    #[cfg(debug_assertions)]
    let selftest_mode = selftest::Mode::from_args();
    #[cfg(debug_assertions)]
    let selftest = selftest_mode.is_some();
    #[cfg(not(debug_assertions))]
    let selftest = false;
    #[cfg(any(debug_assertions, feature = "bench"))]
    let bench_mode = bench::Mode::from_args();
    #[cfg(any(debug_assertions, feature = "bench"))]
    let selftest = selftest || bench_mode.is_some();

    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            updates::update_status,
            updates::update_check,
            updates::update_install,
            updates::app_open_data_folder,
            commands::ui_ready,
            commands::log_from_ui,
            commands::settings_get,
            commands::settings_update,
            commands::profiles_list,
            commands::profile_create,
            commands::profile_rename,
            commands::profile_set_color,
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
            commands::tab_history,
            commands::tab_shortcut,
            commands::history_search,
            commands::history_list,
            commands::history_top,
            commands::widgets_get,
            commands::widgets_set,
            commands::history_delete,
            commands::history_clear,
            commands::bookmarks_list,
            commands::bookmark_toggle_active,
            commands::bookmark_remove,
            commands::bookmark_rename,
            commands::bookmark_move,
            commands::folder_create,
            commands::folder_rename,
            commands::folder_move,
            commands::folder_delete,
            commands::import_sources,
            commands::import_preview,
            commands::import_run,
            commands::suggest,
            commands::workspace_create,
            commands::workspace_update,
            commands::workspace_delete,
            commands::workspace_switch,
            commands::tab_move_to_workspace,
            commands::group_create,
            commands::group_update,
            commands::tab_set_group,
            commands::group_ungroup,
            commands::group_close,
            commands::session_start_fresh,
            commands::split_create,
            commands::split_end,
            commands::split_set_ratio,
            vault::vault_status,
            vault::vault_create,
            vault::vault_unlock,
            vault::vault_recover,
            vault::vault_change_password,
            vault::vault_lock,
            vault::vault_entries,
            vault::vault_add,
            vault::vault_update,
            vault::vault_delete,
            vault::vault_reveal,
            vault::vault_notes,
            vault::vault_copy,
            vault::vault_copy_text,
            vault::vault_generate,
            vault::vault_import_csv,
            vault::vault_delete_csv,
            vault::vault_export_backup,
            vault::vault_pick_backup,
            vault::vault_import_backup,
            vault::vault_matches,
            vault::vault_fill,
            vault::vault_save_offer,
            adblock::adblock_status,
            adblock::adblock_update_now,
            adblock::adblock_set_list,
            adblock::adblock_page,
            adblock::adblock_set_site,
            adblock::adblock_exceptions,
            adblock::adblock_remove_exception,
            adblock::adblock_clear_stats,
            extensions::ext_prepare_store,
            extensions::ext_prepare_file,
            extensions::ext_prepare_folder,
            extensions::ext_confirm,
            extensions::ext_list,
            extensions::ext_set_enabled,
            extensions::ext_set_pinned,
            extensions::ext_remove,
            extensions::ext_open_popup,
            extensions::ext_close_popup,
            extensions::ext_update_now,
            commands::tab_devtools,
            commands::tab_set_muted,
            reader::tab_reader,
            downloads::downloads_list,
            downloads::download_control,
            downloads::download_open,
            downloads::download_show,
            downloads::download_remove,
            downloads::downloads_clear,
            themes::theme_import_file,
            themes::theme_export_file,
            look::look_export_file,
            look::look_import_file,
            look::look_reset,
            look::look_defaults,
            look::setups_list,
            look::setup_save,
            look::setup_apply,
            look::setup_rename,
            look::setup_duplicate,
            look::setup_delete,
            look::look_background_pick,
            look::look_background_get,
            look::look_background_clear,
            themes::theme_import_chrome,
            themes::theme_import_crx,
            extensions::ext_accept_update,
        ])
        .setup(move |app| {
            // The self-test uses a throwaway data folder so it never touches real user data. The crash-recovery
            // phases share one folder given by the outer script (scripts/crash-test.ps1).
            // Debug builds also take `--data-dir=<folder>` for manual testing without the user's data.
            #[cfg(debug_assertions)]
            let test_dir = selftest_mode
                .as_ref()
                .map(|m| m.data_dir())
                .or_else(|| std::env::args().find_map(|a| a.strip_prefix("--data-dir=").map(std::path::PathBuf::from)));
            #[cfg(not(debug_assertions))]
            let test_dir: Option<std::path::PathBuf> = None;
            #[cfg(any(debug_assertions, feature = "bench"))]
            let test_dir = test_dir.or_else(|| bench_mode.as_ref().map(|m| m.dir.clone()));
            let root = match test_dir {
                Some(d) => d,
                None => app.path().app_local_data_dir()?,
            };
            let paths = AppPaths::new(&root);
            paths.ensure()?;
            app.manage(LogGuard(logging::init(&paths.logs)));
            tracing::info!(version = env!("CARGO_PKG_VERSION"), selftest, "NOVA starting");

            let core = AppCore::open(paths.clone())?;
            if std::env::args().any(|a| a == "--safe-mode") {
                core.enter_safe_mode();
            }
            if core.settings_recovered {
                tracing::warn!("settings were unreadable; running with defaults");
            }
            let orphans = core.remove_orphan_profile_data();
            if orphans > 0 {
                tracing::info!(orphans, "leftover profile folders removed");
            }
            let appearance = core.settings().appearance;
            browser::apply_performance(&core.settings().performance);
            browser::apply_keys(&core.settings().keys);
            app.manage(core);
            app.manage(vault::VaultState::open(&paths.root.join("vault.db"))?);
            let adblock_on = app.state::<AppCore>().settings().adblock.enabled;
            app.manage(adblock::AdblockState::new(&paths.root.join("AdBlock"), adblock_on));
            app.manage(extensions::ExtState::default());
            app.manage(downloads::DlState::default());
            app.manage(updates::UpdateState::default());
            downloads::start(app.handle());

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
                // Transparent so the Mica backdrop can show through; the UI paints the background itself.
                .transparent(true)
                // Self-tests and benchmarks must not take keyboard focus from whatever the owner is doing.
                .focused(!selftest)
                .build()?;
            window_chrome::apply_backdrop(&window, &appearance);
            bridge::install(app.handle().clone(), env, window.hwnd()?);
            adblock::start(app.handle());
            extensions::start(app.handle());
            if !selftest {
                updates::start(app.handle());
            }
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

            vault::start_autolock(app.handle());
            browser::start_sleep_timer(app.handle());

            // Session autosave: the tab list is written at most every 1.5 s, and once more on exit.
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                handle.state::<AppCore>().save_session_if_dirty();
            });

            #[cfg(any(debug_assertions, feature = "bench"))]
            if let Some(mode) = bench_mode.clone() {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move { bench::run(handle, mode).await });
            }
            #[cfg(debug_assertions)]
            if let Some(mode) = selftest_mode.clone() {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move { selftest::run(handle, mode).await });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build NOVA");

    app.run(|_app, event| {
        if let RunEvent::Exit = event {
            // Final session save + clean-exit flag (crash recovery, D-017).
            _app.state::<AppCore>().shutdown();
            _app.state::<vault::VaultState>().lock_now();
            _app.state::<adblock::AdblockState>().flush(&_app.state::<AppCore>());
            bridge::shutdown_on_main();
            tracing::info!("NOVA exited");
        }
    });
}

#[cfg(test)]
mod tests {
    /// Every command in `generate_handler!` must be declared in build.rs and allowed in capabilities/ui.json,
    /// or the UI gets "Command not found" at run time (the Stage 12b look file buttons shipped that way).
    #[test]
    fn every_registered_command_is_declared_and_allowed() {
        let lib = include_str!("lib.rs");
        let start = lib.find("generate_handler![").expect("handler list");
        let list = &lib[start..start + lib[start..].find("])").expect("end of list")];
        let registered: Vec<&str> = list
            .split([',', '\n', '['])
            .filter_map(|t| t.trim().rsplit_once("::").map(|(_, name)| name.trim()))
            .filter(|n| !n.is_empty())
            .collect();
        assert!(registered.len() > 50, "parsed {} commands", registered.len());
        let build = include_str!("../build.rs");
        let caps = include_str!("../capabilities/ui.json");
        for c in registered {
            assert!(build.contains(&format!("\"{c}\"")), "{c} is not declared in build.rs");
            assert!(caps.contains(&format!("\"allow-{}\"", c.replace('_', "-"))), "{c} is not allowed in capabilities");
        }
    }
}
