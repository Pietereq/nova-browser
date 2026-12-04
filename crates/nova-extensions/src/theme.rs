//! Colours of a Chrome Web Store theme (D-023): `manifest.json` → `theme.colors`. Images and tints are not used.

use std::io::{Cursor, Read};

use serde_json::Value;

use crate::{ExtError, Result};

/// The theme colours NOVA maps onto its palette (`[r, g, b]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeColors {
    pub name: String,
    pub frame: Option<[u8; 3]>,
    pub toolbar: Option<[u8; 3]>,
    pub text: Option<[u8; 3]>,
    pub muted: Option<[u8; 3]>,
    pub link: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
}

const MAX_JSON: u64 = 1 << 20;

fn read_entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let f = zip.by_name(name).ok()?;
    let mut s = String::new();
    f.take(MAX_JSON).read_to_string(&mut s).ok()?;
    Some(s.trim_start_matches('\u{feff}').to_string())
}

fn color(v: &Value) -> Option<[u8; 3]> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let c = |i: usize| a[i].as_u64().filter(|n| *n <= 255).map(|n| n as u8);
    Some([c(0)?, c(1)?, c(2)?])
}

/// Reads the colours of a theme package (the ZIP inside a verified CRX).
pub fn read_chrome_theme(zip: &[u8]) -> Result<ThemeColors> {
    let mut z = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| ExtError::Format(format!("zip: {e}")))?;
    let raw = read_entry(&mut z, "manifest.json").ok_or_else(|| ExtError::Manifest("manifest.json missing".into()))?;
    let m: Value = serde_json::from_str(&raw).map_err(|e| ExtError::Manifest(format!("manifest.json: {e}")))?;
    let theme = m.get("theme").ok_or_else(|| ExtError::Unsupported("this package is not a theme".into()))?;
    let colors = &theme["colors"];
    let first = |keys: &[&str]| keys.iter().find_map(|k| color(&colors[*k]));
    let mut name = m["name"].as_str().unwrap_or("Motyw Chrome").to_string();
    if let Some(key) = name.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")).map(str::to_string) {
        let mut langs = vec!["pl".to_string()];
        langs.extend(m["default_locale"].as_str().map(str::to_string));
        langs.push("en".into());
        name = langs
            .iter()
            .find_map(|l| {
                let msgs: Value =
                    serde_json::from_str(&read_entry(&mut z, &format!("_locales/{l}/messages.json"))?).ok()?;
                let (_, v) = msgs.as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key))?;
                v["message"].as_str().map(str::to_string)
            })
            .unwrap_or(key);
    }
    let out = ThemeColors {
        name: name.chars().take(40).collect(),
        frame: first(&["frame"]),
        toolbar: first(&["toolbar", "omnibox_background"]),
        text: first(&["tab_text", "bookmark_text", "toolbar_text", "omnibox_text", "ntp_text"]),
        muted: first(&["tab_background_text"]),
        link: first(&["ntp_link"]),
        background: first(&["ntp_background"]),
    };
    if out.frame.is_none() && out.toolbar.is_none() && out.background.is_none() {
        return Err(ExtError::Unsupported("this theme has no colours (images only)".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(files: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, c) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(c.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_theme_colours_and_localized_name() {
        let z = zip_with(&[
            (
                "manifest.json",
                r#"{"manifest_version":3,"name":"__MSG_n__","default_locale":"en","version":"1",
                   "theme":{"colors":{"frame":[10,20,30],"toolbar":[40,50,60],"bookmark_text":[250,250,250],"ntp_link":[255,0,0,1]},
                            "images":{"theme_frame":"f.png"}}}"#,
            ),
            ("_locales/en/messages.json", r#"{"N":{"message":"Night"}}"#),
        ]);
        let t = read_chrome_theme(&z).unwrap();
        assert_eq!(t.name, "Night");
        assert_eq!(
            (t.frame, t.toolbar, t.text, t.link),
            (Some([10, 20, 30]), Some([40, 50, 60]), Some([250, 250, 250]), Some([255, 0, 0]))
        );
    }

    #[test]
    fn refuses_non_themes_and_image_only_themes() {
        let ext = zip_with(&[("manifest.json", r#"{"manifest_version":3,"name":"x","version":"1"}"#)]);
        assert!(matches!(read_chrome_theme(&ext), Err(ExtError::Unsupported(_))));
        let img =
            zip_with(&[("manifest.json", r#"{"name":"x","version":"1","theme":{"images":{"theme_frame":"a.png"}}}"#)]);
        assert!(read_chrome_theme(&img).is_err());
        let bad = zip_with(&[("manifest.json", r#"{"name":"x","theme":{"colors":{"frame":[300,0,0]}}}"#)]);
        assert!(read_chrome_theme(&bad).is_err(), "out-of-range colour ignored → no colours");
        assert!(read_chrome_theme(b"not a zip").is_err());
    }
}
