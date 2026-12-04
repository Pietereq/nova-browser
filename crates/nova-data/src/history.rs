//! Browsing history of one profile (`nova.db`), searchable with SQLite FTS5.

use nova_storage::{rusqlite::params, rusqlite::OptionalExtension, Database};
use serde::Serialize;
use ts_rs::TS;

use crate::{is_web_url, now_millis, DataError, Result};

pub const MAX_TITLE_CHARS: usize = 500;
pub const MAX_RESULTS: u32 = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistoryEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub url: String,
    pub title: String,
    pub visit_count: u32,
    /// Unix milliseconds.
    #[ts(type = "number")]
    pub last_visit: i64,
}

fn clip(title: &str) -> String {
    title.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect()
}

fn row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<HistoryEntry> {
    Ok(HistoryEntry { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, visit_count: r.get(3)?, last_visit: r.get(4)? })
}

/// Records a completed top-level navigation. Non-web URLs are ignored (returns false).
pub fn record_visit(db: &Database, url: &str, title: &str) -> Result<bool> {
    record_visit_at(db, url, title, now_millis())
}

pub fn record_visit_at(db: &Database, url: &str, title: &str, at: i64) -> Result<bool> {
    if !is_web_url(url) {
        return Ok(false);
    }
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    let title = clip(title);
    tx.execute(
        "INSERT INTO history_urls (url, title, visit_count, last_visit) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT (url) DO UPDATE SET visit_count = visit_count + 1, last_visit = excluded.last_visit,
             title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE title END",
        params![url, title, at],
    )?;
    let id: i64 = tx.query_row("SELECT id FROM history_urls WHERE url = ?1", [url], |r| r.get(0))?;
    tx.execute("INSERT INTO history_visits (url_id, visited_at) VALUES (?1, ?2)", params![id, at])?;
    tx.commit()?;
    Ok(true)
}

/// The page title arrived after the visit was recorded.
pub fn update_title(db: &Database, url: &str, title: &str) -> Result<()> {
    let title = clip(title);
    if title.is_empty() {
        return Ok(());
    }
    db.conn().execute("UPDATE history_urls SET title = ?2 WHERE url = ?1 AND title <> ?2", params![url, title])?;
    Ok(())
}

/// FTS5 query: every word must match as a prefix, in the title or the URL (ł folded like the index). User text never reaches FTS
/// syntax (each word is quoted), so operators like `OR`, `NEAR` or `*` in the input are plain text.
pub fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split_whitespace()
        .take(8)
        .map(|w| format!("\"{}\"*", w.replace(['ł', 'Ł'], "l").replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Pages matching `input`, most visited first.
pub fn search(db: &Database, input: &str, limit: u32) -> Result<Vec<HistoryEntry>> {
    let Some(q) = fts_query(input) else { return Ok(vec![]) };
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT h.id, h.url, h.title, h.visit_count, h.last_visit
         FROM history_fts f JOIN history_urls h ON h.id = f.rowid
         WHERE history_fts MATCH ?1
         ORDER BY h.visit_count DESC, h.last_visit DESC LIMIT ?2",
    )?;
    let out = stmt.query_map(params![q, limit.min(MAX_RESULTS)], row)?.collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

/// Most recent pages first; `before` (unix ms) pages through older entries.
pub fn recent(db: &Database, before: Option<i64>, limit: u32) -> Result<Vec<HistoryEntry>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, url, title, visit_count, last_visit FROM history_urls
         WHERE last_visit < ?1 ORDER BY last_visit DESC LIMIT ?2",
    )?;
    let out = stmt
        .query_map(params![before.unwrap_or(i64::MAX), limit.min(MAX_RESULTS)], row)?
        .collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

/// Pages visited most often, then most recently (the "top sites" card, D-028).
pub fn top(db: &Database, limit: u32) -> Result<Vec<HistoryEntry>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, url, title, visit_count, last_visit FROM history_urls
         ORDER BY visit_count DESC, last_visit DESC LIMIT ?1",
    )?;
    let out = stmt.query_map(params![limit.min(MAX_RESULTS)], row)?.collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

/// Removes one page and all its visits.
pub fn delete(db: &Database, id: i64) -> Result<()> {
    let n = db.conn().execute("DELETE FROM history_urls WHERE id = ?1", [id])?;
    if n == 0 {
        return Err(DataError::NotFound("history entry".into()));
    }
    Ok(())
}

/// Removes all history of the profile.
pub fn clear(db: &Database) -> Result<()> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM history_visits", [])?;
    tx.execute("DELETE FROM history_urls", [])?;
    tx.commit()?;
    Ok(())
}

pub fn get(db: &Database, url: &str) -> Result<Option<HistoryEntry>> {
    Ok(db
        .conn()
        .query_row("SELECT id, url, title, visit_count, last_visit FROM history_urls WHERE url = ?1", [url], row)
        .optional()?)
}

