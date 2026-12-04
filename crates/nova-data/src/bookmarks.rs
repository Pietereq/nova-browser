//! Bookmarks of one profile (`nova.db`): a tree of folders (D-019) holding bookmarks, one bookmark per URL.
//! Top-level items have no folder. Inside a parent, folders are listed before bookmarks, each in position order.

use nova_storage::{
    rusqlite::{params, Connection, OptionalExtension},
    Database,
};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

use crate::{is_web_url, now_unix, DataError, Result};

pub const MAX_TITLE_CHARS: usize = 300;
/// Folders nest at most this deep (top-level folders are depth 1). Deeper imported folders are flattened.
pub const MAX_FOLDER_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Bookmark {
    pub id: Uuid,
    pub url: String,
    pub title: String,
    /// `None` for a top-level bookmark.
    pub folder_id: Option<Uuid>,
    #[ts(type = "number")]
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BookmarkFolder {
    pub id: Uuid,
    /// `None` for a top-level folder.
    pub parent_id: Option<Uuid>,
    pub title: String,
    #[ts(type = "number")]
    pub created_at: i64,
}

/// Every folder and bookmark of a profile, each list in display order within its parent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BookmarkTree {
    pub folders: Vec<BookmarkFolder>,
    pub bookmarks: Vec<Bookmark>,
}

const BOOKMARK_COLS: &str = "id, url, title, folder_id, created_at";
const FOLDER_COLS: &str = "id, parent_id, title, created_at";

fn uuid(s: String) -> Uuid {
    Uuid::parse_str(&s).unwrap_or_default()
}

fn row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: uuid(r.get(0)?),
        url: r.get(1)?,
        title: r.get(2)?,
        folder_id: r.get::<_, Option<String>>(3)?.map(uuid),
        created_at: r.get(4)?,
    })
}

fn folder_row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<BookmarkFolder> {
    Ok(BookmarkFolder {
        id: uuid(r.get(0)?),
        parent_id: r.get::<_, Option<String>>(1)?.map(uuid),
        title: r.get(2)?,
        created_at: r.get(3)?,
    })
}

fn clip(title: &str) -> String {
    title.chars().filter(|c| !c.is_control()).take(MAX_TITLE_CHARS).collect::<String>().trim().to_string()
}

fn clean_title(title: &str, url: &str) -> String {
    let t = clip(title);
    if t.is_empty() {
        url.to_string()
    } else {
        t
    }
}

fn folder_title(title: &str) -> Result<String> {
    let t = clip(title);
    if t.is_empty() {
        return Err(DataError::invalid("title", "a folder needs a name"));
    }
    Ok(t)
}

fn id_str(id: Option<&Uuid>) -> Option<String> {
    id.map(Uuid::to_string)
}

pub fn tree(db: &Database) -> Result<BookmarkTree> {
    let conn = db.conn();
    let folders = conn
        .prepare(&format!("SELECT {FOLDER_COLS} FROM bookmark_folders ORDER BY position, created_at"))?
        .query_map([], folder_row)?
        .collect::<std::result::Result<_, _>>()?;
    drop(conn);
    Ok(BookmarkTree { folders, bookmarks: list(db)? })
}

/// All bookmarks, in position order within each folder.
pub fn list(db: &Database) -> Result<Vec<Bookmark>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(&format!("SELECT {BOOKMARK_COLS} FROM bookmarks ORDER BY position, created_at"))?;
    let out = stmt.query_map([], row)?.collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

pub fn find(db: &Database, url: &str) -> Result<Option<Bookmark>> {
    Ok(db.conn().query_row(&format!("SELECT {BOOKMARK_COLS} FROM bookmarks WHERE url = ?1"), [url], row).optional()?)
}

fn get(conn: &Connection, id: &Uuid) -> Result<Bookmark> {
    conn.query_row(&format!("SELECT {BOOKMARK_COLS} FROM bookmarks WHERE id = ?1"), [id.to_string()], row)
        .optional()?
        .ok_or_else(|| DataError::NotFound("bookmark".into()))
}

