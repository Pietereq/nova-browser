//! The whole look of NOVA as one file (`.novalook`, D-026): colours and theme, layout, buttons shown, new-tab page,
//! sidebar width. Importing applies it as a settings patch, so the settings validation decides what is accepted;
//! only the look sections are read from the file (never privacy, vault, ad-blocking or performance settings).

use nova_data::settings::Settings;
use serde_json::{json, Map, Value};
use tauri::{AppHandle, State};

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::os;

/// Settings sections that make up the look.
pub const SECTIONS: [&str; 4] = ["appearance", "toolbar", "newTab", "sidebar"];
const MAX_FILE: u64 = 256 * 1024;
const KIND: &str = "nova-look";

fn invalid(msg: &str) -> AppError {
    AppError::new(ErrorCode::Validation, msg)
}

/// The look sections of `s` as a file document.
pub fn document(s: &Settings) -> Value {
    let all = serde_json::to_value(s).unwrap_or(Value::Null);
    let mut doc = Map::new();
    doc.insert("kind".into(), json!(KIND));
    doc.insert("version".into(), json!(1));
    for k in SECTIONS {
        if let Some(v) = all.get(k) {
            doc.insert(k.into(), v.clone());
        }
    }
    Value::Object(doc)
}

/// The settings patch in a look file: only the look sections, and only when the file says it is a NOVA look.
pub fn parse(raw: &str) -> Result<Value, &'static str> {
    let v: Value = serde_json::from_str(raw).map_err(|_| "not a NOVA look file")?;
    if v.get("kind").and_then(Value::as_str) != Some(KIND) {
        return Err("not a NOVA look file");
    }
    let mut patch = Map::new();
    for k in SECTIONS {
        if let Some(section @ Value::Object(_)) = v.get(k) {
            patch.insert(k.into(), section.clone());
        }
    }
    if patch.is_empty() {
        return Err("the file holds no look settings");
    }
    Ok(Value::Object(patch))
}

/// Patch that puts the look sections back to their defaults.
pub fn defaults_patch() -> Value {
    let mut d = document(&Settings::default());
    if let Value::Object(m) = &mut d {
        m.remove("kind");
        m.remove("version");
    }
    d
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::internal("join", e))?
}

/// Saves the current look as a `.novalook` file. Returns false when cancelled.
#[tauri::command]
pub async fn look_export_file(app: AppHandle, core: State<'_, AppCore>) -> AppResult<bool> {
    let doc = serde_json::to_string_pretty(&document(&core.settings())).map_err(|e| AppError::internal("look", e))?;
    let filter = os::FileFilter { name: "Wygląd NOVA (*.novalook)", pattern: "*.novalook" };
    let path = crate::vault::on_main(&app, move |h| {
        os::pick_save_file(h, "Zapisz wygląd", &filter, "Mój wygląd.novalook", "novalook")
    })
    .await?
    .map_err(|e| AppError::internal("save dialog", e))?;
    let Some(path) = path else { return Ok(false) };
    blocking(move || std::fs::write(&path, doc).map_err(|e| AppError::internal("write look", e)).map(|_| true)).await
}

/// Applies a `.novalook` file. Returns the new settings, or None when cancelled.
#[tauri::command]
pub async fn look_import_file(app: AppHandle, core: State<'_, AppCore>) -> AppResult<Option<Settings>> {
    let filter = os::FileFilter { name: "Wygląd NOVA (*.novalook)", pattern: "*.novalook;*.json" };
    let path = crate::vault::on_main(&app, move |h| os::pick_open_file(h, "Wybierz plik wyglądu", &filter))
        .await?
        .map_err(|e| AppError::internal("file dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    let patch = blocking(move || {
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > MAX_FILE {
            return Err(invalid("Plik wyglądu jest za duży."));
        }
        let raw = std::fs::read_to_string(&path).map_err(|_| invalid("Nie można odczytać pliku."))?;
        parse(&raw).map_err(|_| invalid("To nie jest plik wyglądu NOVA."))
    })
    .await?;
    crate::commands::settings_update(app.clone(), core, patch).await.map(Some)
}

/// Puts colours, layout, buttons, the new-tab page and the sidebar width back to their defaults.
#[tauri::command]
pub async fn look_reset(app: AppHandle, core: State<'_, AppCore>) -> AppResult<Settings> {
    crate::commands::settings_update(app.clone(), core, defaults_patch()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_only_look_sections() {
        let mut s = Settings::default();
        s.appearance.accent_color = "#123456".into();
        s.toolbar.history = false;
        s.performance.live_tabs = 9;
        let doc = document(&s);
        assert!(doc.get("performance").is_none() && doc.get("privacy").is_none(), "no other settings in the file");
        let patch = parse(&doc.to_string()).unwrap();
        assert_eq!(patch["appearance"]["accentColor"], "#123456");
        assert_eq!(patch["toolbar"]["history"], false);
    }

    #[test]
    fn rejects_foreign_files_and_drops_other_sections() {
        assert!(parse("{}").is_err());
        assert!(parse("not json").is_err());
        assert!(parse(r#"{"kind":"nova-look"}"#).is_err(), "nothing to apply");
        let p = parse(r#"{"kind":"nova-look","privacy":{"sendDoNotTrack":true},"toolbar":{"history":false}}"#).unwrap();
        assert!(p.get("privacy").is_none());
        assert_eq!(p["toolbar"]["history"], false);
        let d = defaults_patch();
        assert!(d.get("kind").is_none() && d["appearance"]["sidebarSide"] == "left");
    }
}
