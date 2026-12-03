//! Application core: state and logic behind the IPC commands, independent of Tauri and WebView2 so it
//! can be unit-tested. Commands stay thin: validate/convert → call `AppCore` → map errors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use nova_data::profiles::{self, Profile};
use nova_data::session;
use nova_data::settings::{self, Settings};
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
    pub paths: AppPaths,
    pub settings_recovered: bool,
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
        // Restore the last session lazily (D-015). A damaged session is logged and replaced, never fatal.
        let (saved, active) = session::load(&db).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "saved session unreadable; starting with a new tab");
            (vec![], None)
        });
        let mut strip = TabStrip::restore(saved, active);
        if strip.tabs().is_empty() {
            strip.open(default.id, "", Placement::End, true);
        }
        Ok(Self {
            db,
            settings: RwLock::new(loaded.settings),
            browser: Mutex::new(BrowserState::new(strip)),
            profile_dbs: Mutex::new(HashMap::new()),
            in_memory,
            session_dirty: AtomicBool::new(false),
            ui_ready: AtomicBool::new(false),
            paths,
            settings_recovered: loaded.recovered,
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

    pub fn profiles(&self) -> AppResult<Vec<Profile>> {
        Ok(profiles::list(&self.db)?)
    }

    pub fn create_profile(&self, name: &str, color: Option<&str>) -> AppResult<Profile> {
        Ok(profiles::create(&self.db, name, color)?)
    }

    pub fn rename_profile(&self, id: &Uuid, name: &str) -> AppResult<Profile> {
        Ok(profiles::rename(&self.db, id, name)?)
    }

    pub fn delete_profile(&self, id: &Uuid) -> AppResult<Profile> {
        if self.browser().strip.has_profile(*id) {
            return Err(AppError::new(ErrorCode::Conflict, "Close this profile's tabs before deleting it."));
        }
        let p = profiles::delete(&self.db, id)?;
        self.profile_dbs.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        Ok(p)
    }

    pub fn browser(&self) -> MutexGuard<'_, BrowserState> {
        self.browser.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn default_profile(&self) -> AppResult<Uuid> {
        Ok(profiles::ensure_default(&self.db)?.id)
    }

    /// Checks that a profile exists (`None` → default profile).
    pub fn profile_id(&self, id: Option<Uuid>) -> AppResult<Uuid> {
        match id {
            Some(id) => Ok(profiles::get(&self.db, &id)?.id),
            None => self.default_profile(),
        }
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
        let (tabs, active) = self.browser().strip.session();
        if let Err(e) = session::save(&self.db, &tabs, active) {
            self.session_dirty.store(true, Ordering::SeqCst);
            tracing::error!(error = %e, "saving the session failed");
        }
    }

    /// Resolves address-bar text using the configured search engine.
    pub fn resolve_input(&self, input: &str) -> AppResult<String> {
        let template = self.settings().search.url_template;
        Ok(nova_security::resolve_address_input(input, &template)?.to_string())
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
    fn resolve_uses_configured_search_engine() {
        let core = AppCore::in_memory();
        core.update_settings(
            &json!({"search": {"engineName": "Example", "urlTemplate": "https://search.example/?s={query}"}}),
        )
        .unwrap();
        assert_eq!(core.resolve_input("hello world").unwrap(), "https://search.example/?s=hello+world");
        assert_eq!(core.resolve_input("javascript:alert(1)").unwrap_err().code, ErrorCode::Blocked);
    }

    #[test]
    fn cannot_delete_profile_with_open_tabs() {
        let core = AppCore::in_memory();
        let p = core.create_profile("Work", None).unwrap();
        let tab = core.browser().strip.open(p.id, "https://a/", Placement::End, true);
        assert_eq!(core.delete_profile(&p.id).unwrap_err().code, ErrorCode::Conflict);
        core.browser().strip.close(tab);
        core.delete_profile(&p.id).unwrap();
    }

    #[test]
    fn profile_ids_and_engine_spec() {
        let core = AppCore::in_memory();
        let id = core.profile_id(None).unwrap();
        let spec = AppCore::engine_spec(&id);
        assert_eq!(spec.engine_name, format!("nova-{}", id.simple()));
        assert!(!spec.in_private);
        assert_eq!(core.profile_id(Some(Uuid::new_v4())).unwrap_err().code, ErrorCode::NotFound);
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
        let (saved, active) = session::load(&core.db).unwrap();
        assert_eq!(saved.len(), 1, "blank tab not saved");
        assert_eq!(active, Some(0));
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
