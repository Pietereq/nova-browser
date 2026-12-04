//! Firefox: `profiles.ini` lists profiles; `places.sqlite` holds bookmarks and history. Times are
//! microseconds since 1970.

use std::collections::HashMap;
use std::path::Path;

use nova_data::{bookmarks::ImportNode, history::ImportedPage};
use nova_storage::rusqlite::Connection;

use crate::{source, BrowserKind, ImportData, Result, Selection, SourceProfile, TempCopy};
use crate::{MAX_BOOKMARK_NODES, MAX_PAGES, MAX_VISITS};

/// `[ProfileN]` sections of `profiles.ini` as (name, path, is_relative).
pub(crate) fn parse_ini(text: &str) -> Vec<(String, String, bool)> {
    let mut out = vec![];
    let mut cur: Option<(Option<String>, Option<String>, bool)> = None;
    let flush = |cur: &mut Option<(Option<String>, Option<String>, bool)>, out: &mut Vec<_>| {
        if let Some((name, Some(path), rel)) = cur.take() {
            out.push((name.unwrap_or_else(|| path.clone()), path, rel));
        }
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            flush(&mut cur, &mut out);
            cur = line.to_ascii_lowercase().starts_with("[profile").then_some((None, None, true));
        } else if let (Some(c), Some((k, v))) = (cur.as_mut(), line.split_once('=')) {
            match k.trim() {
                "Name" => c.0 = Some(v.trim().to_string()),
                "Path" => c.1 = Some(v.trim().to_string()),
                "IsRelative" => c.2 = v.trim() != "0",
                _ => {}
            }
        }
    }
    flush(&mut cur, &mut out);
    out
}

pub(crate) fn profiles(firefox_dir: &Path) -> Vec<SourceProfile> {
    let Ok(text) = std::fs::read_to_string(firefox_dir.join("profiles.ini")) else { return vec![] };
    parse_ini(&text)
        .into_iter()
        .filter(|(_, path, rel)| *rel && !path.split(['/', '\\']).any(|p| p == ".."))
        .map(|(name, path, _)| {
            let full = firefox_dir.join(path.replace('/', "\\"));
            source(BrowserKind::Firefox, &path, name, full)
        })
        .filter(|s| s.has_bookmarks)
        .collect()
}

pub(crate) fn read(src: &SourceProfile, what: Selection) -> Result<ImportData> {
    let copy = TempCopy::of(&src.path.join("places.sqlite"), &src.browser_name)?;
    let conn = copy.open()?;
    let mut data = ImportData::default();
    if what.bookmarks {
        match bookmarks(&conn) {
            Ok(b) => data.bookmarks = b,
            Err(e) if what.history => data.warnings.push(format!("Zakładki: {}", crate::describe(&e, src))),
            Err(e) => return Err(e),
        }
    }
    if what.history {
        match history(&conn) {
            Ok(h) => data.history = h,
            Err(e) if what.bookmarks && data.warnings.is_empty() => {
                data.warnings.push(format!("Historia: {}", crate::describe(&e, src)))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(data)
}

/// Bookmark roots by guid, in the order Firefox shows them; tags are not bookmarks and are left out.
const ROOTS: [(&str, &str); 4] = [
    ("toolbar_____", "Pasek zakładek"),
    ("menu________", "Menu zakładek"),
    ("unfiled_____", "Inne zakładki"),
    ("mobile______", "Zakładki na telefonie"),
];

struct Row {
    id: i64,
    kind: i64,
    title: String,
    url: Option<String>,
    added: Option<i64>,
}

pub(crate) fn bookmarks(conn: &Connection) -> Result<Vec<ImportNode>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.type, b.parent, coalesce(b.title, ''), p.url, b.dateAdded
         FROM moz_bookmarks b LEFT JOIN moz_places p ON p.id = b.fk
         ORDER BY b.parent, b.position LIMIT ?1",
    )?;
    let mut children: HashMap<i64, Vec<Row>> = HashMap::new();
    let mut rows = stmt.query([MAX_BOOKMARK_NODES as i64])?;
    while let Some(r) = rows.next()? {
        let parent: i64 = r.get(2)?;
        children.entry(parent).or_default().push(Row {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(3)?,
            url: r.get(4)?,
            added: r.get::<_, Option<i64>>(5)?.map(|us| us / 1_000_000),
        });
    }
    let mut out = vec![];
    for (guid, name) in ROOTS {
        let id: Option<i64> = conn.query_row("SELECT id FROM moz_bookmarks WHERE guid = ?1", [guid], |r| r.get(0)).ok();
        if let Some(id) = id {
            let c = tree(&children, id, 0);
            if !c.is_empty() {
                out.push(ImportNode::Folder { title: name.into(), children: c });
            }
        }
    }
    Ok(out)
}

fn tree(children: &HashMap<i64, Vec<Row>>, parent: i64, depth: usize) -> Vec<ImportNode> {
    if depth > 64 {
        return vec![];
    }
    let Some(rows) = children.get(&parent) else { return vec![] };
    rows.iter()
        .filter_map(|r| match r.kind {
            1 => {
                r.url.as_ref().map(|u| ImportNode::Bookmark { url: u.clone(), title: r.title.clone(), added: r.added })
            }
            2 => Some(ImportNode::Folder { title: r.title.clone(), children: tree(children, r.id, depth + 1) }),
            _ => None, // separators
        })
        .collect()
}

/// Pages and visits. Embedded loads (type 4) and framed links (type 8) are not pages the user opened.
pub(crate) fn history(conn: &Connection) -> Result<Vec<ImportedPage>> {
    let mut pages = vec![];
    let mut index: HashMap<i64, usize> = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT id, url, coalesce(title, '') FROM moz_places
         WHERE hidden = 0 AND last_visit_date IS NOT NULL ORDER BY last_visit_date DESC LIMIT ?1",
    )?;
    let mut rows = stmt.query([MAX_PAGES as i64])?;
    while let Some(r) = rows.next()? {
        index.insert(r.get(0)?, pages.len());
        pages.push(ImportedPage { url: r.get(1)?, title: r.get(2)?, visits: vec![] });
    }
    let mut stmt = conn.prepare(
        "SELECT place_id, visit_date FROM moz_historyvisits WHERE visit_type NOT IN (4, 8)
         ORDER BY visit_date DESC LIMIT ?1",
    )?;
    let mut rows = stmt.query([MAX_VISITS as i64])?;
    while let Some(r) = rows.next()? {
        let (place, us): (i64, i64) = (r.get(0)?, r.get(1)?);
        if let Some(&i) = index.get(&place) {
            if us > 0 {
                pages[i].visits.push(us / 1000);
            }
        }
    }
    pages.retain(|p| !p.visits.is_empty());
    Ok(pages)
}
