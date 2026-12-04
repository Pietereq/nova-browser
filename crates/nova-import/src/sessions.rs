//! Open tabs (Stage 6b). Chromium writes an undocumented binary command log (SNSS) in `Sessions/`; Firefox writes
//! JSON compressed with LZ4 ("mozLz4") in `sessionstore*.jsonlz4`. Both are read best-effort: any unexpected
//! structure stops parsing with an error instead of guessing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{ImportError, Result};

/// Session files larger than this are not read.
pub const MAX_SESSION_BYTES: u64 = 64 * 1024 * 1024;
/// At most this many tabs are imported.
pub const MAX_TABS: usize = 500;

/// A tab that was open in the other browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    /// Windows numbered from 0 in the order the browser lists them.
    pub window: u32,
}

fn read_limited(path: &Path, browser: &str) -> Result<Vec<u8>> {
    if std::fs::metadata(path)?.len() > MAX_SESSION_BYTES {
        return Err(ImportError::format("otwarte karty", "file too large"));
    }
    std::fs::read(path).map_err(|e| {
        if matches!(e.raw_os_error(), Some(32) | Some(33)) {
            ImportError::Locked(browser.into())
        } else {
            e.into()
        }
    })
}

/// Only web pages are opened as imported tabs (not `chrome://`, `about:`, `file:`, extension pages, ...).
pub fn is_web_page(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

// ---- Chromium ----

/// The newest session file of a Chromium profile: `Sessions/Session_<time>` (Chromium 100+), else the older
/// `Current Session` in the profile folder.
pub(crate) fn chromium_file(profile: &Path) -> Option<PathBuf> {
    let newest = std::fs::read_dir(profile.join("Sessions"))
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let t: u64 = name.strip_prefix("Session_")?.parse().ok()?;
            Some((t, e.path()))
        })
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p);
    newest.or_else(|| Some(profile.join("Current Session")).filter(|p| p.is_file()))
}

pub(crate) fn chromium_tabs(path: &Path, browser: &str) -> Result<Vec<OpenTab>> {
    parse_snss(&read_limited(path, browser)?)
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn i32(&mut self) -> Option<i32> {
        self.take(4).map(|s| i32::from_le_bytes(s.try_into().unwrap_or_default()))
    }
    fn align(&mut self) {
        self.pos = (self.pos + 3) & !3;
    }
    /// Pickle string: length, bytes, padding to 4.
    fn string(&mut self) -> Option<String> {
        let n = usize::try_from(self.i32()?).ok()?;
        let s = String::from_utf8_lossy(self.take(n)?).into_owned();
        self.align();
        Some(s)
    }
    /// Pickle string16: length in UTF-16 units, data, padding to 4.
    fn string16(&mut self) -> Option<String> {
        let n = usize::try_from(self.i32()?).ok()?;
        let raw = self.take(n.checked_mul(2)?)?;
        let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        self.align();
        Some(String::from_utf16_lossy(&units))
    }
}

#[derive(Default)]
struct SnssTab {
    window: Option<i32>,
    index: i32,
    navs: HashMap<i32, (String, String)>,
    selected: Option<i32>,
    pinned: bool,
}

// Command ids of Chromium's session service (components/sessions/core/session_service_commands.cc).
const SET_TAB_WINDOW: u8 = 0;
const SET_TAB_INDEX_IN_WINDOW: u8 = 2;
const UPDATE_TAB_NAVIGATION: u8 = 6;
const SET_SELECTED_NAVIGATION_INDEX: u8 = 7;
const SET_WINDOW_TYPE: u8 = 9;
const SET_PINNED_STATE: u8 = 12;
const TAB_CLOSED: u8 = 16;
const WINDOW_CLOSED: u8 = 17;

fn pair(p: &[u8]) -> Option<(i32, i32)> {
    let mut r = Reader { b: p, pos: 0 };
    Some((r.i32()?, r.i32()?))
}