// ---- import (Stage 6) ----

/// A page from another browser's history with its visit times (unix ms).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedPage {
    pub url: String,
    pub title: String,
    pub visits: Vec<i64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistoryImportStats {
    /// Pages that were not in this profile's history before.
    pub pages_added: u32,
    pub visits_added: u32,
    /// Visits this profile already had (same page, same time): importing again adds nothing.
    pub visits_known: u32,
    /// Not a web page: not imported.
    pub skipped: u32,
}

/// Merges pages into the history in one transaction: new visits are added, the visit count and last visit
/// follow, and a known title is kept unless it was empty.
pub fn import(db: &Database, pages: &[ImportedPage]) -> Result<HistoryImportStats> {
    let mut stats = HistoryImportStats::default();
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    {
        let mut find = tx.prepare("SELECT id, title FROM history_urls WHERE url = ?1")?;
        let mut insert_url =
            tx.prepare("INSERT INTO history_urls (url, title, visit_count, last_visit) VALUES (?1, ?2, 0, 0)")?;
        let mut known = tx.prepare("SELECT 1 FROM history_visits WHERE url_id = ?1 AND visited_at = ?2 LIMIT 1")?;
        let mut insert_visit = tx.prepare("INSERT INTO history_visits (url_id, visited_at) VALUES (?1, ?2)")?;
        let mut update = tx.prepare(
            "UPDATE history_urls SET visit_count = visit_count + ?2, last_visit = max(last_visit, ?3),
                 title = CASE WHEN title = '' THEN ?4 ELSE title END
             WHERE id = ?1",
        )?;
        for p in pages {
            if !is_web_url(&p.url) || p.visits.is_empty() {
                stats.skipped += 1;
                continue;
            }
            let title = clip(&p.title);
            let id: i64 = match find.query_row([&p.url], |r| r.get::<_, i64>(0)).optional()? {
                Some(id) => id,
                None => {
                    insert_url.execute(params![p.url, title])?;
                    stats.pages_added += 1;
                    tx.last_insert_rowid()
                }
            };
            let mut visits = p.visits.clone();
            visits.sort_unstable();
            visits.dedup();
            let mut added = 0u32;
            for &at in &visits {
                if known.exists(params![id, at])? {
                    stats.visits_known += 1;
                } else {
                    insert_visit.execute(params![id, at])?;
                    added += 1;
                }
            }
            stats.visits_added += added;
            update.execute(params![id, added, visits.last().copied().unwrap_or(0), title])?;
        }
    }
    tx.commit()?;
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::PROFILE_MIGRATIONS;

    fn db() -> Database {
        Database::open_in_memory(PROFILE_MIGRATIONS).unwrap()
    }

    #[test]
    fn visits_accumulate_and_titles_update() {
        let db = db();
        assert!(record_visit_at(&db, "https://example.com/a", "", 1000).unwrap());
        assert!(record_visit_at(&db, "https://example.com/a", "", 2000).unwrap());
        update_title(&db, "https://example.com/a", "Example A").unwrap();
        let e = get(&db, "https://example.com/a").unwrap().unwrap();
        assert_eq!((e.visit_count, e.last_visit, e.title.as_str()), (2, 2000, "Example A"));
        // An empty title on a later visit keeps the known one.
        record_visit_at(&db, "https://example.com/a", "", 3000).unwrap();
        assert_eq!(get(&db, "https://example.com/a").unwrap().unwrap().title, "Example A");
        let visits: i64 = db.conn().query_row("SELECT count(*) FROM history_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(visits, 3);
    }

    #[test]
    fn non_web_urls_are_not_recorded() {
        let db = db();
        for u in ["about:blank", "file:///C:/x", "edge://settings", "data:text/html,hi", "not a url"] {
            assert!(!record_visit(&db, u, "x").unwrap(), "{u}");
        }
        assert!(recent(&db, None, 10).unwrap().is_empty());
    }

    #[test]
    fn full_text_search_prefix_title_url_diacritics() {
        let db = db();
        record_visit_at(&db, "https://github.com/tauri-apps/tauri", "Tauri on GitHub", 1).unwrap();
        record_visit_at(&db, "https://pl.wikipedia.org/wiki/Zażółć", "Zażółć gęślą jaźń", 2).unwrap();
        record_visit_at(&db, "https://example.com/", "Example Domain", 3).unwrap();
        record_visit_at(&db, "https://example.com/", "Example Domain", 4).unwrap();

        let urls = |q: &str| search(&db, q, 10).unwrap().into_iter().map(|e| e.url).collect::<Vec<_>>();
        assert_eq!(urls("githu"), vec!["https://github.com/tauri-apps/tauri"], "prefix match in the URL");
        assert_eq!(urls("tauri git"), vec!["https://github.com/tauri-apps/tauri"], "all words must match");
        assert_eq!(urls("zazolc"), vec!["https://pl.wikipedia.org/wiki/Zażółć"], "diacritics folded");
        assert_eq!(urls("gęślą jaźń"), vec!["https://pl.wikipedia.org/wiki/Zażółć"], "typed with diacritics");
        assert_eq!(urls("zażółć"), vec!["https://pl.wikipedia.org/wiki/Zażółć"], "typed with ł");
        assert_eq!(urls("EXAMPLE"), vec!["https://example.com/"], "case-insensitive");
        assert!(urls("nothing-here").is_empty());
        assert!(urls("   ").is_empty());
    }

    #[test]
    fn fts_syntax_in_input_is_inert() {
        let db = db();
        record_visit_at(&db, "https://example.com/", "a OR b", 1).unwrap();
        for q in ["OR", "\"", "a*", "NEAR(a b)", "title:x", "-a", "(", "\"\"\""] {
            search(&db, q, 10).unwrap_or_else(|e| panic!("{q}: {e}"));
        }
        assert_eq!(fts_query("a \"b"), Some("\"a\"* \"\"\"b\"*".into()));
    }

    #[test]
    fn search_ranks_by_visits_then_recency() {
        let db = db();
        record_visit_at(&db, "https://a.example/docs", "Docs A", 10).unwrap();
        record_visit_at(&db, "https://b.example/docs", "Docs B", 20).unwrap();
        record_visit_at(&db, "https://b.example/docs", "Docs B", 30).unwrap();
        record_visit_at(&db, "https://c.example/docs", "Docs C", 40).unwrap();
        let r: Vec<_> = search(&db, "docs", 10).unwrap().into_iter().map(|e| e.title).collect();
        assert_eq!(r, vec!["Docs B", "Docs C", "Docs A"]);
    }

    #[test]
    fn recent_pages_delete_and_clear() {
        let db = db();
        for i in 1..=5 {
            record_visit_at(&db, &format!("https://e{i}.example/"), "", i * 100).unwrap();
        }
        let page1 = recent(&db, None, 2).unwrap();
        assert_eq!(page1.iter().map(|e| e.last_visit).collect::<Vec<_>>(), vec![500, 400]);
        let page2 = recent(&db, Some(page1[1].last_visit), 2).unwrap();
        assert_eq!(page2.iter().map(|e| e.last_visit).collect::<Vec<_>>(), vec![300, 200]);

        delete(&db, page1[0].id).unwrap();
        assert!(matches!(delete(&db, page1[0].id), Err(DataError::NotFound(_))));
        assert!(search(&db, "e5", 10).unwrap().is_empty(), "deleted page leaves the full-text index");

        clear(&db).unwrap();
        assert!(recent(&db, None, 10).unwrap().is_empty());
        assert!(search(&db, "example", 10).unwrap().is_empty());
        let visits: i64 = db.conn().query_row("SELECT count(*) FROM history_visits", [], |r| r.get(0)).unwrap();
        assert_eq!(visits, 0);
    }

    #[test]
    fn titles_are_clipped_and_cleaned() {
        let db = db();
        record_visit_at(&db, "https://x.example/", &format!("a\u{0}b{}", "y".repeat(900)), 1).unwrap();
        let t = get(&db, "https://x.example/").unwrap().unwrap().title;
        assert!(t.starts_with("ab"));
        assert_eq!(t.chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn import_merges_and_is_idempotent() {
        let db = db();
        record_visit_at(&db, "https://example.com/", "", 5000).unwrap();
        let pages = vec![
            ImportedPage {
                url: "https://example.com/".into(),
                title: "Example".into(),
                visits: vec![1000, 5000, 2000, 1000],
            },
            ImportedPage { url: "https://new.example/".into(), title: "Nowa".into(), visits: vec![3000] },
            ImportedPage { url: "chrome://history".into(), title: "x".into(), visits: vec![1] },
            ImportedPage { url: "https://novisits.example/".into(), title: "x".into(), visits: vec![] },
        ];
        let s = import(&db, &pages).unwrap();
        assert_eq!(s, HistoryImportStats { pages_added: 1, visits_added: 3, visits_known: 1, skipped: 2 });
        let e = get(&db, "https://example.com/").unwrap().unwrap();
        assert_eq!((e.visit_count, e.last_visit, e.title.as_str()), (3, 5000, "Example"), "empty title filled");
        let n = get(&db, "https://new.example/").unwrap().unwrap();
        assert_eq!((n.visit_count, n.last_visit), (1, 3000));
        assert_eq!(search(&db, "nowa", 10).unwrap().len(), 1, "imported pages are searchable");

        let again = import(&db, &pages).unwrap();
        assert_eq!(again, HistoryImportStats { pages_added: 0, visits_added: 0, visits_known: 4, skipped: 2 });
        assert_eq!(get(&db, "https://example.com/").unwrap().unwrap().visit_count, 3);
    }
}
