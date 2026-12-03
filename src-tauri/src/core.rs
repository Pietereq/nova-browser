//! Application core: state and logic behind the IPC commands, independent of Tauri and WebView2 so it
//! can be unit-tested. Commands stay thin: validate/convert → call `AppCore` → map errors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use nova_data::profiles::{self, Profile};
use nova_data::settings::{self, Settings};
use nova_engine::{ProfileSpec, ViewId};
use nova_storage::{Database, APP_MIGRATIONS};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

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
    /// Which profile each open content view belongs to.
    views: Mutex<HashMap<ViewId, Uuid>>,
    ui_ready: AtomicBool,
    pub paths: AppPaths,
    pub settings_recovered: bool,
}

impl AppCore {
    pub fn open(paths: AppPaths) -> AppResult<Self> {
        let db = Database::open(&paths.app_db, APP_MIGRATIONS).map_err(nova_data::DataError::from)?;
        Self::with_db(db, paths)
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        Self::with_db(db, AppPaths::new(std::path::Path::new("memory"))).unwrap()
    }

    fn with_db(db: Database, paths: AppPaths) -> AppResult<Self> {
        profiles::ensure_default(&db)?;
        let loaded = settings::load(&db)?;
        Ok(Self {
            db,
            settings: RwLock::new(loaded.settings),
            views: Mutex::new(HashMap::new()),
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
        if self.views.lock().unwrap_or_else(|e| e.into_inner()).values().any(|p| p == id) {
            return Err(AppError::new(ErrorCode::Conflict, "Close this profile's tabs before deleting it."));
        }
        Ok(profiles::delete(&self.db, id)?)
    }

    /// Resolves address-bar text using the configured search engine.
    pub fn resolve_input(&self, input: &str) -> AppResult<String> {
        let template = self.settings().search.url_template;
        Ok(nova_security::resolve_address_input(input, &template)?.to_string())
    }

    /// Profile to open a view in (`None` → default profile).
    pub fn profile_for_view(&self, id: Option<Uuid>) -> AppResult<(Uuid, ProfileSpec)> {
        let p = match id {
            Some(id) => profiles::get(&self.db, &id)?,
            None => profiles::ensure_default(&self.db)?,
        };
        Ok((p.id, ProfileSpec { engine_name: p.engine_profile_name(), in_private: false }))
    }

    pub fn register_view(&self, view: ViewId, profile: Uuid) {
        self.views.lock().unwrap_or_else(|e| e.into_inner()).insert(view, profile);
    }

    pub fn unregister_view(&self, view: ViewId) {
        self.views.lock().unwrap_or_else(|e| e.into_inner()).remove(&view);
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
    fn cannot_delete_profile_with_open_views() {
        let core = AppCore::in_memory();
        let p = core.create_profile("Work", None).unwrap();
        core.register_view(7, p.id);
        assert_eq!(core.delete_profile(&p.id).unwrap_err().code, ErrorCode::Conflict);
        core.unregister_view(7);
        core.delete_profile(&p.id).unwrap();
    }

    #[test]
    fn default_profile_spec() {
        let core = AppCore::in_memory();
        let (id, spec) = core.profile_for_view(None).unwrap();
        assert_eq!(spec.engine_name, format!("nova-{}", id.simple()));
        assert!(!spec.in_private);
        assert_eq!(core.profile_for_view(Some(Uuid::new_v4())).unwrap_err().code, ErrorCode::NotFound);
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
