//! Application core: state and logic behind the IPC commands, independent of Tauri and WebView2 so it
//! can be unit-tested. Commands stay thin: validate/convert → call `AppCore` → map errors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use nova_data::profiles::{self, Profile};
use nova_data::session::{self, Session};
use nova_data::settings::{self, Settings};
use nova_data::workspaces::{self, Workspace};
use nova_engine::ProfileSpec;
use nova_storage::{Database, APP_MIGRATIONS, PROFILE_MIGRATIONS};
use nova_tabs::{Placement, TabStrip};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::browser::BrowserState;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::paths::AppPaths;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    pub webview2_version: String,
    pub data_dir: String,
    pub log_dir: String,
    /// True when stored settings were unreadable and defaults are in use.
    pub settings_recovered: bool,
    /// The previous run did not end normally and its tabs were restored (D-017).
    pub crash_recovered: bool,
    /// Started with `--safe-mode`: the default look is shown and user CSS is off; nothing is saved until the user
    /// changes a setting (D-027).
    pub safe_mode: bool,
}

/// A rectangle in CSS pixels of the UI webview (converted to physical pixels before reaching the engine).
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize, TS)]
#[ts(export)]
pub struct CssRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CssRect {
    pub fn to_physical(self, scale: f64) -> AppResult<nova_engine::Bounds> {
        let ok = [self.x, self.y, self.width, self.height].iter().all(|v| v.is_finite() && v.abs() < 100_000.0);
        if !ok || self.width < 0.0 || self.height < 0.0 || !(0.25..=8.0).contains(&scale) {
            return Err(AppError::new(ErrorCode::Validation, "invalid rectangle"));
        }
        Ok(nova_engine::Bounds {
            x: (self.x * scale).round() as i32,
            y: (self.y * scale).round() as i32,
            width: (self.width * scale).round() as i32,
            height: (self.height * scale).round() as i32,
        })
    }
}

pub struct AppCore {
    db: Database,
    settings: RwLock<Settings>,
    /// Tabs of the (single, for now) browser window and their live engine views.
    browser: Mutex<BrowserState>,
    /// Per-profile `nova.db` (history, bookmarks), opened on first use.
    profile_dbs: Mutex<HashMap<Uuid, Arc<Database>>>,
    /// True in unit tests: profile databases live in memory.
    in_memory: bool,
    /// Set whenever the tab list changes; a background task saves the session (debounced).
    session_dirty: AtomicBool,
    ui_ready: AtomicBool,
    safe_mode: AtomicBool,
    /// Data read for the import preview (source id, data), reused when the user confirms (Stage 6).
    pub import_cache: Mutex<Option<(String, nova_import::ImportData)>>,
    pub paths: AppPaths,
    pub settings_recovered: bool,
    /// The previous run crashed (or was killed) and its session was restored.
    pub crash_recovered: bool,
}

impl AppCore {
    pub fn open(paths: AppPaths) -> AppResult<Self> {
        let db = Database::open(&paths.app_db, APP_MIGRATIONS).map_err(nova_data::DataError::from)?;
        Self::with_db(db, paths, false)
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        Self::with_db(db, AppPaths::new(std::path::Path::new("memory")), true).unwrap()
    }

