//! IPC commands. Thin by design: convert and validate input, call `AppCore` / the engine bridge, map errors.
//! Only the UI webview can call these (capabilities/ui.json); web content runs outside Tauri entirely.

use nova_data::bookmarks::{self, Bookmark, BookmarkFolder, BookmarkImportStats, BookmarkTree};
use nova_data::history::{self, HistoryEntry, HistoryImportStats};
use nova_data::profiles::{self, Profile};
use nova_data::settings::{Settings, Theme};
use nova_data::workspaces::Workspace;
use nova_engine::{ColorScheme, ViewId};
use nova_tabs::TabId;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::bridge;
use crate::browser::{self, BrowserSnapshot, Effect, Refused, TabShortcut};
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
        crash_recovered: core.crash_recovered,
        safe_mode: core.safe_mode(),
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
    // Debug builds only: the self-test reads values from the UI this way ("probe <key> <value>").
    #[cfg(debug_assertions)]
    if let Some(rest) = message.strip_prefix("probe ") {
        if let Some((k, v)) = rest.split_once(' ') {
            crate::selftest::PROBES.lock().unwrap_or_else(|e| e.into_inner()).insert(k.to_string(), v.to_string());
            return Ok(());
        }
    }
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

/// Page corner radius in physical pixels for the corner setting (D-029); matches the interface's panels.
pub fn page_radius(app: &AppHandle, s: &Settings) -> i32 {
    let logical = match s.appearance.corners {
        nova_data::settings::Corners::Sharp => 0.0,
        nova_data::settings::Corners::Normal => 8.0,
        nova_data::settings::Corners::Round => 14.0,
    };
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    (logical * scale).round() as i32
}

/// Pages follow the NOVA theme (D-015); "system" lets WebView2 follow Windows.
pub fn color_scheme(s: &Settings) -> ColorScheme {
    color_scheme_of(s.appearance.effective_theme())
}

fn color_scheme_of(theme: Theme) -> ColorScheme {
    match theme {
        Theme::Light => ColorScheme::Light,
        Theme::Dark => ColorScheme::Dark,
        Theme::System => ColorScheme::Auto,
    }
}

