//! Download list of one profile (`nova.db`), Stage 11 (D-024).

use nova_storage::{rusqlite::params, rusqlite::OptionalExtension, Database};
use serde::Serialize;
use ts_rs::TS;

use crate::{now_millis, Result};

pub const MAX_LIST: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DownloadStatus {
    InProgress,
    Paused,
    Completed,
    Failed,
    Canceled,
}

impl DownloadStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "in_progress" => Self::InProgress,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "canceled" => Self::Canceled,
            _ => Self::Failed,
        }
    }
    pub fn is_active(self) -> bool {
        matches!(self, Self::InProgress | Self::Paused)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Download {
    #[ts(type = "number")]
    pub id: i64,
    pub url: String,
    pub path: String,
    pub mime: String,
    #[ts(type = "number | null")]
    pub total: Option<u64>,
    #[ts(type = "number")]
    pub received: u64,
    pub status: DownloadStatus,
    /// Why it stopped: "none", "network", "server", "file", "blocked", "shutdown", "crashed", "other".
    pub reason: String,
    #[ts(type = "number")]
    pub started_at: i64,
    #[ts(type = "number | null")]
    pub finished_at: Option<i64>,
}

const COLS: &str = "id, url, path, mime, total, received, state, reason, started_at, finished_at";

fn row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<Download> {
    let total: Option<i64> = r.get(4)?;
    let received: i64 = r.get(5)?;
    let state: String = r.get(6)?;
    Ok(Download {
        id: r.get(0)?,
        url: r.get(1)?,
        path: r.get(2)?,
        mime: r.get(3)?,
        total: total.map(|t| t.max(0) as u64),
        received: received.max(0) as u64,
        status: DownloadStatus::parse(&state),
        reason: r.get(7)?,
        started_at: r.get(8)?,
        finished_at: r.get(9)?,
    })
}

pub fn start(db: &Database, url: &str, path: &str, mime: &str, total: Option<u64>) -> Result<Download> {
    let conn = db.conn();
    conn.execute(
        "INSERT INTO downloads (url, path, mime, total, state, started_at) VALUES (?1, ?2, ?3, ?4, 'in_progress', ?5)",
        params![url, path, mime, total.map(|t| t as i64), now_millis()],
    )?;
    let id = conn.last_insert_rowid();
    Ok(conn.query_row(&format!("SELECT {COLS} FROM downloads WHERE id = ?1"), [id], row)?)
}

pub fn progress(db: &Database, id: i64, received: u64, total: Option<u64>) -> Result<()> {
    db.conn().execute(
        "UPDATE downloads SET received = ?2, total = COALESCE(?3, total) WHERE id = ?1",
        params![id, received as i64, total.map(|t| t as i64)],
    )?;
    Ok(())
}

/// A state change. `path` may change (WebView2 picks a unique name when the download starts).
pub fn set_state(
    db: &Database,
    id: i64,
    status: DownloadStatus,
    reason: &str,
    received: u64,
    path: &str,
) -> Result<Option<Download>> {
    let conn = db.conn();
    let finished = (!status.is_active()).then(now_millis);
    conn.execute(
        "UPDATE downloads SET state = ?2, reason = ?3, received = ?4, finished_at = ?5,
             path = CASE WHEN ?6 <> '' THEN ?6 ELSE path END WHERE id = ?1",
        params![id, status.as_str(), reason, received as i64, finished, path],
    )?;
    Ok(conn.query_row(&format!("SELECT {COLS} FROM downloads WHERE id = ?1"), [id], row).optional()?)
}

pub fn get(db: &Database, id: i64) -> Result<Option<Download>> {
    Ok(db.conn().query_row(&format!("SELECT {COLS} FROM downloads WHERE id = ?1"), [id], row).optional()?)
}

pub fn list(db: &Database) -> Result<Vec<Download>> {
    let conn = db.conn();
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM downloads ORDER BY started_at DESC, id DESC LIMIT ?1"))?;
    let rows = st.query_map([MAX_LIST], row)?.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Removes one entry from the list (not the file).
pub fn remove(db: &Database, id: i64) -> Result<()> {
    db.conn().execute("DELETE FROM downloads WHERE id = ?1", [id])?;
    Ok(())
}

/// Removes finished entries (running and paused downloads stay).
pub fn clear_finished(db: &Database) -> Result<usize> {
    Ok(db.conn().execute("DELETE FROM downloads WHERE state NOT IN ('in_progress', 'paused')", [])?)
}

/// After a restart nothing is running any more: leftovers become failed ("shutdown").
pub fn mark_interrupted(db: &Database) -> Result<usize> {
    Ok(db.conn().execute(
        "UPDATE downloads SET state = 'failed', reason = 'shutdown', finished_at = ?1 WHERE state IN ('in_progress', 'paused')",
        [now_millis()],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::PROFILE_MIGRATIONS;

    fn db() -> Database {
        Database::open_in_memory(PROFILE_MIGRATIONS).unwrap()
    }

    #[test]
    fn lifecycle_and_clear() {
        let db = db();
        let d = start(&db, "https://example.com/a.zip", "C:\\D\\a.zip", "application/zip", Some(100)).unwrap();
        assert_eq!(d.status, DownloadStatus::InProgress);
        progress(&db, d.id, 40, None).unwrap();
        assert_eq!(get(&db, d.id).unwrap().unwrap().total, Some(100), "unknown total keeps the old one");
        let p = set_state(&db, d.id, DownloadStatus::Paused, "none", 40, "").unwrap().unwrap();
        assert_eq!((p.status, p.received, p.finished_at), (DownloadStatus::Paused, 40, None));
        let c = set_state(&db, d.id, DownloadStatus::Completed, "none", 100, "C:\\D\\a (1).zip").unwrap().unwrap();
        assert_eq!(c.path, "C:\\D\\a (1).zip");
        assert!(c.finished_at.is_some());

        let r = start(&db, "https://example.com/b", "C:\\D\\b", "", None).unwrap();
        assert_eq!(list(&db).unwrap().len(), 2);
        assert_eq!(clear_finished(&db).unwrap(), 1);
        assert_eq!(list(&db).unwrap()[0].id, r.id, "running download stays");
        assert_eq!(mark_interrupted(&db).unwrap(), 1);
        let f = get(&db, r.id).unwrap().unwrap();
        assert_eq!((f.status, f.reason.as_str()), (DownloadStatus::Failed, "shutdown"));
        remove(&db, r.id).unwrap();
        assert!(list(&db).unwrap().is_empty());
    }
}