fn get_folder(conn: &Connection, id: &Uuid) -> Result<BookmarkFolder> {
    conn.query_row(&format!("SELECT {FOLDER_COLS} FROM bookmark_folders WHERE id = ?1"), [id.to_string()], folder_row)
        .optional()?
        .ok_or_else(|| DataError::NotFound("folder".into()))
}

fn next_bookmark_position(conn: &Connection, folder: Option<&Uuid>) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT coalesce(max(position), -1) + 1 FROM bookmarks WHERE folder_id IS ?1",
        [id_str(folder)],
        |r| r.get(0),
    )?)
}

fn next_folder_position(conn: &Connection, parent: Option<&Uuid>) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT coalesce(max(position), -1) + 1 FROM bookmark_folders WHERE parent_id IS ?1",
        [id_str(parent)],
        |r| r.get(0),
    )?)
}

/// Depth of a folder: 1 for a top-level folder.
fn depth(conn: &Connection, folder: Option<&Uuid>) -> Result<usize> {
    let Some(id) = folder else { return Ok(0) };
    let n: i64 = conn.query_row(
        "WITH RECURSIVE up(id, parent_id) AS (
             SELECT id, parent_id FROM bookmark_folders WHERE id = ?1
             UNION ALL SELECT f.id, f.parent_id FROM bookmark_folders f JOIN up ON f.id = up.parent_id)
         SELECT count(*) FROM up",
        [id.to_string()],
        |r| r.get(0),
    )?;
    if n == 0 {
        return Err(DataError::NotFound("folder".into()));
    }
    Ok(n as usize)
}

/// Ids of a folder and every folder inside it.
fn subtree(conn: &Connection, id: &Uuid) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE down(id) AS (
             SELECT ?1 UNION ALL SELECT f.id FROM bookmark_folders f JOIN down ON f.parent_id = down.id)
         SELECT id FROM down",
    )?;
    let out = stmt.query_map([id.to_string()], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
    Ok(out)
}

/// Height of a folder's subtree: 1 for a folder without subfolders.
fn height(conn: &Connection, id: &Uuid) -> Result<usize> {
    let n: i64 = conn.query_row(
        "WITH RECURSIVE down(id, lvl) AS (
             SELECT ?1, 1 UNION ALL SELECT f.id, lvl + 1 FROM bookmark_folders f JOIN down ON f.parent_id = down.id)
         SELECT max(lvl) FROM down",
        [id.to_string()],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}

fn insert_bookmark(
    conn: &Connection,
    url: &str,
    title: &str,
    folder: Option<&Uuid>,
    created_at: i64,
) -> Result<Bookmark> {
    let b = Bookmark {
        id: Uuid::new_v4(),
        url: url.to_string(),
        title: clean_title(title, url),
        folder_id: folder.copied(),
        created_at,
    };
    conn.execute(
        "INSERT INTO bookmarks (id, url, title, folder_id, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![b.id.to_string(), b.url, b.title, id_str(folder), next_bookmark_position(conn, folder)?, b.created_at],
    )?;
    Ok(b)
}

fn insert_folder(conn: &Connection, parent: Option<&Uuid>, title: String) -> Result<BookmarkFolder> {
    let f = BookmarkFolder { id: Uuid::new_v4(), parent_id: parent.copied(), title, created_at: now_unix() };
    conn.execute(
        "INSERT INTO bookmark_folders (id, parent_id, title, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![f.id.to_string(), id_str(parent), f.title, next_folder_position(conn, parent)?, f.created_at],
    )?;
    Ok(f)
}

/// Adds a top-level bookmark at the end (or returns the existing one for this URL, wherever it is).
pub fn add(db: &Database, url: &str, title: &str) -> Result<Bookmark> {
    if !is_web_url(url) {
        return Err(DataError::invalid("url", "only web pages can be bookmarked"));
    }
    if let Some(b) = find(db, url)? {
        return Ok(b);
    }
    insert_bookmark(&db.conn(), url, title, None, now_unix())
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
    let b = get(&conn, id)?;
    let t = clean_title(title, &b.url);
    conn.execute("UPDATE bookmarks SET title = ?2 WHERE id = ?1", params![id.to_string(), t])?;
    get(&conn, id)
}

