//! Theme files (D-023): export and import of `.novatheme` files, and the colours of Chrome Web Store themes
//! (from a store link or a `.crx` file, signature checked; images are not used).

use nova_data::settings::CustomTheme;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use ts_rs::TS;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::extensions::ext_err;
use crate::os;

const FORMAT: &str = "nova-theme";
const MAX_FILE: u64 = 64 * 1024;

/// A theme read from a file or a Chrome theme: the five base colours and an accent when the source has one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ImportedTheme {
    pub theme: CustomTheme,
    pub accent: Option<String>,
}

/// The `.novatheme` document.
#[derive(Debug, Serialize, Deserialize)]
struct ThemeFile {
    format: String,
    version: u32,
    name: String,
    colors: FileColors,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileColors {
    background: String,
    surface: String,
    line: String,
    text: String,
    muted: String,
    accent: Option<String>,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Validation, msg)
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `a` moved towards `b` by `t` (0..1).
fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round().clamp(0.0, 255.0) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses and checks a `.novatheme` document.
fn parse_file(raw: &str) -> AppResult<ImportedTheme> {
    let f: ThemeFile = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| invalid(format!("not a NOVA theme file: {e}")))?;
    if f.format != FORMAT || f.version != 1 {
        return Err(invalid("not a NOVA theme file (format or version)"));
    }
    let lower = |s: &str| s.to_ascii_lowercase();
    let theme = CustomTheme {
        name: f.name.trim().chars().take(40).collect(),
        background: lower(&f.colors.background),
        surface: lower(&f.colors.surface),
        line: lower(&f.colors.line),
        text: lower(&f.colors.text),
        muted: lower(&f.colors.muted),
    };
    theme.validate()?;
    let accent = f.colors.accent.map(|a| lower(&a));
    if accent.as_deref().is_some_and(|a| !is_hex(a)) {
        return Err(invalid("accent: expected #rrggbb"));
    }
    Ok(ImportedTheme { theme, accent })
}

fn to_file(t: &CustomTheme, accent: &str) -> String {
    let f = ThemeFile {
        format: FORMAT.into(),
        version: 1,
        name: t.name.clone(),
        colors: FileColors {
            background: t.background.clone(),
            surface: t.surface.clone(),
            line: t.line.clone(),
            text: t.text.clone(),
            muted: t.muted.clone(),
            accent: Some(accent.to_string()),
        },
    };
    serde_json::to_string_pretty(&f).unwrap_or_default()
}

/// Chrome theme colours → NOVA base colours (missing ones are derived).
fn from_chrome(c: nova_extensions::ThemeColors) -> AppResult<ImportedTheme> {
    let bg = c.frame.or(c.background).or(c.toolbar).ok_or_else(|| invalid("theme has no colours"))?;
    let surface = c.toolbar.unwrap_or_else(|| mix(bg, [255, 255, 255], 0.08));
    let light = nova_data::settings::luminance(&hex(bg)) > 0.4;
    let text = c.text.unwrap_or(if light { [23, 32, 43] } else { [230, 234, 240] });
    let muted = c.muted.unwrap_or_else(|| mix(text, bg, 0.4));
    let theme = CustomTheme {
        name: if c.name.trim().is_empty() { "Motyw Chrome".into() } else { c.name },
        background: hex(bg),
        surface: hex(surface),
        line: hex(mix(surface, text, 0.15)),
        text: hex(text),
        muted: hex(muted),
    };
    theme.validate()?;
    Ok(ImportedTheme { theme, accent: c.link.map(hex) })
}

fn theme_from_crx(bytes: &[u8], expected_id: Option<&str>) -> AppResult<ImportedTheme> {
    let (v, zip) = nova_extensions::verify_crx(bytes, expected_id).map_err(ext_err)?;
    tracing::info!(id = %v.id, "theme package verified");
    from_chrome(nova_extensions::read_chrome_theme(zip).map_err(ext_err)?)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::internal("join", e))?
}

#[tauri::command]
pub async fn theme_import_file(app: AppHandle) -> AppResult<Option<ImportedTheme>> {
    let filter = os::FileFilter { name: "Motyw NOVA (*.novatheme)", pattern: "*.novatheme;*.json" };
    let path = crate::vault::on_main(&app, move |h| os::pick_open_file(h, "Wybierz plik motywu", &filter))
        .await?
        .map_err(|e| AppError::internal("file dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    blocking(move || {
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > MAX_FILE {
            return Err(invalid("theme file too large"));
        }
        let raw = std::fs::read_to_string(&path).map_err(|_| invalid("theme file is not readable text"))?;
        parse_file(&raw).map(Some)
    })
    .await
}

