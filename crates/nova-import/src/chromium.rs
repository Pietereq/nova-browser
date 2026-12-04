//! Chromium-family browsers (Chrome, Edge, Brave, Opera): `Local State` lists profiles, `Bookmarks` is JSON,
//! `History` is SQLite. Times are microseconds since 1601-01-01 (Windows epoch).

use std::collections::HashMap;
use std::path::Path;

use nova_data::{bookmarks::ImportNode, history::ImportedPage};
use serde_json::Value;

use crate::{source, BrowserKind, ImportData, ImportError, Result, Selection, SourceProfile, TempCopy};
use crate::{MAX_BOOKMARK_NODES, MAX_JSON_BYTES, MAX_PAGES, MAX_VISITS};

/// Microseconds between 1601-01-01 and 1970-01-01.
const EPOCH_DELTA_US: i64 = 11_644_473_600_000_000;

pub(crate) fn to_unix_ms(webkit_us: i64) -> Option<i64> {
    (webkit_us > EPOCH_DELTA_US).then(|| (webkit_us - EPOCH_DELTA_US) / 1000)
}

fn read_json(path: &Path, what: &'static str) -> Result<Value> {
    let len = std::fs::metadata(path)?.len();
    if len > MAX_JSON_BYTES {
        return Err(ImportError::format(what, "file too large"));
    }
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| ImportError::format(what, e))
}

/// Profiles listed in `<user data>/Local State`, keeping only folders that exist. Without a readable
/// `Local State`, a `Default` folder still counts.
pub(crate) fn profiles(kind: BrowserKind, user_data: &Path) -> Vec<SourceProfile> {
    if !user_data.is_dir() {
        return vec![];
    }
    let mut found: Vec<(String, String)> = vec![];
    match read_json(&user_data.join("Local State"), "Local State") {
        Ok(state) => {
            if let Some(cache) = state.pointer("/profile/info_cache").and_then(Value::as_object) {
                for (dir, info) in cache {
                    let name = info.get("name").and_then(Value::as_str).unwrap_or(dir).to_string();
                    found.push((dir.clone(), name));
                }
            }
        }
        Err(e) => tracing::warn!(browser = kind.name(), error = %e, "Local State not readable"),
    }
    if found.is_empty() {
        found.push(("Default".into(), "Default".into()));
    }
    // "Default" first, then "Profile 1", "Profile 2", ... in numeric order.
    found.sort_by_key(|(dir, _)| (dir != "Default", dir.len(), dir.clone()));
    found
        .into_iter()
        .filter(|(dir, _)| !dir.contains(['/', '\\']) && dir != ".." && user_data.join(dir).is_dir())
        .map(|(dir, name)| source(kind, &dir, name, user_data.join(&dir)))
        .filter(|s| s.has_bookmarks || s.has_history)
        .collect()
}

/// Opera keeps one profile directly in its folder (older versions) or in `Default` (newer ones).
pub(crate) fn opera_profile(kind: BrowserKind, dir: &Path) -> Option<SourceProfile> {
    let (path, sub) = if dir.join(r"Default\Bookmarks").is_file() || dir.join(r"Default\History").is_file() {
        (dir.join("Default"), "Default")
    } else {
        (dir.to_path_buf(), "")
    };
    let s = source(kind, sub, "Opera".into(), path);
    (s.has_bookmarks || s.has_history).then_some(s)
}