#[tauri::command]
pub async fn settings_update(
    app: AppHandle,
    core: State<'_, AppCore>,
    patch: serde_json::Value,
) -> AppResult<Settings> {
    let previous = core.settings();
    let old = previous.appearance.clone();
    let s = core.update_settings(&patch)?;
    crate::adblock::on_settings(&app, &previous.adblock);
    if previous.keys != s.keys {
        crate::browser::apply_keys(&s.keys);
    }
    if previous.performance != s.performance {
        crate::browser::apply_performance(&s.performance);
        // A smaller budget unloads the least recently used tabs now.
        let handle = app.clone();
        bridge::call(&app, move |h| crate::browser::run_effects(&handle, h, vec![crate::browser::Effect::Sync]))
            .await?;
    }
    if old.corners != s.appearance.corners {
        let r = page_radius(&app, &s);
        bridge::call(&app, move |h| h.set_corner_radius(r)).await?;
    }
    let (before, after) = (color_scheme_of(old.effective_theme()), color_scheme(&s));
    if before != after {
        bridge::call(&app, move |h| h.set_color_scheme(after)).await?;
    }
    if (old.backdrop, old.effective_theme()) != (s.appearance.backdrop, s.appearance.effective_theme()) {
        if let Some(window) = app.get_webview_window("main") {
            let appearance = s.appearance.clone();
            let w = window.clone();
            // Window effects touch the HWND: run on the UI thread.
            window
                .run_on_main_thread(move || crate::window_chrome::apply_backdrop(&w, &appearance))
                .map_err(|e| AppError::internal("apply window backdrop", e))?;
        }
    }
    Ok(s)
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
pub async fn profile_set_color(core: State<'_, AppCore>, id: Uuid, color: String) -> AppResult<Profile> {
    core.set_profile_color(&id, &color)
}

/// Deletes a profile: the registry entry, its workspaces, NOVA's own files (history, bookmarks, downloads list,
/// extensions) and its WebView2 data (cookies, logins of sites, cache, storage).
#[tauri::command]
pub async fn profile_delete(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<Profile> {
    let p = core.delete_profile(&id)?;
    let name = profiles::engine_profile_name(&id);
    let r = crate::extensions::engine(&app, move |h, done| h.delete_profile_data(&name, done)).await;
    let _ = bridge::call(&app, |h| h.close_profile_helpers()).await;
    match r {
        Ok(()) => tracing::info!(profile = %id, "profile web data deleted"),
        // The registry entry is gone already; WebView2's folder stays until a later delete succeeds.
        Err(e) => tracing::error!(profile = %id, error = %e.message, "profile web data not deleted"),
    }
    Ok(p)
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

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum HistoryCommand {
    Back,
    Forward,
    Reload,
    Stop,
}

/// Runs effects on the UI thread (engine work happens there).
async fn exec(app: &AppHandle, fx: Vec<Effect>) -> AppResult<()> {
    if fx.is_empty() {
        return Ok(());
    }
    let a = app.clone();
    bridge::call(app, move |h| browser::run_effects(&a, h, fx)).await
}

fn no_tab() -> AppError {
    AppError::new(ErrorCode::NotFound, "This tab no longer exists.")
}

/// User-facing error for a refused workspace or group operation.
pub fn refused(r: Refused) -> AppError {
    match r {
        Refused::NoSuchTab => no_tab(),
        Refused::NoSuchWorkspace => AppError::new(ErrorCode::NotFound, "This workspace no longer exists."),
        Refused::NoSuchGroup => AppError::new(ErrorCode::NotFound, "This tab group no longer exists."),
        Refused::LastWorkspace => AppError::new(ErrorCode::Conflict, "The last workspace cannot be deleted."),
        Refused::NotSplittable => {
            AppError::new(ErrorCode::Conflict, "Pinned tabs and tabs already in a split cannot be split.")
        }
    }
}

const MAX_GROUP_NAME: usize = 40;

/// Group names may be empty (an unnamed group shows only its colour).
fn group_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.chars().count() > MAX_GROUP_NAME || n.chars().any(char::is_control) {
        return Err(AppError::new(ErrorCode::Validation, "Group names are up to 40 characters.").with_field("name"));
    }
    Ok(n.to_string())
}

fn group_color(color: &str) -> AppResult<String> {
    let ok = color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit());
    if !ok {
        return Err(AppError::new(ErrorCode::Validation, "Expected a colour like #3fb68b.").with_field("color"));
    }
    Ok(color.to_string())
}

#[tauri::command]
pub async fn browser_state(core: State<'_, AppCore>) -> AppResult<BrowserSnapshot> {
    Ok(core.browser().snapshot())
}

/// Where the page goes (CSS px of the UI webview). Views are created and shown only after the first report.
#[tauri::command]
pub async fn content_set_rect(app: AppHandle, core: State<'_, AppCore>, rect: CssRect) -> AppResult<()> {
    rect.to_physical(scale_factor(&app)?)?; // validate
    core.browser().content = Some(rect);
    exec(&app, vec![Effect::Sync]).await
}

/// An overlay covers the page (D-014): hide every view while it is open.
#[tauri::command]
pub async fn content_set_overlay(app: AppHandle, core: State<'_, AppCore>, open: bool) -> AppResult<()> {
    core.browser().overlay = open;
    exec(&app, vec![Effect::Sync]).await
}

/// A page snapshot drawn under overlays (D-014): where it goes (CSS px) and the JPEG as a `data:` URL.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageCapture {
    pub rect: CssRect,
    pub data_url: String,
}

/// Snapshots of the shown pages (two in a split view). Empty if no page is shown.
#[tauri::command]
pub async fn content_capture(app: AppHandle, core: State<'_, AppCore>) -> AppResult<Vec<PageCapture>> {
    use base64::Engine as _;
    let targets: Vec<(ViewId, CssRect)> = {
        let b = core.browser();
        let Some(content) = b.content else { return Ok(vec![]) };
        b.strip
            .shown_tabs()
            .into_iter()
            .filter_map(|t| b.strip.get(t).and_then(|x| x.view).map(|v| (v, b.rect_for(t, content))))
            .collect()
    };
    let mut out = vec![];
    for (view, rect) in targets {
        let (tx, rx) = std::sync::mpsc::channel();
        bridge::call(&app, move |h| {
            h.capture_preview(view, false, move |r| {
                let _ = tx.send(r);
            })
        })
        .await??;
        let bytes = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(std::time::Duration::from_secs(5)))
            .await
            .map_err(|e| AppError::internal("join", e))?
            .map_err(|_| AppError::new(ErrorCode::Engine, "The page snapshot timed out."))??;
        out.push(PageCapture {
            rect,
            data_url: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
        });
    }
    Ok(out)
}