/// Saves `theme` (with `accent`) as a `.novatheme` file. Returns false when cancelled.
#[tauri::command]
pub async fn theme_export_file(app: AppHandle, theme: CustomTheme, accent: String) -> AppResult<bool> {
    theme.validate()?;
    if !is_hex(&accent) {
        return Err(invalid("accent: expected #rrggbb"));
    }
    let filter = os::FileFilter { name: "Motyw NOVA (*.novatheme)", pattern: "*.novatheme" };
    let file = format!("{}.novatheme", theme.name.replace(|c: char| !c.is_alphanumeric() && c != ' ' && c != '-', ""));
    let path = crate::vault::on_main(&app, move |h| os::pick_save_file(h, "Zapisz motyw", &filter, &file, "novatheme"))
        .await?
        .map_err(|e| AppError::internal("save dialog", e))?;
    let Some(path) = path else { return Ok(false) };
    let doc = to_file(&theme, &accent);
    blocking(move || std::fs::write(&path, doc).map_err(|e| AppError::internal("write theme", e)).map(|_| true)).await
}

/// Colours of a Chrome Web Store / Edge Add-ons theme from its store link.
#[tauri::command]
pub async fn theme_import_chrome(link: String) -> AppResult<ImportedTheme> {
    let (store, id) = nova_extensions::parse_store_link(&link)
        .ok_or_else(|| invalid("not a Chrome Web Store or Edge Add-ons link").with_field("link"))?;
    blocking(move || {
        let bytes = os::https_get(&store.download_url(&id), nova_extensions::MAX_CRX_BYTES)
            .map_err(|e| AppError::new(ErrorCode::Engine, format!("download failed: {e}")))?;
        theme_from_crx(&bytes, Some(&id))
    })
    .await
}

/// Colours of a Chrome theme from a `.crx` file.
#[tauri::command]
pub async fn theme_import_crx(app: AppHandle) -> AppResult<Option<ImportedTheme>> {
    let filter = os::FileFilter { name: "Motyw Chrome (*.crx)", pattern: "*.crx" };
    let path = crate::vault::on_main(&app, move |h| os::pick_open_file(h, "Wybierz plik motywu Chrome", &filter))
        .await?
        .map_err(|e| AppError::internal("file dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    blocking(move || {
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > nova_extensions::MAX_CRX_BYTES as u64 {
            return Err(invalid("package too large"));
        }
        let bytes = std::fs::read(&path).map_err(|e| AppError::internal("read crx", e))?;
        theme_from_crx(&bytes, None).map(Some)
    })
    .await
}

/// Self-test entry: the same path as [`theme_import_chrome`] without IPC.
pub fn import_chrome_blocking(link: &str) -> AppResult<ImportedTheme> {
    let (store, id) = nova_extensions::parse_store_link(link).ok_or_else(|| invalid("link"))?;
    let bytes = os::https_get(&store.download_url(&id), nova_extensions::MAX_CRX_BYTES)
        .map_err(|e| AppError::new(ErrorCode::Engine, format!("download failed: {e}")))?;
    theme_from_crx(&bytes, Some(&id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(hex: &str) -> [u8; 3] {
        let h = hex.trim_start_matches('#');
        let c = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
        [c(0), c(2), c(4)]
    }

    #[test]
    fn theme_file_round_trip_and_checks() {
        let t = CustomTheme { name: "Las nocą".into(), ..CustomTheme::default() };
        let doc = to_file(&t, "#3fb68b");
        let back = parse_file(&doc).unwrap();
        assert_eq!(back.theme, t);
        assert_eq!(back.accent.as_deref(), Some("#3fb68b"));
        assert!(parse_file(&doc.replace("nova-theme", "other")).is_err());
        assert!(parse_file(&doc.replace("#3fb68b", "red")).is_err());
        assert!(parse_file(&doc.replace(&t.text, "url(x)")).is_err());
        assert!(parse_file("{}").is_err());
    }

    #[test]
    fn chrome_colours_fill_missing_ones() {
        let c = nova_extensions::ThemeColors { name: "Sky".into(), frame: Some([240, 244, 250]), ..Default::default() };
        let t = from_chrome(c).unwrap();
        assert_eq!(t.theme.background, "#f0f4fa");
        assert!(t.theme.is_light());
        assert_eq!(t.theme.text, "#17202b", "dark text on a light frame");
        assert_eq!(t.accent, None);
        assert_eq!(rgb("#0a141e"), [10, 20, 30]);
        assert!(from_chrome(nova_extensions::ThemeColors::default()).is_err());
    }
}