/// Moves a bookmark to the end of `folder` (`None`: top level).
pub fn move_bookmark(db: &Database, id: &Uuid, folder: Option<&Uuid>) -> Result<Bookmark> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    let b = get(&tx, id)?;
    if let Some(f) = folder {
        get_folder(&tx, f)?;
    }
    if b.folder_id.as_ref() != folder {
        let pos = next_bookmark_position(&tx, folder)?;
        tx.execute(
            "UPDATE bookmarks SET folder_id = ?2, position = ?3 WHERE id = ?1",
            params![id.to_string(), id_str(folder), pos],
        )?;
    }
    let b = get(&tx, id)?;
    tx.commit()?;
    Ok(b)
}

pub fn create_folder(db: &Database, parent: Option<&Uuid>, title: &str) -> Result<BookmarkFolder> {
    let title = folder_title(title)?;
    let conn = db.conn();
    if depth(&conn, parent)? >= MAX_FOLDER_DEPTH {
        return Err(DataError::invalid("parent", "folders are nested too deep"));
    }
    insert_folder(&conn, parent, title)
}

pub fn rename_folder(db: &Database, id: &Uuid, title: &str) -> Result<BookmarkFolder> {
    let title = folder_title(title)?;
    let conn = db.conn();
    get_folder(&conn, id)?;
    conn.execute("UPDATE bookmark_folders SET title = ?2 WHERE id = ?1", params![id.to_string(), title])?;
    get_folder(&conn, id)
}

/// Moves a folder (with its contents) to the end of `parent`. A folder cannot go inside itself.
pub fn move_folder(db: &Database, id: &Uuid, parent: Option<&Uuid>) -> Result<BookmarkFolder> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    let f = get_folder(&tx, id)?;
    if f.parent_id.as_ref() != parent {
        if let Some(p) = parent {
            if subtree(&tx, id)?.contains(&p.to_string()) {
                return Err(DataError::invalid("parent", "a folder cannot be moved into itself"));
            }
        }
        if depth(&tx, parent)? + height(&tx, id)? > MAX_FOLDER_DEPTH {
            return Err(DataError::invalid("parent", "folders are nested too deep"));
        }
        let pos = next_folder_position(&tx, parent)?;
        tx.execute(
            "UPDATE bookmark_folders SET parent_id = ?2, position = ?3 WHERE id = ?1",
            params![id.to_string(), id_str(parent), pos],
        )?;
    }
    let f = get_folder(&tx, id)?;
    tx.commit()?;
    Ok(f)
}

/// Deletes a folder with everything inside it. Returns how many bookmarks were deleted.
pub fn delete_folder(db: &Database, id: &Uuid) -> Result<usize> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    get_folder(&tx, id)?;
    let mut removed = 0;
    for f in subtree(&tx, id)? {
        removed += tx.execute("DELETE FROM bookmarks WHERE folder_id = ?1", [&f])?;
    }
    tx.execute("DELETE FROM bookmark_folders WHERE id = ?1", [id.to_string()])?;
    tx.commit()?;
    Ok(removed)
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

// ---- import (Stage 6) ----

/// A bookmark or folder read from another browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportNode {
    Folder {
        title: String,
        children: Vec<ImportNode>,
    },
    /// `added`: unix seconds, when the source knows it.
    Bookmark {
        url: String,
        title: String,
        added: Option<i64>,
    },
}

/// What a bookmark import did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BookmarkImportStats {
    pub added: u32,
    /// Already bookmarked (anywhere) in this profile: left where it is.
    pub duplicates: u32,
    /// Not a web page (`javascript:`, `chrome://`, ...): not imported.
    pub skipped: u32,
    pub folders_created: u32,
}

fn has_web_bookmark(n: &ImportNode) -> bool {
    match n {
        ImportNode::Folder { children, .. } => children.iter().any(has_web_bookmark),
        ImportNode::Bookmark { url, .. } => is_web_url(url),
    }
}