/// Opens a tab in the current workspace (its profile): `input` = address-bar text (empty → blank tab).
#[tauri::command]
pub async fn tab_new(
    app: AppHandle,
    core: State<'_, AppCore>,
    input: Option<String>,
    background: bool,
) -> AppResult<TabId> {
    let url = match input.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(i) => core.resolve_input(i)?,
        None => String::new(),
    };
    let (id, fx) = core.browser().open(&url, None, background);
    let id = id.ok_or_else(|| refused(Refused::NoSuchWorkspace))?;
    exec(&app, fx).await?;
    Ok(id)
}

#[tauri::command]
pub async fn tab_navigate(app: AppHandle, core: State<'_, AppCore>, tab: TabId, input: String) -> AppResult<()> {
    let url = core.resolve_input(&input)?;
    let fx = {
        let mut b = core.browser();
        b.strip.get(tab).ok_or_else(no_tab)?;
        b.navigate(tab, &url)
    };
    exec(&app, fx).await
}

#[tauri::command]
pub async fn tab_activate(app: AppHandle, core: State<'_, AppCore>, tab: TabId) -> AppResult<()> {
    let fx = core.browser().activate(tab);
    exec(&app, fx).await
}

#[tauri::command]
pub async fn tab_close(app: AppHandle, core: State<'_, AppCore>, tab: TabId) -> AppResult<()> {
    let fx = core.browser().close(tab);
    exec(&app, fx).await
}

#[tauri::command]
pub async fn tab_move(
    app: AppHandle,
    core: State<'_, AppCore>,
    tab: TabId,
    index: usize,
    group: Option<Uuid>,
) -> AppResult<()> {
    let fx = core.browser().move_tab(tab, index, group);
    if fx.is_empty() {
        return Err(no_tab());
    }
    exec(&app, fx).await
}

#[tauri::command]
pub async fn tab_set_pinned(app: AppHandle, core: State<'_, AppCore>, tab: TabId, pinned: bool) -> AppResult<()> {
    if !core.browser().strip.set_pinned(tab, pinned) {
        return Err(no_tab());
    }
    exec(&app, vec![Effect::Publish]).await
}

/// Mutes or unmutes a tab's page (D-029); the tab list updates when the engine reports it.
#[tauri::command]
pub async fn tab_set_muted(app: AppHandle, core: State<'_, AppCore>, tab: TabId, muted: bool) -> AppResult<()> {
    let view = core.browser().strip.get(tab).and_then(|t| t.view);
    let view = view.ok_or_else(|| AppError::new(ErrorCode::NotFound, "this tab has no loaded page"))?;
    bridge::call(&app, move |h| h.set_muted(view, muted)).await??;
    Ok(())
}

/// DevTools of a tab (F12 or the palette while the UI has focus; inside pages F12 is native).
#[tauri::command]
pub async fn tab_devtools(app: AppHandle, core: State<'_, AppCore>, tab: TabId) -> AppResult<()> {
    let view = core.browser().strip.get(tab).and_then(|t| t.view);
    let view = view.ok_or_else(|| AppError::new(ErrorCode::NotFound, "this tab has no loaded page"))?;
    bridge::call(&app, move |h| h.open_devtools(view)).await??;
    Ok(())
}

#[tauri::command]
pub async fn tab_history(
    app: AppHandle,
    core: State<'_, AppCore>,
    tab: TabId,
    action: HistoryCommand,
) -> AppResult<()> {
    use nova_engine::HistoryAction as A;
    let action = match action {
        HistoryCommand::Back => A::Back,
        HistoryCommand::Forward => A::Forward,
        HistoryCommand::Reload => A::Reload,
        HistoryCommand::Stop => A::Stop,
    };
    let fx = core.browser().history(tab, action);
    exec(&app, fx).await
}

