//! The whole look of NOVA as one file (`.novalook`, D-026): colours and theme, layout, buttons shown, new-tab page,
//! sidebar width, arrangement and user CSS (D-027). Importing applies it as a settings patch, so the settings
//! validation decides what is accepted; only the look sections are read from the file (never privacy, vault,
//! ad-blocking or performance settings). Saved setups (D-027) are named snapshots of the same sections, and the
//! interface background image lives next to them as one file in the data folder.

use base64::Engine as _;
use nova_data::settings::Settings;
use nova_data::setups::{self, Setup};
use serde_json::{json, Map, Value};
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::os;

/// Settings sections that make up the look.
pub const SECTIONS: [&str; 6] = ["appearance", "toolbar", "newTab", "sidebar", "arrangement", "advanced"];
const MAX_FILE: u64 = 256 * 1024;
const MAX_IMAGE: u64 = 8 * 1024 * 1024;
const BACKGROUND: &str = "ui-background";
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

/// The look sections of `s` as a settings patch (what a setup stores).
pub fn snapshot(s: &Settings) -> Value {
    let mut d = document(s);
    if let Value::Object(m) = &mut d {
        m.remove("kind");
        m.remove("version");
    }
    d
}

/// Image type from the first bytes: PNG, JPEG or WebP only.
pub fn image_mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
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

/// The default values of the look sections (for resetting one part at a time).
#[tauri::command]
pub async fn look_defaults() -> AppResult<Value> {
    Ok(defaults_patch())
}

#[tauri::command]
pub async fn setups_list(core: State<'_, AppCore>) -> AppResult<Vec<Setup>> {
    Ok(setups::list(core.db())?)
}

/// Saves the current look as a setup (same name = overwrite).
#[tauri::command]
pub async fn setup_save(core: State<'_, AppCore>, name: String) -> AppResult<Setup> {
    Ok(setups::save(core.db(), &name, snapshot(&core.settings()))?)
}

/// Applies a saved setup. Sections missing from an older setup are reset to their defaults, so applying always
/// gives the same result.
#[tauri::command]
pub async fn setup_apply(app: AppHandle, core: State<'_, AppCore>, id: Uuid) -> AppResult<Settings> {
    let setup = setups::get(core.db(), &id)?;
    let mut patch = defaults_patch();
    if let (Value::Object(p), Value::Object(look)) = (&mut patch, setup.look) {
        for k in SECTIONS {
            if let Some(v @ Value::Object(_)) = look.get(k) {
                p.insert(k.into(), v.clone());
            }
        }
    }
    crate::commands::settings_update(app.clone(), core, patch).await
}

#[tauri::command]
pub async fn setup_rename(core: State<'_, AppCore>, id: Uuid, name: String) -> AppResult<Setup> {
    Ok(setups::rename(core.db(), &id, &name)?)
}

#[tauri::command]
pub async fn setup_duplicate(core: State<'_, AppCore>, id: Uuid) -> AppResult<Setup> {
    Ok(setups::duplicate(core.db(), &id)?)
}

#[tauri::command]
pub async fn setup_delete(core: State<'_, AppCore>, id: Uuid) -> AppResult<()> {
    Ok(setups::delete(core.db(), &id)?)
}

/// Picks an image for the interface background and turns `chromeFill` to `image`. Returns None when cancelled.
#[tauri::command]
pub async fn look_background_pick(app: AppHandle, core: State<'_, AppCore>) -> AppResult<Option<Settings>> {
    let filter = os::FileFilter { name: "Obrazy (*.png, *.jpg, *.webp)", pattern: "*.png;*.jpg;*.jpeg;*.webp" };
    let path = crate::vault::on_main(&app, move |h| os::pick_open_file(h, "Wybierz obraz tła", &filter))
        .await?
        .map_err(|e| AppError::internal("file dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    let target = core.paths.root.join(BACKGROUND);
    blocking(move || {
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > MAX_IMAGE {
            return Err(invalid("Obraz jest za duży (najwyżej 8 MB)."));
        }
        let bytes = std::fs::read(&path).map_err(|_| invalid("Nie można odczytać obrazu."))?;
        if image_mime(&bytes).is_none() {
            return Err(invalid("To nie jest obraz PNG, JPEG ani WebP."));
        }
        std::fs::write(&target, bytes).map_err(|e| AppError::internal("write background", e))
    })
    .await?;
    crate::commands::settings_update(app.clone(), core, json!({"newTab": {"background": "image"}})).await.map(Some)
}

/// The background image as a data URL (the UI may only load `self` and `data:` images), or None.
#[tauri::command]
pub async fn look_background_get(core: State<'_, AppCore>) -> AppResult<Option<String>> {
    let path = core.paths.root.join(BACKGROUND);
    blocking(move || {
        let Ok(bytes) = std::fs::read(&path) else { return Ok(None) };
        Ok(image_mime(&bytes)
            .map(|m| format!("data:{m};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes))))
    })
    .await
}

/// Removes the background image; the window fill and the new tab page fall back to the theme colour.
#[tauri::command]
pub async fn look_background_clear(app: AppHandle, core: State<'_, AppCore>) -> AppResult<Settings> {
    let path = core.paths.root.join(BACKGROUND);
    let _ = std::fs::remove_file(path);
    let s = core.settings();
    let mut patch = json!({});
    if s.appearance.chrome_fill == nova_data::settings::ChromeFill::Image {
        patch["appearance"] = json!({"chromeFill": "theme"});
    }
    if s.new_tab.background == nova_data::settings::NewTabBackground::Image {
        patch["newTab"] = json!({"background": "theme"});
    }
    if patch.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(s);
    }
    crate::commands::settings_update(app.clone(), core, patch).await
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
        assert!(d["arrangement"]["sidebarOrder"].is_array() && d["advanced"]["cssEnabled"] == false);
    }

    #[test]
    fn image_types_by_content() {
        assert_eq!(image_mime(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_mime(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_mime(b"<svg onload=alert(1)>"), None);
        assert_eq!(image_mime(b"GIF89a"), None);
    }
}