/// Finds the folder named `title` directly under `parent`, or creates it.
fn folder_in(conn: &Connection, parent: Option<&Uuid>, title: &str, stats: &mut BookmarkImportStats) -> Result<Uuid> {
    let title = clip(title);
    let title = if title.is_empty() { "(bez nazwy)".to_string() } else { title };
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM bookmark_folders WHERE parent_id IS ?1 AND title = ?2 ORDER BY position LIMIT 1",
            params![id_str(parent), title],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(uuid(id));
    }
    stats.folders_created += 1;
    Ok(insert_folder(conn, parent, title)?.id)
}

fn import_nodes(
    conn: &Connection,
    folder: &Uuid,
    level: usize,
    nodes: &[ImportNode],
    stats: &mut BookmarkImportStats,
) -> Result<()> {
    for n in nodes {
        match n {
            ImportNode::Folder { title, children } => {
                if !has_web_bookmark(n) {
                    stats.skipped += count_bookmarks(children);
                    continue;
                }
                if level >= MAX_FOLDER_DEPTH {
                    import_nodes(conn, folder, level, children, stats)?; // flatten what is too deep
                } else {
                    let sub = folder_in(conn, Some(folder), title, stats)?;
                    import_nodes(conn, &sub, level + 1, children, stats)?;
                }
            }
            ImportNode::Bookmark { url, title, added } => {
                if !is_web_url(url) {
                    stats.skipped += 1;
                } else if conn
                    .query_row("SELECT 1 FROM bookmarks WHERE url = ?1", [url], |_| Ok(()))
                    .optional()?
                    .is_some()
                {
                    stats.duplicates += 1;
                } else {
                    insert_bookmark(conn, url, title, Some(folder), added.unwrap_or_else(now_unix))?;
                    stats.added += 1;
                }
            }
        }
    }
    Ok(())
}

fn count_bookmarks(nodes: &[ImportNode]) -> u32 {
    nodes
        .iter()
        .map(|n| match n {
            ImportNode::Folder { children, .. } => count_bookmarks(children),
            ImportNode::Bookmark { .. } => 1,
        })
        .sum()
}