/// Tab shortcuts pressed while the UI has focus (inside pages the engine handles them directly).
#[tauri::command]
pub async fn tab_shortcut(app: AppHandle, core: State<'_, AppCore>, shortcut: TabShortcut) -> AppResult<()> {
    let fx = core.browser().shortcut(shortcut.into(), false);
    exec(&app, fx).await
}

// ---- workspaces and groups (D-017) ----

#[tauri::command]
pub async fn workspace_create(
    core: State<'_, AppCore>,
    name: String,
    profile_id: Uuid,
    color: Option<String>,
    icon: Option<String>,
) -> AppResult<Workspace> {
    let w = core.create_workspace(&profile_id, &name, color.as_deref(), icon.as_deref())?;
    core.mark_session_dirty();
    Ok(w)
}

#[tauri::command]
pub async fn workspace_update(
    app: AppHandle,
    core: State<'_, AppCore>,
    id: Uuid,
    name: Option<String>,
    color: Option<String>,
    icon: Option<String>,
) -> AppResult<Workspace> {
    let w = core.update_workspace(&id, name.as_deref(), color.as_deref(), icon.as_deref())?;
    exec(&app, vec![Effect::Publish]).await?;
    Ok(w)
}

/// Deletes a workspace and closes its tabs (the UI confirms first).
#[tauri::command]
pub async fn workspace_delete(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<()> {
    let fx = core.delete_workspace(&id)?;
    exec(&app, fx).await
}

#[tauri::command]
pub async fn workspace_switch(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<()> {
    let fx = core.browser().switch_workspace(id).map_err(refused)?;
    exec(&app, fx).await
}

/// Moves a tab to another workspace. Returns true when the page had to be reopened (other profile).
#[tauri::command]
pub async fn tab_move_to_workspace(
    app: AppHandle,
    core: State<'_, AppCore>,
    tab: TabId,
    workspace: Uuid,
) -> AppResult<bool> {
    let (fx, reopened) = core.browser().move_to_workspace(tab, workspace).map_err(refused)?;
    exec(&app, fx).await?;
    Ok(reopened)
}

#[tauri::command]
pub async fn group_create(
    app: AppHandle,
    core: State<'_, AppCore>,
    tabs: Vec<TabId>,
    name: String,
    color: String,
) -> AppResult<Uuid> {
    let (name, color) = (group_name(&name)?, group_color(&color)?);
    let (id, fx) = core.browser().create_group(&tabs, &name, &color).map_err(refused)?;
    exec(&app, fx).await?;
    Ok(id)
}

#[tauri::command]
pub async fn group_update(
    app: AppHandle,
    core: State<'_, AppCore>,
    id: Uuid,
    name: Option<String>,
    color: Option<String>,
    collapsed: Option<bool>,
) -> AppResult<()> {
    let name = name.as_deref().map(group_name).transpose()?;
    let color = color.as_deref().map(group_color).transpose()?;
    let fx = core.browser().update_group(id, name.as_deref(), color.as_deref(), collapsed).map_err(refused)?;
    exec(&app, fx).await
}

#[tauri::command]
pub async fn tab_set_group(app: AppHandle, core: State<'_, AppCore>, tab: TabId, group: Option<Uuid>) -> AppResult<()> {
    let fx = core.browser().set_tab_group(tab, group).map_err(refused)?;
    exec(&app, fx).await
}

#[tauri::command]
pub async fn group_ungroup(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<()> {
    let fx = core.browser().ungroup(id).map_err(refused)?;
    exec(&app, fx).await
}

#[tauri::command]
pub async fn group_close(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<()> {
    let fx = core.browser().close_group(id).map_err(refused)?;
    exec(&app, fx).await
}

/// After a crash: close the restored tabs (reopenable) and start with one blank tab.
#[tauri::command]
pub async fn session_start_fresh(app: AppHandle, core: State<'_, AppCore>) -> AppResult<()> {
    let fx = core.browser().start_fresh();
    exec(&app, fx).await
}

const HISTORY_PAGE: u32 = 100;

#[tauri::command]
pub async fn history_search(core: State<'_, AppCore>, profile_id: Uuid, query: String) -> AppResult<Vec<HistoryEntry>> {
    let db = core.profile_db(profile_id)?;
    Ok(history::search(&db, &query, HISTORY_PAGE)?)
}

/// Most recent first; pass the last entry's `lastVisit` as `before` for the next page.
#[tauri::command]
pub async fn history_list(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    before: Option<i64>,
) -> AppResult<Vec<HistoryEntry>> {
    let db = core.profile_db(profile_id)?;
    Ok(history::recent(&db, before, HISTORY_PAGE)?)
}

/// Most visited pages, for the new tab card (D-028).
#[tauri::command]
pub async fn history_top(core: State<'_, AppCore>, profile_id: Uuid, limit: u32) -> AppResult<Vec<HistoryEntry>> {
    let db = core.profile_db(profile_id)?;
    Ok(history::top(&db, limit.min(24))?)
}

/// The note and task list of the new tab cards (D-028).
#[tauri::command]
pub async fn widgets_get(core: State<'_, AppCore>) -> AppResult<nova_data::widgets::WidgetData> {
    Ok(nova_data::widgets::get(core.db())?)
}

#[tauri::command]
pub async fn widgets_set(core: State<'_, AppCore>, data: nova_data::widgets::WidgetData) -> AppResult<()> {
    Ok(nova_data::widgets::set(core.db(), &data)?)
}

#[tauri::command]
pub async fn history_delete(core: State<'_, AppCore>, profile_id: Uuid, id: i64) -> AppResult<()> {
    let db = core.profile_db(profile_id)?;
    Ok(history::delete(&db, id)?)
}

#[tauri::command]
pub async fn history_clear(core: State<'_, AppCore>, profile_id: Uuid) -> AppResult<()> {
    let db = core.profile_db(profile_id)?;
    Ok(history::clear(&db)?)
}

#[tauri::command]
pub async fn bookmarks_list(core: State<'_, AppCore>, profile_id: Uuid) -> AppResult<BookmarkTree> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::tree(&db)?)
}

/// Moves a bookmark to the end of a folder (`None`: top level).
#[tauri::command]
pub async fn bookmark_move(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    id: Uuid,
    folder: Option<Uuid>,
) -> AppResult<Bookmark> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::move_bookmark(&db, &id, folder.as_ref())?)
}

#[tauri::command]
pub async fn folder_create(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    parent: Option<Uuid>,
    title: String,
) -> AppResult<BookmarkFolder> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::create_folder(&db, parent.as_ref(), &title)?)
}

