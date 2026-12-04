//! Extensions installed in a profile (D-022), in the profile's `nova.db`. The engine keeps the enabled state;
//! this table keeps where the files are, where updates come from, pins and the accepted manifest.

use nova_storage::{rusqlite::params, rusqlite::Row, Database};

use crate::{now_unix, DataError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionRecord {
    pub id: String,
    pub dir: String,
    pub name: String,
    pub version: String,
    /// `chrome`, `edge`, `crx` or `folder`.
    pub source: String,
    pub update_url: Option<String>,
    pub pinned: bool,
    pub manifest_json: String,
    pub installed_at: i64,
    pub updated_at: i64,
    pub pending_json: Option<String>,
    pub pending_dir: Option<String>,
}

const COLS: &str =
    "id, dir, name, version, source, update_url, pinned, manifest_json, installed_at, updated_at, pending_json, pending_dir";

fn row(r: &Row) -> nova_storage::rusqlite::Result<ExtensionRecord> {
    Ok(ExtensionRecord {
        id: r.get(0)?,
        dir: r.get(1)?,
        name: r.get(2)?,
        version: r.get(3)?,
        source: r.get(4)?,
        update_url: r.get(5)?,
        pinned: r.get::<_, i64>(6)? != 0,
        manifest_json: r.get(7)?,
        installed_at: r.get(8)?,
        updated_at: r.get(9)?,
        pending_json: r.get(10)?,
        pending_dir: r.get(11)?,
    })
}

fn check_id(id: &str) -> Result<()> {
    if id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
        Ok(())
    } else {
        Err(DataError::invalid("id", "extension id"))
    }
}

pub fn list(db: &Database) -> Result<Vec<ExtensionRecord>> {
    let c = db.conn();
    let mut st = c.prepare(&format!("SELECT {COLS} FROM extensions ORDER BY name COLLATE NOCASE"))?;
    let v = st.query_map([], row)?.collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(v)
}

pub fn get(db: &Database, id: &str) -> Result<Option<ExtensionRecord>> {
    let c = db.conn();
    let mut st = c.prepare(&format!("SELECT {COLS} FROM extensions WHERE id = ?1"))?;
    let mut rows = st.query_map([id], row)?;
    Ok(rows.next().transpose()?)
}

/// Inserts or replaces the record of an installed extension (a reinstall keeps the pin).
pub fn upsert(db: &Database, r: &ExtensionRecord) -> Result<()> {
    check_id(&r.id)?;
    if r.name.trim().is_empty() || r.dir.is_empty() || r.dir.contains(['/', '\\', '.']) {
        return Err(DataError::invalid("extension", "name or folder"));
    }
    let now = now_unix();
    db.conn().execute(
        "INSERT INTO extensions (id, dir, name, version, source, update_url, pinned, manifest_json, installed_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
         ON CONFLICT (id) DO UPDATE SET dir = excluded.dir, name = excluded.name, version = excluded.version,
           source = excluded.source, update_url = excluded.update_url, manifest_json = excluded.manifest_json,
           updated_at = excluded.updated_at, pending_json = NULL, pending_dir = NULL",
        params![r.id, r.dir, r.name, r.version, r.source, r.update_url, r.pinned as i64, r.manifest_json, now],
    )?;
    Ok(())
}

pub fn remove(db: &Database, id: &str) -> Result<()> {
    db.conn().execute("DELETE FROM extensions WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_pinned(db: &Database, id: &str, pinned: bool) -> Result<()> {
    let n = db.conn().execute("UPDATE extensions SET pinned = ?2 WHERE id = ?1", params![id, pinned as i64])?;
    if n == 0 {
        return Err(DataError::NotFound("extension".into()));
    }
    Ok(())
}

/// Parks an update that needs consent (or clears it with `None`).
pub fn set_pending(db: &Database, id: &str, pending: Option<(&str, &str)>) -> Result<()> {
    let (json, dir) = pending.map_or((None, None), |(j, d)| (Some(j), Some(d)));
    db.conn()
        .execute("UPDATE extensions SET pending_json = ?2, pending_dir = ?3 WHERE id = ?1", params![id, json, dir])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str) -> ExtensionRecord {
        ExtensionRecord {
            id: id.into(),
            dir: "d1".into(),
            name: "Ext".into(),
            version: "1.0".into(),
            source: "chrome".into(),
            update_url: Some("https://clients2.google.com/service/update2/crx".into()),
            pinned: false,
            manifest_json: "{}".into(),
            installed_at: 0,
            updated_at: 0,
            pending_json: None,
            pending_dir: None,
        }
    }

    #[test]
    fn upsert_pin_pending_remove() {
        let db = nova_storage::Database::open_in_memory(nova_storage::PROFILE_MIGRATIONS).unwrap();
        let id = "abcdefghijklmnopabcdefghijklmnop";
        upsert(&db, &rec(id)).unwrap();
        set_pinned(&db, id, true).unwrap();
        set_pending(&db, id, Some(("{\"v\":2}", "d2"))).unwrap();
        assert_eq!(get(&db, id).unwrap().unwrap().pending_dir.as_deref(), Some("d2"));
        let mut r2 = rec(id);
        r2.version = "2.0".into();
        upsert(&db, &r2).unwrap();
        let got = get(&db, id).unwrap().unwrap();
        assert!(got.pinned, "reinstall keeps the pin");
        assert_eq!((got.version.as_str(), got.pending_json), ("2.0", None));
        assert!(upsert(&db, &rec("not-an-id")).is_err());
        let mut bad = rec(id);
        bad.dir = "..\\x".into();
        assert!(upsert(&db, &bad).is_err());
        remove(&db, id).unwrap();
        assert!(list(&db).unwrap().is_empty());
    }
}