/// Imports a tree of bookmarks into the top-level folder `into` (created if missing), in one transaction.
/// Folders are merged by name and URLs already bookmarked are skipped, so importing again adds nothing.
pub fn import(db: &Database, into: &str, nodes: &[ImportNode]) -> Result<BookmarkImportStats> {
    let mut stats = BookmarkImportStats::default();
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    if nodes.iter().any(has_web_bookmark) {
        let root = folder_in(&tx, None, into, &mut stats)?;
        import_nodes(&tx, &root, 1, nodes, &mut stats)?;
    } else {
        stats.skipped = count_bookmarks(nodes);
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

    fn bm(url: &str, title: &str) -> ImportNode {
        ImportNode::Bookmark { url: url.into(), title: title.into(), added: Some(1_600_000_000) }
    }

    fn dir(title: &str, children: Vec<ImportNode>) -> ImportNode {
        ImportNode::Folder { title: title.into(), children }
    }

    #[test]
    fn folders_create_rename_move_delete() {
        let db = db();
        let work = create_folder(&db, None, " Praca ").unwrap();
        assert_eq!(work.title, "Praca");
        assert!(matches!(create_folder(&db, None, "  "), Err(DataError::Validation { .. })));
        let jira = create_folder(&db, Some(&work.id), "Jira").unwrap();
        let a = add(&db, "https://a.example/", "A").unwrap();
        assert_eq!(a.folder_id, None, "new bookmarks start at the top level");
        let a = move_bookmark(&db, &a.id, Some(&jira.id)).unwrap();
        assert_eq!(a.folder_id, Some(jira.id));
        assert_eq!(add(&db, "https://a.example/", "again").unwrap().folder_id, Some(jira.id), "one per URL");

        assert!(matches!(move_folder(&db, &work.id, Some(&jira.id)), Err(DataError::Validation { .. })), "cycle");
        assert!(matches!(move_folder(&db, &work.id, Some(&work.id)), Err(DataError::Validation { .. })), "self");
        let jira = move_folder(&db, &jira.id, None).unwrap();
        assert_eq!(jira.parent_id, None);
        assert_eq!(rename_folder(&db, &jira.id, "Zgłoszenia").unwrap().title, "Zgłoszenia");

        let t = tree(&db).unwrap();
        assert_eq!(t.folders.len(), 2);
        assert_eq!(t.bookmarks.len(), 1);

        move_folder(&db, &jira.id, Some(&work.id)).unwrap();
        assert_eq!(delete_folder(&db, &work.id).unwrap(), 1, "deleting a folder deletes what is inside");
        assert_eq!(tree(&db).unwrap(), BookmarkTree::default());
        assert!(matches!(delete_folder(&db, &work.id), Err(DataError::NotFound(_))));
        assert!(matches!(move_bookmark(&db, &Uuid::new_v4(), None), Err(DataError::NotFound(_))));
    }

    #[test]
    fn folder_depth_is_limited() {
        let db = db();
        let mut parent: Option<Uuid> = None;
        for i in 0..MAX_FOLDER_DEPTH {
            parent = Some(create_folder(&db, parent.as_ref(), &format!("L{i}")).unwrap().id);
        }
        assert!(matches!(create_folder(&db, parent.as_ref(), "too deep"), Err(DataError::Validation { .. })));
        let other = create_folder(&db, None, "other").unwrap();
        let top = tree(&db).unwrap().folders.into_iter().find(|f| f.title == "L0").unwrap();
        assert!(matches!(move_folder(&db, &top.id, Some(&other.id)), Err(DataError::Validation { .. })));
    }

    #[test]
    fn import_builds_tree_merges_and_is_idempotent() {
        let db = db();
        add(&db, "https://already.example/", "Mine").unwrap();
        let nodes = vec![
            dir(
                "Pasek zakładek",
                vec![
                    bm("https://a.example/", "A"),
                    dir("Praca", vec![bm("https://b.example/", "B"), bm("https://already.example/", "Dup")]),
                    bm("javascript:alert(1)", "bookmarklet"),
                ],
            ),
            dir("Puste", vec![bm("chrome://settings", "x")]),
            bm("https://c.example/", ""),
        ];
        let s = import(&db, "Z Chrome", &nodes).unwrap();
        assert_eq!(s, BookmarkImportStats { added: 3, duplicates: 1, skipped: 2, folders_created: 3 });

        let t = tree(&db).unwrap();
        let names: Vec<_> = t.folders.iter().map(|f| f.title.as_str()).collect();
        assert_eq!(names.len(), 3, "folders without web pages are not created: {names:?}");
        let root = t.folders.iter().find(|f| f.title == "Z Chrome").unwrap();
        assert_eq!(root.parent_id, None);
        let bar = t.folders.iter().find(|f| f.title == "Pasek zakładek").unwrap();
        assert_eq!(bar.parent_id, Some(root.id));
        let c = find(&db, "https://c.example/").unwrap().unwrap();
        assert_eq!((c.folder_id, c.title.as_str()), (Some(root.id), "https://c.example/"));
        assert_eq!(find(&db, "https://a.example/").unwrap().unwrap().created_at, 1_600_000_000);
        assert_eq!(find(&db, "https://already.example/").unwrap().unwrap().folder_id, None, "existing stays");

        let again = import(&db, "Z Chrome", &nodes).unwrap();
        assert_eq!(again, BookmarkImportStats { added: 0, duplicates: 4, skipped: 2, folders_created: 0 });
        assert_eq!(tree(&db).unwrap(), t);
    }

    #[test]
    fn import_flattens_too_deep_folders() {
        let db = db();
        let mut node = bm("https://deep.example/", "deep");
        for i in (0..MAX_FOLDER_DEPTH + 5).rev() {
            node = dir(&format!("D{i}"), vec![node]);
        }
        let s = import(&db, "Z Firefoksa", &[node]).unwrap();
        assert_eq!(s.added, 1);
        assert_eq!(tree(&db).unwrap().folders.len(), MAX_FOLDER_DEPTH);
        assert_eq!(import(&db, "Nic", &[bm("about:blank", "x")]).unwrap().skipped, 1);
        assert!(!tree(&db).unwrap().folders.iter().any(|f| f.title == "Nic"));
    }
}