    fn with_db(db: Database, paths: AppPaths, in_memory: bool) -> AppResult<Self> {
        let default = profiles::ensure_default(&db)?;
        let loaded = settings::load(&db)?;
        // Workspaces first: Stage 4 sessions are assigned to workspaces before they are loaded (D-017).
        let all = workspaces::ensure(&db, &default.id)?;
        let clean = session::begin_run(&db).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "clean-exit flag unreadable");
            true
        });
        // Restore the last session lazily (D-015). A damaged session is logged and replaced, never fatal.
        let saved = session::load(&db).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "saved session unreadable; starting with a new tab");
            Session::default()
        });
        let crash_recovered = !clean && !saved.tabs.is_empty();
        if crash_recovered {
            tracing::warn!(tabs = saved.tabs.len(), "previous run did not exit cleanly; session restored");
        }
        let current = saved.current.filter(|c| all.iter().any(|w| w.id == *c)).unwrap_or(all[0].id);
        let profile = all.iter().find(|w| w.id == current).map_or(default.id, |w| w.profile_id);
        let mut strip = TabStrip::restore(current, saved.tabs, saved.groups, saved.closed);
        if strip.visible().is_empty() {
            strip.open(profile, "", Placement::End, true);
        }
        Ok(Self {
            db,
            settings: RwLock::new(loaded.settings),
            browser: Mutex::new(BrowserState::new(strip, all)),
            profile_dbs: Mutex::new(HashMap::new()),
            in_memory,
            session_dirty: AtomicBool::new(false),
            ui_ready: AtomicBool::new(false),
            safe_mode: AtomicBool::new(false),
            import_cache: Mutex::new(None),
            paths,
            settings_recovered: loaded.recovered,
            crash_recovered,
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update_settings(&self, patch: &serde_json::Value) -> AppResult<Settings> {
        let mut guard = self.settings.write().unwrap_or_else(|e| e.into_inner());
        let next = settings::update(&self.db, &guard, patch)?;
        *guard = next.clone();
        Ok(next)
    }

    /// Safe mode (D-027): the look sections fall back to their defaults in memory only. The stored settings stay as
    /// they are until the next change, which saves the shown (default) look together with that change.
    pub fn enter_safe_mode(&self) {
        let mut guard = self.settings.write().unwrap_or_else(|e| e.into_inner());
        match settings::patched(&guard, &crate::look::defaults_patch()) {
            Ok(s) => *guard = s,
            Err(e) => tracing::warn!(error = %e, "safe mode: defaults rejected"),
        }
        self.safe_mode.store(true, Ordering::SeqCst);
        tracing::warn!("safe mode: default look, user CSS off");
    }

    pub fn safe_mode(&self) -> bool {
        self.safe_mode.load(Ordering::SeqCst)
    }

    pub fn profiles(&self) -> AppResult<Vec<Profile>> {
        Ok(profiles::list(&self.db)?)
    }

    pub fn create_profile(&self, name: &str, color: Option<&str>) -> AppResult<Profile> {
        Ok(profiles::create(&self.db, name, color)?)
    }

    pub fn rename_profile(&self, id: &Uuid, name: &str) -> AppResult<Profile> {
        Ok(profiles::rename(&self.db, id, name)?)
    }

    pub fn set_profile_color(&self, id: &Uuid, color: &str) -> AppResult<Profile> {
        Ok(profiles::set_color(&self.db, id, color)?)
    }

    /// Removes NOVA's own folders (`Profiles/<id>`, `Extensions/<id>`) of profiles that no longer exist.
    /// Best effort: a folder still in use is left for the next start. Returns how many were removed.
    pub fn remove_orphan_profile_data(&self) -> usize {
        // An unreadable or empty registry never means "delete everything".
        let Ok(known) = profiles::list(&self.db) else { return 0 };
        if known.is_empty() {
            return 0;
        }
        let open: Vec<Uuid> = self.profile_dbs.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect();
        let keep =
            |name: &str| Uuid::parse_str(name).is_ok_and(|id| known.iter().any(|p| p.id == id) || open.contains(&id));
        let mut removed = 0;
        for dir in [self.paths.profiles.clone(), self.paths.root.join("Extensions")] {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                // Only folders named like a profile id; anything else (e.g. "staging") is not ours to judge here.
                if Uuid::parse_str(&name).is_err() || keep(&name) || !e.path().is_dir() {
                    continue;
                }
                match std::fs::remove_dir_all(e.path()) {
                    Ok(()) => removed += 1,
                    Err(err) => tracing::warn!(error = %err, "profile folder not removed yet"),
                }
            }
        }
        removed
    }

    pub fn delete_profile(&self, id: &Uuid) -> AppResult<Profile> {
        if self.browser().strip.has_profile(*id) {
            return Err(AppError::new(ErrorCode::Conflict, "Close this profile's tabs before deleting it."));
        }
        if self.browser().workspaces.iter().all(|w| w.profile_id == *id) {
            return Err(AppError::new(ErrorCode::Conflict, "The last workspace's profile cannot be deleted."));
        }
        let p = profiles::delete(&self.db, id)?;
        self.profile_dbs.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        // Its workspaces were deleted by the database (cascade); they had no tabs, but may have closed tabs.
        let mut b = self.browser();
        let gone: Vec<Uuid> = b.workspaces.iter().filter(|w| w.profile_id == *id).map(|w| w.id).collect();
        for w in gone {
            b.strip.remove_workspace(w);
        }
        b.workspaces.retain(|w| w.profile_id != *id);
        drop(b);
        let removed = self.remove_orphan_profile_data();
        tracing::info!(removed, "profile folders removed");
        Ok(p)
    }

    pub fn browser(&self) -> MutexGuard<'_, BrowserState> {
        self.browser.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn default_profile(&self) -> AppResult<Uuid> {
        Ok(profiles::ensure_default(&self.db)?.id)
    }

    pub fn engine_spec(id: &Uuid) -> ProfileSpec {
        ProfileSpec { engine_name: profiles::engine_profile_name(id), in_private: false }
    }

    /// The profile's own database (history, bookmarks), opened and migrated on first use.
    pub fn profile_db(&self, id: Uuid) -> AppResult<Arc<Database>> {
        let mut dbs = self.profile_dbs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(db) = dbs.get(&id) {
            return Ok(db.clone());
        }
        profiles::get(&self.db, &id)?; // never create folders for unknown ids
        let db = if self.in_memory {
            Database::open_in_memory(PROFILE_MIGRATIONS)
        } else {
            Database::open(&self.paths.profiles.join(id.to_string()).join("nova.db"), PROFILE_MIGRATIONS)
        }
        .map_err(nova_data::DataError::from)?;
        let db = Arc::new(db);
        dbs.insert(id, db.clone());
        Ok(db)
    }

    pub fn mark_session_dirty(&self) {
        self.session_dirty.store(true, Ordering::SeqCst);
    }

    /// Saves the session if it changed since the last save.
    pub fn save_session_if_dirty(&self) {
        if !self.session_dirty.swap(false, Ordering::SeqCst) {
            return;
        }
        let s = {
            let b = self.browser();
            let (tabs, groups, closed) = b.strip.session();
            Session { tabs, groups, closed, current: Some(b.strip.current()) }
        };
        if let Err(e) = session::save(&self.db, &s) {
            self.session_dirty.store(true, Ordering::SeqCst);
            tracing::error!(error = %e, "saving the session failed");
        }
    }

    /// Final save on a normal exit, then the clean-exit flag (a missing flag at the next start means a crash).
    pub fn shutdown(&self) {
        self.mark_session_dirty();
        self.save_session_if_dirty();
        if let Err(e) = session::mark_clean_exit(&self.db) {
            tracing::error!(error = %e, "could not record the clean exit");
        }
    }

    // ---- workspaces (D-017) ----

    pub fn create_workspace(
        &self,
        profile: &Uuid,
        name: &str,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> AppResult<Workspace> {
        let w = workspaces::create(&self.db, profile, name, color, icon)?;
        self.browser().workspaces.push(w.clone());
        Ok(w)
    }

    pub fn update_workspace(
        &self,
        id: &Uuid,
        name: Option<&str>,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> AppResult<Workspace> {
        let w = workspaces::update(&self.db, id, name, color, icon)?;
        if let Some(slot) = self.browser().workspaces.iter_mut().find(|x| x.id == *id) {
            *slot = w.clone();
        }
        Ok(w)
    }

    /// Deletes a workspace and closes its tabs. Returns the browser effects to run.
    pub fn delete_workspace(&self, id: &Uuid) -> AppResult<Vec<crate::browser::Effect>> {
        let mut b = self.browser();
        let fx = b.remove_workspace(*id).map_err(crate::commands::refused)?;
        workspaces::delete(&self.db, id)?;
        drop(b);
        self.mark_session_dirty();
        self.save_session_if_dirty();
        Ok(fx)
    }

    /// Resolves address-bar text: a search shortcut (`yt koty`, D-029), a URL or host, or a search with the
    /// configured engine.
    pub fn resolve_input(&self, input: &str) -> AppResult<String> {
        let search = self.settings().search;
        if let Some((k, query)) = search.keyword_query(input) {
            return Ok(nova_security::search_url(query, &k.url_template)?.to_string());
        }
        Ok(nova_security::resolve_address_input(input, &search.url_template)?.to_string())
    }

    /// The global database (`app.db`).
    pub fn db(&self) -> &Database {
        &self.db
    }

    /// The global database, for the debug self-test only.
    #[cfg(debug_assertions)]
    pub fn db_for_tests(&self) -> &Database {
        &self.db
    }

    pub fn set_ui_ready(&self) {
        self.ui_ready.store(true, Ordering::SeqCst);
    }

    pub fn is_ui_ready(&self) -> bool {
        self.ui_ready.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn settings_round_trip_through_core() {
        let core = AppCore::in_memory();
        let s = core.update_settings(&json!({"sidebar": {"collapsed": true}})).unwrap();
        assert!(s.sidebar.collapsed);
        assert!(core.settings().sidebar.collapsed);
        let err = core.update_settings(&json!({"sidebar": {"width": 9999}})).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(core.settings().sidebar.collapsed, "failed update leaves state unchanged");
    }

    #[test]
    fn safe_mode_shows_the_default_look_without_saving_it() {
        let core = AppCore::in_memory();
        core.update_settings(
            &json!({"appearance": {"corners": "round"}, "advanced": {"cssEnabled": true, "customCss": "a{}"},
                                     "performance": {"liveTabs": 7}}),
        )
        .unwrap();
        core.enter_safe_mode();
        let shown = core.settings();
        assert!(core.safe_mode());
        assert_eq!(shown.appearance.corners, nova_data::settings::Corners::Normal);
        assert!(!shown.advanced.css_enabled);
        assert_eq!(shown.performance.live_tabs, 7, "only the look falls back");
        let stored = settings::load(&core.db).unwrap().settings;
        assert_eq!(stored.appearance.corners, nova_data::settings::Corners::Round, "nothing saved yet");
        assert!(stored.advanced.css_enabled);
    }

    #[test]
    fn resolve_uses_configured_search_engine() {
        let core = AppCore::in_memory();
        core.update_settings(
            &json!({"search": {"engineName": "Example", "urlTemplate": "https://search.example/?s={query}"}}),
        )
        .unwrap();
        assert_eq!(core.resolve_input("hello world").unwrap(), "https://search.example/?s=hello+world");
        assert_eq!(core.resolve_input("javascript:alert(1)").unwrap_err().code, ErrorCode::Blocked);
        // Search shortcuts (D-029) win over the engine; a lone keyword or a host is left alone.
        assert_eq!(core.resolve_input("yt koty").unwrap(), "https://www.youtube.com/results?search_query=koty");
        assert_eq!(
            core.resolve_input("!w Łódź").unwrap(),
            "https://pl.wikipedia.org/w/index.php?search=%C5%81%C3%B3d%C5%BA"
        );
        assert_eq!(core.resolve_input("yt").unwrap(), "https://search.example/?s=yt");
        assert_eq!(core.resolve_input("w.pl").unwrap(), "https://w.pl/");
    }

    #[test]
    fn cannot_delete_profile_with_open_tabs() {
        let core = AppCore::in_memory();
        let p = core.create_profile("Work", None).unwrap();
        let ws = core.create_workspace(&p.id, "Work", None, None).unwrap();
        let tab = core.browser().strip.open(p.id, "https://a/", Placement::EndOf(ws.id), true);
        assert_eq!(core.delete_profile(&p.id).unwrap_err().code, ErrorCode::Conflict);
        core.browser().strip.close(tab);
        core.delete_profile(&p.id).unwrap();
    }

    #[test]
    fn profile_ids_and_engine_spec() {
        let core = AppCore::in_memory();
        let id = core.default_profile().unwrap();
        let spec = AppCore::engine_spec(&id);
        assert_eq!(spec.engine_name, format!("nova-{}", id.simple()));
        assert!(!spec.in_private);
        assert_eq!(core.profile_db(Uuid::new_v4()).err().unwrap().code, ErrorCode::NotFound);
        assert!(Arc::ptr_eq(&core.profile_db(id).unwrap(), &core.profile_db(id).unwrap()), "opened once");
    }

    #[test]
    fn starts_with_one_blank_tab_and_session_round_trips() {
        let core = AppCore::in_memory();
        assert_eq!(core.browser().strip.tabs().len(), 1);
        assert!(core.browser().strip.tabs()[0].url.is_empty());
        let p = core.default_profile().unwrap();
        core.browser().strip.open(p, "https://a.example/", Placement::End, true);
        core.mark_session_dirty();
        core.save_session_if_dirty();
        let saved = session::load(&core.db).unwrap();
        assert_eq!(saved.tabs.len(), 1, "blank tab not saved");
        assert!(saved.tabs[0].active);
        assert_eq!(saved.current, Some(core.browser().strip.current()));
    }

    #[test]
    fn crash_is_detected_from_a_missing_clean_exit() {
        let dir = std::env::temp_dir().join(format!("nova-core-crash-{}", std::process::id()));
        let paths = AppPaths::new(&dir);
        paths.ensure().unwrap();
        {
            let core = AppCore::open(paths.clone()).unwrap();
            assert!(!core.crash_recovered, "first run");
            let p = core.default_profile().unwrap();
            core.browser().strip.open(p, "https://a.example/", Placement::End, true);
            core.mark_session_dirty();
            core.save_session_if_dirty();
            // Dropped without shutdown(): like a killed process.
        }
        {
            let core = AppCore::open(paths.clone()).unwrap();
            assert!(core.crash_recovered);
            assert!(core.browser().strip.tabs().iter().any(|t| t.url == "https://a.example/"), "tabs restored");
            core.shutdown();
        }
        let core = AppCore::open(paths).unwrap();
        assert!(!core.crash_recovered, "normal exit");
        drop(core);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn workspaces_are_created_updated_and_deleted_with_their_tabs() {
        let core = AppCore::in_memory();
        assert_eq!(core.browser().workspaces.len(), 1, "Osobisty");
        let p = core.default_profile().unwrap();
        let w = core.create_workspace(&p, "Projekt", None, Some("P")).unwrap();
        core.browser().strip.open(p, "https://x/", Placement::EndOf(w.id), false);
        core.update_workspace(&w.id, Some("Projekt 2"), None, None).unwrap();
        assert_eq!(core.browser().workspaces[1].name, "Projekt 2");
        core.delete_workspace(&w.id).unwrap();
        assert!(core.browser().strip.tabs().iter().all(|t| t.url != "https://x/"));
        let last = core.browser().workspaces[0].id;
        assert_eq!(core.delete_workspace(&last).unwrap_err().code, ErrorCode::Conflict);
    }

    #[test]
    fn css_rect_conversion_and_validation() {
        let r = CssRect { x: 10.0, y: 20.5, width: 100.0, height: 50.0 };
        assert_eq!(r.to_physical(1.5).unwrap(), nova_engine::Bounds { x: 15, y: 31, width: 150, height: 75 });
        assert!(CssRect { x: f64::NAN, ..r }.to_physical(1.0).is_err());
        assert!(CssRect { width: -1.0, ..r }.to_physical(1.0).is_err());
        assert!(r.to_physical(0.0).is_err());
    }
}
