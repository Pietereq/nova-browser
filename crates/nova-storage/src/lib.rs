//! SQLite access for NOVA: connection setup (WAL, foreign keys) and forward-only schema migrations.
//!
//! Migrations are plain SQL files embedded at compile time and tracked with `PRAGMA user_version`.
//! Each migration runs in its own transaction; a failure leaves the database at the previous version.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

pub use rusqlite;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    TooNew { found: u32, supported: u32 },
    #[error("cannot create database directory: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

/// Ordered migrations for the global `app.db`. Never edit a shipped migration; add a new one.
pub const APP_MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_session.sql"),
    include_str!("../migrations/0003_workspaces.sql"),
    include_str!("../migrations/0004_split_view.sql"),
    include_str!("../migrations/0005_adblock_daily.sql"),
];

/// Ordered migrations for each profile's `nova.db` (history, bookmarks).
pub const PROFILE_MIGRATIONS: &[&str] = &[
    include_str!("../migrations/profile_0001_initial.sql"),
    include_str!("../migrations/profile_0002_bookmark_folders.sql"),
    include_str!("../migrations/profile_0003_adblock_exceptions.sql"),
    include_str!("../migrations/profile_0004_extensions.sql"),
    include_str!("../migrations/profile_0005_downloads.sql"),
];

/// A database handle. One connection guarded by a mutex: adequate for the small, infrequent writes of
/// settings/profiles. High-volume stores (history) will get a dedicated writer thread later.
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Opens (or creates) a database file and migrates it.
    pub fn open(path: &Path, migrations: &[&str]) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn, migrations)
    }

    /// In-memory database (tests).
    pub fn open_in_memory(migrations: &[&str]) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, migrations)
    }

    fn init(mut conn: Connection, migrations: &[&str]) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn, migrations)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    /// Locks the connection. A poisoned lock is recovered: SQLite state is transactional, so a panic
    /// in another thread cannot leave a half-written row behind.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self.conn().pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
}

fn migrate(conn: &mut Connection, migrations: &[&str]) -> Result<()> {
    let current: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let supported = migrations.len() as u32;
    if current > supported {
        return Err(StorageError::TooNew { found: current, supported });
    }
    for (i, sql) in migrations.iter().enumerate().skip(current as usize) {
        let version = i as u32 + 1;
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
        tracing::info!(version, "applied database migration");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_fresh_database() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        assert_eq!(db.schema_version().unwrap(), APP_MIGRATIONS.len() as u32);
        let n: i64 = db.conn().query_row("SELECT count(*) FROM profiles", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn reopening_is_idempotent_and_persists() {
        let dir = std::env::temp_dir().join(format!("nova-storage-test-{}", std::process::id()));
        let path = dir.join("app.db");
        {
            let db = Database::open(&path, APP_MIGRATIONS).unwrap();
            db.conn().execute("INSERT INTO settings (key, value_json, updated_at) VALUES ('k', '1', 0)", []).unwrap();
        }
        let db = Database::open(&path, APP_MIGRATIONS).unwrap();
        let v: String = db.conn().query_row("SELECT value_json FROM settings WHERE key='k'", [], |r| r.get(0)).unwrap();
        assert_eq!(v, "1");
        let mode: String = db.conn().pragma_query_value(None, "journal_mode", |r| r.get(0)).unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        drop(db);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn incremental_migration_only_runs_new_steps() {
        let v1: &[&str] = &["CREATE TABLE a (x INTEGER) STRICT;"];
        let v2: &[&str] = &["CREATE TABLE a (x INTEGER) STRICT;", "CREATE TABLE b (y INTEGER) STRICT;"];
        let dir = std::env::temp_dir().join(format!("nova-storage-inc-{}", std::process::id()));
        let path = dir.join("t.db");
        Database::open(&path, v1).unwrap();
        let db = Database::open(&path, v2).unwrap(); // would fail if step 1 re-ran ("table a already exists")
        assert_eq!(db.schema_version().unwrap(), 2);
        drop(db);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn failed_migration_rolls_back() {
        let bad: &[&str] = &["CREATE TABLE ok (x INTEGER) STRICT;", "CREATE TABLE broken (;"];
        let conn = Connection::open_in_memory().unwrap();
        let err = Database::init(conn, bad);
        assert!(err.is_err());
    }

    #[test]
    fn refuses_newer_schema() {
        let dir = std::env::temp_dir().join(format!("nova-storage-new-{}", std::process::id()));
        let path = dir.join("t.db");
        Database::open(&path, &["CREATE TABLE a (x INTEGER);", "CREATE TABLE b (x INTEGER);"]).unwrap();
        let err = Database::open(&path, &["CREATE TABLE a (x INTEGER);"]).err().unwrap();
        assert!(matches!(err, StorageError::TooNew { found: 2, supported: 1 }));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rejects_non_database_file() {
        let dir = std::env::temp_dir().join(format!("nova-storage-garbage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("garbage.db");
        std::fs::write(&path, b"this is definitely not an sqlite database file, just text").unwrap();
        assert!(Database::open(&path, APP_MIGRATIONS).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