pub fn parse_snss(data: &[u8]) -> Result<Vec<OpenTab>> {
    let bad = |m: &str| ImportError::format("otwarte karty", m);
    if data.len() < 8 || &data[..4] != b"SNSS" {
        return Err(bad("not an SNSS file"));
    }
    let version = i32::from_le_bytes(data[4..8].try_into().unwrap_or_default());
    if !(1..=3).contains(&version) {
        return Err(bad(&format!("unknown SNSS version {version}")));
    }
    let mut tabs: HashMap<i32, SnssTab> = HashMap::new();
    let mut window_type: HashMap<i32, i32> = HashMap::new();
    let mut window_order: Vec<i32> = vec![];
    let mut pos = 8;
    while pos + 2 <= data.len() {
        let size = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2;
        if size == 0 {
            continue;
        }
        let Some(cmd) = data.get(pos..pos + size) else { break }; // a partly written last command
        pos += size;
        let (id, p) = (cmd[0], &cmd[1..]);
        match id {
            SET_TAB_WINDOW => {
                if let Some((w, t)) = pair(p) {
                    tabs.entry(t).or_default().window = Some(w);
                    if !window_order.contains(&w) {
                        window_order.push(w);
                    }
                }
            }
            SET_TAB_INDEX_IN_WINDOW => {
                if let Some((t, i)) = pair(p) {
                    tabs.entry(t).or_default().index = i;
                }
            }
            SET_SELECTED_NAVIGATION_INDEX => {
                if let Some((t, i)) = pair(p) {
                    tabs.entry(t).or_default().selected = Some(i);
                }
            }
            SET_WINDOW_TYPE => {
                if let Some((w, ty)) = pair(p) {
                    window_type.insert(w, ty);
                }
            }
            SET_PINNED_STATE => {
                if let (Some(t), Some(&b)) = (p.get(..4), p.get(4)) {
                    let t = i32::from_le_bytes(t.try_into().unwrap_or_default());
                    tabs.entry(t).or_default().pinned = b != 0;
                }
            }
            TAB_CLOSED => {
                if let Some(t) = p.get(..4) {
                    tabs.remove(&i32::from_le_bytes(t.try_into().unwrap_or_default()));
                }
            }
            WINDOW_CLOSED => {
                if let Some(w) = p.get(..4) {
                    let w = i32::from_le_bytes(w.try_into().unwrap_or_default());
                    tabs.retain(|_, t| t.window != Some(w));
                }
            }
            UPDATE_TAB_NAVIGATION => {
                // Pickle: payload size, then tab id, navigation index, URL, title, ...
                let mut r = Reader { b: p, pos: 4 };
                let parsed = (|| Some((r.i32()?, r.i32()?, r.string()?, r.string16()?)))();
                if let Some((t, i, url, title)) = parsed {
                    tabs.entry(t).or_default().navs.insert(i, (url, title));
                }
            }
            _ => {}
        }
    }
    // Normal browser windows only (type 0); popups and app windows are not tabs the user arranged.
    let mut out: Vec<(usize, i32, OpenTab)> = tabs
        .into_values()
        .filter_map(|t| {
            let w = t.window?;
            if window_type.get(&w).is_some_and(|ty| *ty != 0) {
                return None;
            }
            let nav = t
                .selected
                .and_then(|s| t.navs.get(&s))
                .or_else(|| t.navs.iter().max_by_key(|(i, _)| **i).map(|x| x.1))?;
            let order = window_order.iter().position(|x| *x == w).unwrap_or(usize::MAX);
            Some((order, t.index, OpenTab { url: nav.0.clone(), title: nav.1.clone(), pinned: t.pinned, window: 0 }))
        })
        .collect();
    out.sort_by_key(|(w, i, _)| (*w, *i));
    let mut windows: Vec<usize> = out.iter().map(|x| x.0).collect();
    windows.dedup();
    Ok(out
        .into_iter()
        .take(MAX_TABS)
        .map(|(w, _, mut t)| {
            t.window = windows.iter().position(|x| *x == w).unwrap_or(0) as u32;
            t
        })
        .collect())
}

// ---- Firefox ----

/// The newest Firefox session file: written on exit (`sessionstore.jsonlz4`) or while running
/// (`sessionstore-backups/recovery.jsonlz4`, with `recovery.baklz4` as the previous copy).
pub(crate) fn firefox_file(profile: &Path) -> Option<PathBuf> {
    ["sessionstore.jsonlz4", r"sessionstore-backups\recovery.jsonlz4", r"sessionstore-backups\recovery.baklz4"]
        .iter()
        .map(|p| profile.join(p))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// Decodes a mozLz4 file: magic `mozLz40\0`, uncompressed size (u32 LE), one LZ4 block.
pub fn mozlz4(data: &[u8]) -> Result<Vec<u8>> {
    let bad = |m: &str| ImportError::format("otwarte karty", m);
    if data.len() < 12 || &data[..8] != b"mozLz40\0" {
        return Err(bad("not a mozLz4 file"));
    }
    let size = u32::from_le_bytes(data[8..12].try_into().unwrap_or_default()) as usize;
    if size as u64 > 4 * MAX_SESSION_BYTES {
        return Err(bad("session too large"));
    }
    lz4_flex::block::decompress(&data[12..], size).map_err(|e| bad(&e.to_string()))
}

pub(crate) fn firefox_tabs(path: &Path, browser: &str) -> Result<Vec<OpenTab>> {
    let json = mozlz4(&read_limited(path, browser)?)?;
    let v: Value = serde_json::from_slice(&json).map_err(|e| ImportError::format("otwarte karty", e))?;
    let windows =
        v.get("windows").and_then(Value::as_array).ok_or_else(|| ImportError::format("otwarte karty", "no windows"))?;
    let mut out = vec![];
    for (wi, w) in windows.iter().enumerate() {
        if w.get("isPopup").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        for t in w.get("tabs").and_then(Value::as_array).into_iter().flatten() {
            if t.get("hidden").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(entries) = t.get("entries").and_then(Value::as_array).filter(|e| !e.is_empty()) else { continue };
            // `index` is 1-based; missing means the last entry.
            let i =
                t.get("index").and_then(Value::as_u64).map_or(entries.len(), |i| i as usize).clamp(1, entries.len());
            let e = &entries[i - 1];
            let Some(url) = e.get("url").and_then(Value::as_str) else { continue };
            out.push(OpenTab {
                url: url.to_string(),
                title: e.get("title").and_then(Value::as_str).unwrap_or_default().to_string(),
                pinned: t.get("pinned").and_then(Value::as_bool).unwrap_or(false),
                window: wi as u32,
            });
            if out.len() >= MAX_TABS {
                return Ok(out);
            }
        }
    }
    Ok(out)
}
