//! Browser profile registry. Each profile maps to a WebView2 profile (separate cookies, storage,
//! cache, extensions) inside the one shared WebView2 environment.

use nova_storage::{rusqlite::params, Database};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{is_hex_color, now_unix, DataError, Result};

pub const MAX_NAME_CHARS: usize = 40;
const PALETTE: &[&str] = &["#7c6cff", "#3fb68b", "#e0a43b", "#e05d6f", "#4aa3df", "#b36ad9"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Profile {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub is_default: bool,
    pub created_at: i64,
}

impl Profile {
    /// WebView2 `ProfileName`: `[A-Za-z0-9_-]`, ≤ 64 chars. Derived from the id, so renames never move data.
    pub fn engine_profile_name(&self) -> String {
        engine_profile_name(&self.id)
    }
}

pub fn engine_profile_name(id: &Uuid) -> String {
    format!("nova-{}", id.simple())
}

fn validate_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_CHARS {
        return Err(DataError::invalid("name", format!("1–{MAX_NAME_CHARS} characters")));
    }
    if n.chars().any(char::is_control) {
        return Err(DataError::invalid("name", "control characters are not allowed"));
    }
    Ok(n.to_string())
}

fn row_to_profile(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<Profile> {
    let id: String = r.get(0)?;
    Ok(Profile {
        id: Uuid::parse_str(&id).unwrap_or_default(),
        name: r.get(1)?,
        color: r.get(2)?,
        is_default: r.get::<_, i64>(3)? == 1,
        created_at: r.get(4)?,
    })
}

pub fn list(db: &Database) -> Result<Vec<Profile>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(
        "SELECT id, name, color, is_default, created_at FROM profiles ORDER BY is_default DESC, created_at, name",
    )?;
    let rows = stmt.query_map([], row_to_profile)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn get(db: &Database, id: &Uuid) -> Result<Profile> {
    db.conn()
        .query_row(
            "SELECT id, name, color, is_default, created_at FROM profiles WHERE id = ?1",
            params![id.to_string()],
            row_to_profile,
        )
        .map_err(|e| match e {
            nova_storage::rusqlite::Error::QueryReturnedNoRows => DataError::NotFound("profile".into()),
            e => e.into(),
        })
}

/// Creates the default profile on first run; returns it.
pub fn ensure_default(db: &Database) -> Result<Profile> {
    if let Some(p) = list(db)?.into_iter().find(|p| p.is_default) {
        return Ok(p);
    }
    insert(db, "Personal", PALETTE[0], true)
}

pub fn create(db: &Database, name: &str, color: Option<&str>) -> Result<Profile> {
    let name = validate_name(name)?;
    let existing = list(db)?;
    let color = match color {
        Some(c) if is_hex_color(c) => c.to_string(),
        Some(_) => return Err(DataError::invalid("color", "expected #rrggbb")),
        None => PALETTE[existing.len() % PALETTE.len()].to_string(),
    };
    ensure_unique(&existing, &name, None)?;
    insert(db, &name, &color, false)
}

fn insert(db: &Database, name: &str, color: &str, is_default: bool) -> Result<Profile> {
    let p = Profile { id: Uuid::new_v4(), name: name.into(), color: color.into(), is_default, created_at: now_unix() };
    db.conn().execute(
        "INSERT INTO profiles (id, name, color, is_default, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![p.id.to_string(), p.name, p.color, p.is_default as i64, p.created_at],
    )?;
    tracing::info!(profile = %p.id, "profile created");
    Ok(p)
}

fn ensure_unique(existing: &[Profile], name: &str, except: Option<&Uuid>) -> Result<()> {
    if existing.iter().any(|p| Some(&p.id) != except && p.name.to_lowercase() == name.to_lowercase()) {
        return Err(DataError::Conflict(format!("a profile named \"{name}\" already exists")));
    }
    Ok(())
}

pub fn rename(db: &Database, id: &Uuid, name: &str) -> Result<Profile> {
    let name = validate_name(name)?;
    get(db, id)?;
    ensure_unique(&list(db)?, &name, Some(id))?;
    db.conn().execute("UPDATE profiles SET name = ?1 WHERE id = ?2", params![name, id.to_string()])?;
    get(db, id)
}

pub fn set_color(db: &Database, id: &Uuid, color: &str) -> Result<Profile> {
    if !is_hex_color(color) {
        return Err(DataError::invalid("color", "expected #rrggbb"));
    }
    get(db, id)?;
    db.conn().execute("UPDATE profiles SET color = ?1 WHERE id = ?2", params![color, id.to_string()])?;
    get(db, id)
}

/// Removes a profile from the registry. Its WebView2 data is deleted separately by the engine
/// (`ICoreWebView2Profile8::Delete`) once no view uses it.
pub fn delete(db: &Database, id: &Uuid) -> Result<Profile> {
    let p = get(db, id)?;
    if p.is_default {
        return Err(DataError::Conflict("the default profile cannot be deleted".into()));
    }
    db.conn().execute("DELETE FROM profiles WHERE id = ?1", params![id.to_string()])?;
    tracing::info!(profile = %id, "profile deleted");
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::APP_MIGRATIONS;

    fn db() -> Database {
        Database::open_in_memory(APP_MIGRATIONS).unwrap()
    }

    #[test]
    fn default_profile_is_created_once() {
        let db = db();
        let a = ensure_default(&db).unwrap();
        let b = ensure_default(&db).unwrap();
        assert_eq!(a, b);
        assert!(a.is_default);
        assert_eq!(list(&db).unwrap().len(), 1);
    }

    #[test]
    fn create_rename_delete() {
        let db = db();
        let def = ensure_default(&db).unwrap();
        let w = create(&db, "  Work  ", None).unwrap();
        assert_eq!(w.name, "Work");
        assert!(is_hex_color(&w.color));
        let w2 = rename(&db, &w.id, "Job").unwrap();
        assert_eq!(w2.name, "Job");
        assert_eq!(w2.id, w.id);
        assert_eq!(list(&db).unwrap().first().unwrap().id, def.id, "default listed first");
        delete(&db, &w.id).unwrap();
        assert!(matches!(get(&db, &w.id), Err(DataError::NotFound(_))));
    }

    #[test]
    fn validation_and_conflicts() {
        let db = db();
        let def = ensure_default(&db).unwrap();
        assert!(create(&db, "", None).is_err());
        assert!(create(&db, &"x".repeat(41), None).is_err());
        assert!(create(&db, "bad\u{0007}name", None).is_err());
        assert!(create(&db, "Ok", Some("blue")).is_err());
        assert!(matches!(create(&db, "personal", None), Err(DataError::Conflict(_))));
        assert!(matches!(delete(&db, &def.id), Err(DataError::Conflict(_))));
        let a = create(&db, "A", None).unwrap();
        create(&db, "B", None).unwrap();
        assert!(matches!(rename(&db, &a.id, "b"), Err(DataError::Conflict(_))));
        rename(&db, &a.id, "a").unwrap(); // case change of own name is fine
        assert!(matches!(rename(&db, &Uuid::new_v4(), "Z"), Err(DataError::NotFound(_))));
        assert_eq!(set_color(&db, &a.id, "#123abc").unwrap().color, "#123abc");
        assert!(set_color(&db, &a.id, "red").is_err());
        assert!(matches!(set_color(&db, &Uuid::new_v4(), "#000000"), Err(DataError::NotFound(_))));
    }

    #[test]
    fn engine_profile_name_is_valid_for_webview2() {
        let n = engine_profile_name(&Uuid::new_v4());
        assert!(n.len() <= 64);
        assert!(n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }
}