pub(crate) fn read(src: &SourceProfile, what: Selection) -> Result<ImportData> {
    let mut data = ImportData::default();
    let mut first_error = None;
    let mut ok = false;
    if what.bookmarks && src.has_bookmarks {
        match read_json(&src.path.join("Bookmarks"), "zakładki").and_then(|v| bookmarks(&v)) {
            Ok(b) => {
                data.bookmarks = b;
                ok = true;
            }
            Err(e) => {
                data.warnings.push(format!("Zakładki: {}", crate::describe(&e, src)));
                first_error.get_or_insert(e);
            }
        }
    }
    if what.history && src.has_history {
        match TempCopy::of(&src.path.join("History"), &src.browser_name).and_then(|c| history(&c.open()?)) {
            Ok(h) => {
                data.history = h;
                ok = true;
            }
            Err(e) => {
                data.warnings.push(format!("Historia: {}", crate::describe(&e, src)));
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) if !ok => Err(e),
        _ => Ok(data),
    }
}

/// Bookmark roots in the order Chromium shows them, with Polish names.
const ROOTS: [(&str, &str); 3] =
    [("bookmark_bar", "Pasek zakładek"), ("other", "Inne zakładki"), ("synced", "Zakładki na telefonie")];

/// Parses a `Bookmarks` file. Each root becomes a folder; empty roots are left out.
pub(crate) fn bookmarks(v: &Value) -> Result<Vec<ImportNode>> {
    let roots = v.get("roots").and_then(Value::as_object).ok_or_else(|| ImportError::format("zakładki", "no roots"))?;
    let mut budget = MAX_BOOKMARK_NODES;
    let mut out = vec![];
    let known: Vec<&str> = ROOTS.iter().map(|(k, _)| *k).collect();
    let extra = roots.iter().filter(|(k, v)| !known.contains(&k.as_str()) && v.get("children").is_some());
    let ordered = ROOTS
        .iter()
        .filter_map(|(k, name)| roots.get(*k).map(|v| (name.to_string(), v)))
        .chain(extra.map(|(k, v)| (v.get("name").and_then(Value::as_str).unwrap_or(k).to_string(), v)));
    for (name, root) in ordered {
        let children = nodes(root, &mut budget, 0);
        if !children.is_empty() {
            out.push(ImportNode::Folder { title: name, children });
        }
    }
    Ok(out)
}

fn nodes(folder: &Value, budget: &mut usize, depth: usize) -> Vec<ImportNode> {
    let Some(children) = folder.get("children").and_then(Value::as_array) else { return vec![] };
    let mut out = vec![];
    for c in children {
        if *budget == 0 || depth > 64 {
            break;
        }
        *budget -= 1;
        let title = c.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
        match c.get("type").and_then(Value::as_str) {
            Some("url") => {
                let Some(url) = c.get("url").and_then(Value::as_str) else { continue };
                let added = c
                    .get("date_added")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<i64>().ok())
                    .and_then(to_unix_ms)
                    .map(|ms| ms / 1000);
                out.push(ImportNode::Bookmark { url: url.to_string(), title, added });
            }
            Some("folder") => out.push(ImportNode::Folder { title, children: nodes(c, budget, depth + 1) }),
            _ => {}
        }
    }
    out
}

/// Reads visible pages and their visits from a `History` copy. Frame navigations are not visits the user
/// made, so they are left out (like Chromium's own history page does).
pub(crate) fn history(conn: &nova_storage::rusqlite::Connection) -> Result<Vec<ImportedPage>> {
    let mut pages: Vec<ImportedPage> = vec![];
    let mut index: HashMap<i64, usize> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT id, url, title, last_visit_time FROM urls WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT ?1",
    )?;
    let mut rows = stmt.query([MAX_PAGES as i64])?;
    let mut last: HashMap<i64, i64> = HashMap::new();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        index.insert(id, pages.len());
        last.insert(id, r.get::<_, Option<i64>>(3)?.unwrap_or(0));
        pages.push(ImportedPage {
            url: r.get(1)?,
            title: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            visits: vec![],
        });
    }
    // Core transition type in the low byte: 3 = auto subframe, 4 = manual subframe.
    let mut stmt = conn.prepare(
        "SELECT url, visit_time FROM visits WHERE (transition & 255) NOT IN (3, 4) ORDER BY visit_time DESC LIMIT ?1",
    )?;
    let mut rows = stmt.query([MAX_VISITS as i64])?;
    while let Some(r) = rows.next()? {
        let (url, t): (i64, i64) = (r.get(0)?, r.get(1)?);
        if let (Some(&i), Some(ms)) = (index.get(&url), to_unix_ms(t)) {
            pages[i].visits.push(ms);
        }
    }
    // Pages whose visits Chromium already expired still have their last visit time.
    for (id, &i) in &index {
        if pages[i].visits.is_empty() {
            if let Some(ms) = last.get(id).copied().and_then(to_unix_ms) {
                pages[i].visits.push(ms);
            }
        }
    }
    Ok(pages)
}