#[tauri::command]
pub async fn folder_rename(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    id: Uuid,
    title: String,
) -> AppResult<BookmarkFolder> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::rename_folder(&db, &id, &title)?)
}

#[tauri::command]
pub async fn folder_move(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    id: Uuid,
    parent: Option<Uuid>,
) -> AppResult<BookmarkFolder> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::move_folder(&db, &id, parent.as_ref())?)
}

/// Deletes a folder with its contents; returns how many bookmarks went with it.
#[tauri::command]
pub async fn folder_delete(app: AppHandle, core: State<'_, AppCore>, profile_id: Uuid, id: Uuid) -> AppResult<u32> {
    let db = core.profile_db(profile_id)?;
    let n = bookmarks::delete_folder(&db, &id)?;
    exec(&app, vec![Effect::Publish]).await?;
    Ok(n as u32)
}

/// Bookmarks the active tab's page, or removes the bookmark. Returns whether it is bookmarked now.
#[tauri::command]
pub async fn bookmark_toggle_active(app: AppHandle, core: State<'_, AppCore>) -> AppResult<bool> {
    let (profile, url, title) = core
        .browser()
        .strip
        .active_tab()
        .filter(|t| !t.url.is_empty())
        .map(|t| (t.profile, t.url.clone(), t.title.clone()))
        .ok_or_else(|| AppError::new(ErrorCode::Validation, "Open a page to bookmark it."))?;
    let db = core.profile_db(profile)?;
    let now = bookmarks::toggle(&db, &url, &title)?.is_some();
    exec(&app, vec![Effect::Publish]).await?;
    Ok(now)
}

#[tauri::command]
pub async fn bookmark_remove(app: AppHandle, core: State<'_, AppCore>, profile_id: Uuid, id: Uuid) -> AppResult<()> {
    let db = core.profile_db(profile_id)?;
    bookmarks::remove(&db, &id)?;
    exec(&app, vec![Effect::Publish]).await
}

