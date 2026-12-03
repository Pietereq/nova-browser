//! Bookmarks of one profile (`nova.db`). A flat, ordered list for now; folders come with a later migration.

use nova_storage::{rusqlite::params, rusqlite::OptionalExtension, Database};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use crate::{is_web_url, now_unix, DataError, Result};

pub const MAX_TITLE_CHARS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Bookmark {
    pub id: Uuid,
    pub url: String,
    pub title: String,
    #[ts(type = "number")]
    pub created_at: i64,
}

fn row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<Bookmark> {
    let id: String = r.get(0)?;
    Ok(Bookmark {
        id: Uuid::parse_str(&id).unwrap_or_default(),
        url: r.get(1)?,
        title: r.get(2)?,
        created_at: r.get(3)?,
    })
}

fn clean_title(title: &str, url: &str) -> String {
    let t: String = title.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect();
    if t.trim().is_empty() {
        url.to_string()
    } else {
        t.trim().to_string()
    }
}

pub fn list(db: &Database) -> Result<Vec<Bookmark>> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT id, url, title, created_at FROM bookmarks ORDER BY position, created_at")?;
    let out = stmt.query_map([], row)?.collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

pub fn find(db: &Database, url: &str) -> Result<Option<Bookmark>> {
    Ok(db.conn().query_row("SELECT id, url, title, created_at FROM bookmarks WHERE url = ?1", [url], row).optional()?)
}

/// Adds a bookmark at the end (or returns the existing one for this URL).
pub fn add(db: &Database, url: &str, title: &str) -> Result<Bookmark> {
    if !is_web_url(url) {
        return Err(DataError::invalid("url", "only web pages can be bookmarked"));
    }
    if let Some(b) = find(db, url)? {
        return Ok(b);
    }
    let b =
        Bookmark { id: Uuid::new_v4(), url: url.to_string(), title: clean_title(title, url), created_at: now_unix() };
    db.conn().execute(
        "INSERT INTO bookmarks (id, url, title, position, created_at)
         VALUES (?1, ?2, ?3, (SELECT coalesce(max(position), -1) + 1 FROM bookmarks), ?4)",
        params![b.id.to_string(), b.url, b.title, b.created_at],
    )?;
    Ok(b)
}

pub fn remove(db: &Database, id: &Uuid) -> Result<()> {
    if db.conn().execute("DELETE FROM bookmarks WHERE id = ?1", [id.to_string()])? == 0 {
        return Err(DataError::NotFound("bookmark".into()));
    }
    Ok(())
}

/// Adds the page if it is not bookmarked, removes it otherwise. Returns the bookmark if one now exists.
pub fn toggle(db: &Database, url: &str, title: &str) -> Result<Option<Bookmark>> {
    match find(db, url)? {
        Some(b) => {
            remove(db, &b.id)?;
            Ok(None)
        }
        None => add(db, url, title).map(Some),
    }
}

pub fn rename(db: &Database, id: &Uuid, title: &str) -> Result<Bookmark> {
    let conn = db.conn();
    let url: String = conn
        .query_row("SELECT url FROM bookmarks WHERE id = ?1", [id.to_string()], |r| r.get(0))
        .optional()?
        .ok_or_else(|| DataError::NotFound("bookmark".into()))?;
    let t = clean_title(title, &url);
    conn.execute("UPDATE bookmarks SET title = ?2 WHERE id = ?1", params![id.to_string(), t])?;
    drop(conn);
    find(db, &url)?.ok_or_else(|| DataError::NotFound("bookmark".into()))
}

/// Bookmarks whose title or URL contains every word (case-insensitive). The list is small, so no index.
pub fn search(db: &Database, input: &str, limit: usize) -> Result<Vec<Bookmark>> {
    let words: Vec<String> = input.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Ok(vec![]);
    }
    Ok(list(db)?
        .into_iter()
        .filter(|b| {
            let hay = format!("{} {}", b.title.to_lowercase(), b.url.to_lowercase());
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .take(limit)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::PROFILE_MIGRATIONS;

    fn db() -> Database {
        Database::open_in_memory(PROFILE_MIGRATIONS).unwrap()
    }

    #[test]
    fn add_list_toggle_remove() {
        let db = db();
        let a = add(&db, "https://a.example/", "A").unwrap();
        let b = add(&db, "https://b.example/", "  ").unwrap();
        assert_eq!(b.title, "https://b.example/", "empty title falls back to the URL");
        assert_eq!(add(&db, "https://a.example/", "other").unwrap(), a, "one bookmark per URL");
        assert_eq!(
            list(&db).unwrap().iter().map(|b| b.url.as_str()).collect::<Vec<_>>(),
            ["https://a.example/", "https://b.example/"]
        );

        assert_eq!(toggle(&db, "https://a.example/", "A").unwrap(), None);
        assert!(find(&db, "https://a.example/").unwrap().is_none());
        assert!(toggle(&db, "https://a.example/", "A").unwrap().is_some());
        let last = list(&db).unwrap().pop().unwrap();
        assert_eq!(last.url, "https://a.example/", "re-added bookmark goes to the end");

        remove(&db, &b.id).unwrap();
        assert!(matches!(remove(&db, &b.id), Err(DataError::NotFound(_))));
    }

    #[test]
    fn rejects_non_web_urls() {
        let db = db();
        for u in ["javascript:alert(1)", "file:///C:/", "about:blank"] {
            assert!(matches!(add(&db, u, "x"), Err(DataError::Validation { .. })), "{u}");
        }
    }

    #[test]
    fn rename_and_search() {
        let db = db();
        let a = add(&db, "https://docs.rs/tauri", "Tauri docs").unwrap();
        add(&db, "https://example.com/", "Example").unwrap();
        assert_eq!(rename(&db, &a.id, "Tauri API").unwrap().title, "Tauri API");
        assert_eq!(search(&db, "tauri api", 10).unwrap().len(), 1);
        assert_eq!(search(&db, "DOCS.RS", 10).unwrap().len(), 1);
        assert!(search(&db, "", 10).unwrap().is_empty());
        assert!(matches!(rename(&db, &Uuid::new_v4(), "x"), Err(DataError::NotFound(_))));
    }
}