#[tauri::command]
pub async fn bookmark_rename(
    core: State<'_, AppCore>,
    profile_id: Uuid,
    id: Uuid,
    title: String,
) -> AppResult<Bookmark> {
    let db = core.profile_db(profile_id)?;
    Ok(bookmarks::rename(&db, &id, &title)?)
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SuggestionKind {
    Bookmark,
    History,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub url: String,
    pub title: String,
}

/// Address-bar suggestions from the profile's bookmarks, then history (no network, nothing leaves the device).
#[tauri::command]
pub async fn suggest(core: State<'_, AppCore>, profile_id: Uuid, input: String) -> AppResult<Vec<Suggestion>> {
    const MAX: usize = 8;
    let db = core.profile_db(profile_id)?;
    let mut out: Vec<Suggestion> = bookmarks::search(&db, &input, 3)?
        .into_iter()
        .map(|b| Suggestion { kind: SuggestionKind::Bookmark, url: b.url, title: b.title })
        .collect();
    for h in history::search(&db, &input, MAX as u32)? {
        if out.len() >= MAX {
            break;
        }
        if !out.iter().any(|s| s.url == h.url) {
            out.push(Suggestion { kind: SuggestionKind::History, url: h.url, title: h.title });
        }
    }
    Ok(out)
}

/// Shows `tab` side by side with `with` (another tab of its workspace) or with a new blank tab (D-018).
/// Returns the right tab, which gets the focus.
#[tauri::command]
pub async fn split_create(
    app: AppHandle,
    core: State<'_, AppCore>,
    tab: TabId,
    with: Option<TabId>,
) -> AppResult<TabId> {
    let (right, fx) = core.browser().create_split(tab, with).map_err(refused)?;
    exec(&app, fx).await?;
    Ok(right)
}

#[tauri::command]
pub async fn split_end(app: AppHandle, core: State<'_, AppCore>, tab: TabId) -> AppResult<()> {
    let fx = core.browser().end_split(tab);
    exec(&app, fx).await
}

/// Width of the left page in per mille (clamped to 200–800).
#[tauri::command]
pub async fn split_set_ratio(app: AppHandle, core: State<'_, AppCore>, tab: TabId, ratio: u16) -> AppResult<()> {
    let fx = core.browser().set_split_ratio(tab, ratio);
    exec(&app, fx).await
}

// ---- import from other browsers (Stage 6, D-019) ----

/// Counts of what a source profile holds, shown before importing.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportPreview {
    pub source_id: String,
    pub bookmarks: u32,
    pub folders: u32,
    pub pages: u32,
    pub visits: u32,
    /// Open tabs that are web pages (others are not imported).
    pub tabs: u32,
    pub windows: u32,
    /// Parts that could not be read, in Polish.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportReport {
    /// Top-level bookmark folder the bookmarks went into.
    pub folder: String,
    pub bookmarks: Option<BookmarkImportStats>,
    pub history: Option<HistoryImportStats>,
    pub tabs: Option<TabsImportStats>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TabsImportStats {
    /// The new workspace the tabs were opened in (none when there was nothing to open).
    pub workspace: Option<Uuid>,
    pub workspace_name: String,
    pub opened: u32,
    /// Not web pages (`chrome://`, `about:`, ...).
    pub skipped: u32,
}

fn import_source(id: &str) -> AppResult<nova_import::SourceProfile> {
    nova_import::detect()
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "Tego profilu przeglądarki już nie ma."))
}

fn import_failed(e: &nova_import::ImportError, src: &nova_import::SourceProfile) -> AppError {
    tracing::warn!(source = %src.id, error = %e, "import read failed");
    let code = match e {
        nova_import::ImportError::Locked(_) => ErrorCode::Conflict,
        _ => ErrorCode::Storage,
    };
    AppError::new(code, nova_import::describe(e, src))
}

/// The name of the folder imported bookmarks go into, e.g. "Z Chrome (Osoba 1)".
pub fn import_folder_name(src: &nova_import::SourceProfile) -> String {
    format!("Z {} ({})", src.browser_name, src.profile_name)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::internal("join", e))?
}

/// Opens imported tabs in a new workspace of `profile` without loading them: each loads when first shown,
/// like a restored session. Every import of tabs makes its own workspace.
fn import_tabs(
    core: &AppCore,
    src: &nova_import::SourceProfile,
    profile: Uuid,
    tabs: &[nova_import::OpenTab],
) -> AppResult<TabsImportStats> {
    let name = format!("Z {}", src.browser_name);
    let web: Vec<_> = tabs.iter().filter(|t| nova_import::sessions::is_web_page(&t.url)).collect();
    let skipped = (tabs.len() - web.len()) as u32;
    if web.is_empty() {
        return Ok(TabsImportStats { workspace: None, workspace_name: name, opened: 0, skipped });
    }
    let ws = core.create_workspace(&profile, &name, None, None)?;
    {
        let mut b = core.browser();
        for t in &web {
            let id = b.strip.open(profile, &t.url, nova_tabs::Placement::EndOf(ws.id), false);
            if let Some(tab) = b.strip.get_mut(id) {
                tab.title = t.title.chars().take(300).collect();
            }
            if t.pinned {
                b.strip.set_pinned(id, true);
            }
        }
    }
    core.mark_session_dirty();
    Ok(TabsImportStats { workspace: Some(ws.id), workspace_name: ws.name, opened: web.len() as u32, skipped })
}

/// Browsers and profiles found on this computer. Only reads folder listings and small JSON/INI files.
#[tauri::command]
pub async fn import_sources() -> AppResult<Vec<nova_import::SourceProfile>> {
    blocking(|| Ok(nova_import::detect())).await
}

/// Reads a source profile and returns counts; the data is kept for `import_run`.
#[tauri::command]
pub async fn import_preview(app: AppHandle, source_id: String) -> AppResult<ImportPreview> {
    blocking(move || {
        let src = import_source(&source_id)?;
        let data = nova_import::read(&src, nova_import::Selection::ALL).map_err(|e| import_failed(&e, &src))?;
        let web: Vec<_> = data.tabs.iter().filter(|t| nova_import::sessions::is_web_page(&t.url)).collect();
        let mut windows: Vec<u32> = web.iter().map(|t| t.window).collect();
        windows.dedup();
        let preview = ImportPreview {
            source_id: source_id.clone(),
            bookmarks: data.bookmark_count() as u32,
            folders: data.folder_count() as u32,
            pages: data.history.len() as u32,
            visits: data.visit_count() as u32,
            tabs: web.len() as u32,
            windows: windows.len() as u32,
            warnings: data.warnings.clone(),
        };
        *app.state::<AppCore>().import_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((source_id, data));
        Ok(preview)
    })
    .await
}

/// Imports the previewed data (read again if the preview is gone) into a NOVA profile.
#[tauri::command]
pub async fn import_run(
    app: AppHandle,
    source_id: String,
    profile_id: Uuid,
    bookmarks: bool,
    history: bool,
    tabs: bool,
) -> AppResult<ImportReport> {
    if !bookmarks && !history && !tabs {
        return Err(AppError::new(ErrorCode::Validation, "Wybierz, co zaimportować."));
    }
    let handle = app.clone();
    let report = blocking(move || {
        let core = handle.state::<AppCore>();
        let src = import_source(&source_id)?;
        let db = core.profile_db(profile_id)?;
        let cached = core.import_cache.lock().unwrap_or_else(|e| e.into_inner()).take();
        let data = match cached {
            Some((id, data)) if id == source_id => data,
            _ => nova_import::read(&src, nova_import::Selection { bookmarks, history, tabs })
                .map_err(|e| import_failed(&e, &src))?,
        };
        let folder = import_folder_name(&src);
        let b = if bookmarks { Some(bookmarks::import(&db, &folder, &data.bookmarks)?) } else { None };
        let h = if history { Some(history::import(&db, &data.history)?) } else { None };
        let t = if tabs { Some(import_tabs(&core, &src, profile_id, &data.tabs)?) } else { None };
        tracing::info!(source = %src.id, ?b, ?h, ?t, "import finished");
        Ok(ImportReport { folder, bookmarks: b, history: h, tabs: t, warnings: data.warnings })
    })
    .await?;
    // The active page may be bookmarked now (star in the address bar).
    exec(&app, vec![Effect::Publish]).await?;
    Ok(report)
}
