//! Workspaces (D-017): named sets of tabs in one window, each bound to exactly one profile.

use nova_storage::{rusqlite::params, Database};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

use crate::{is_hex_color, now_unix, profiles, DataError, Result};

pub const MAX_NAME_CHARS: usize = 40;
/// Name of the workspace created for the default profile on first run.
pub const DEFAULT_NAME: &str = "Osobisty";
const PALETTE: &[&str] = &["#ff6b81", "#7c6cff", "#3fb68b", "#e0a43b", "#4aa3df", "#b36ad9"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Workspace {
    pub id: Uuid,
    pub profile_id: Uuid,
    pub name: String,
    /// `#rrggbb`
    pub color: String,
    /// One short glyph shown in the switcher (a letter or an emoji).
    pub icon: String,
    pub position: i64,
    pub created_at: i64,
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

/// Icons are short: up to 4 chars covers one emoji with a variation selector or skin tone.
fn validate_icon(icon: &str) -> Result<String> {
    let i = icon.trim();
    if i.is_empty() || i.chars().count() > 4 || i.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(DataError::invalid("icon", "one letter or emoji"));
    }
    Ok(i.to_string())
}

fn validate_color(color: &str) -> Result<String> {
    if !is_hex_color(color) {
        return Err(DataError::invalid("color", "expected #rrggbb"));
    }
    Ok(color.to_string())
}

fn default_icon(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

fn row(r: &nova_storage::rusqlite::Row<'_>) -> nova_storage::rusqlite::Result<Workspace> {
    let id: String = r.get(0)?;
    let profile: String = r.get(1)?;
    Ok(Workspace {
        id: Uuid::parse_str(&id).unwrap_or_default(),
        profile_id: Uuid::parse_str(&profile).unwrap_or_default(),
        name: r.get(2)?,
        color: r.get(3)?,
        icon: r.get(4)?,
        position: r.get(5)?,
        created_at: r.get(6)?,
    })
}

const COLUMNS: &str = "id, profile_id, name, color, icon, position, created_at";

pub fn list(db: &Database) -> Result<Vec<Workspace>> {
    let conn = db.conn();
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM workspaces ORDER BY position, created_at"))?;
    let rows = stmt.query_map([], row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn get(db: &Database, id: &Uuid) -> Result<Workspace> {
    db.conn()
        .query_row(&format!("SELECT {COLUMNS} FROM workspaces WHERE id = ?1"), params![id.to_string()], row)
        .map_err(|e| match e {
            nova_storage::rusqlite::Error::QueryReturnedNoRows => DataError::NotFound("workspace".into()),
            e => e.into(),
        })
}

pub fn create(
    db: &Database,
    profile_id: &Uuid,
    name: &str,
    color: Option<&str>,
    icon: Option<&str>,
) -> Result<Workspace> {
    let name = validate_name(name)?;
    profiles::get(db, profile_id)?; // the profile must exist
    let existing = list(db)?;
    let color = match color {
        Some(c) => validate_color(c)?,
        None => PALETTE[existing.len() % PALETTE.len()].to_string(),
    };
    let icon = match icon {
        Some(i) => validate_icon(i)?,
        None => default_icon(&name),
    };
    let ws = Workspace {
        id: Uuid::new_v4(),
        profile_id: *profile_id,
        name,
        color,
        icon,
        position: existing.iter().map(|w| w.position).max().map_or(0, |p| p + 1),
        created_at: now_unix(),
    };
    db.conn().execute(
        "INSERT INTO workspaces (id, profile_id, name, color, icon, position, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![ws.id.to_string(), ws.profile_id.to_string(), ws.name, ws.color, ws.icon, ws.position, ws.created_at],
    )?;
    Ok(ws)
}

/// Renames, recolours or changes the icon. The profile of a workspace never changes (its tabs belong to it).
pub fn update(
    db: &Database,
    id: &Uuid,
    name: Option<&str>,
    color: Option<&str>,
    icon: Option<&str>,
) -> Result<Workspace> {
    let mut ws = get(db, id)?;
    if let Some(n) = name {
        ws.name = validate_name(n)?;
    }
    if let Some(c) = color {
        ws.color = validate_color(c)?;
    }
    if let Some(i) = icon {
        ws.icon = validate_icon(i)?;
    }
    db.conn().execute(
        "UPDATE workspaces SET name = ?2, color = ?3, icon = ?4 WHERE id = ?1",
        params![ws.id.to_string(), ws.name, ws.color, ws.icon],
    )?;
    Ok(ws)
}

/// Deletes a workspace (its saved tabs, groups and closed tabs cascade). The last workspace cannot be deleted.
pub fn delete(db: &Database, id: &Uuid) -> Result<()> {
    get(db, id)?;
    if list(db)?.len() <= 1 {
        return Err(DataError::Conflict("the last workspace cannot be deleted".into()));
    }
    db.conn().execute("DELETE FROM workspaces WHERE id = ?1", params![id.to_string()])?;
    Ok(())
}

/// First-run and upgrade fix-up, run before the session is loaded:
/// * the default profile gets the workspace "Osobisty" when there are no workspaces at all;
/// * Stage 4 session rows (no workspace yet) move to the first workspace of their profile, created on demand and
///   named after the profile (D-017: one profile per workspace).
pub fn ensure(db: &Database, default_profile: &Uuid) -> Result<Vec<Workspace>> {
    if list(db)?.is_empty() {
        create(db, default_profile, DEFAULT_NAME, None, None)?;
    }
    let orphan_profiles: Vec<String> = {
        let conn = db.conn();
        let mut stmt = conn.prepare("SELECT DISTINCT profile_id FROM session_tabs WHERE workspace_id IS NULL")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    };
    for p in orphan_profiles {
        let Ok(profile) = Uuid::parse_str(&p) else { continue };
        let ws = match list(db)?.into_iter().find(|w| w.profile_id == profile) {
            Some(w) => w,
            None => {
                let name = profiles::get(db, &profile).map(|pr| pr.name).unwrap_or_else(|_| "Profil".into());
                create(db, &profile, &name, None, None)?
            }
        };
        db.conn().execute(
            "UPDATE session_tabs SET workspace_id = ?1 WHERE workspace_id IS NULL AND profile_id = ?2",
            params![ws.id.to_string(), p],
        )?;
    }
    list(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::APP_MIGRATIONS;

    fn db() -> Database {
        Database::open_in_memory(APP_MIGRATIONS).unwrap()
    }

    #[test]
    fn ensure_creates_default_workspace_once() {
        let db = db();
        let def = profiles::ensure_default(&db).unwrap();
        let first = ensure(&db, &def.id).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!((first[0].name.as_str(), first[0].profile_id, first[0].icon.as_str()), (DEFAULT_NAME, def.id, "O"));
        assert_eq!(ensure(&db, &def.id).unwrap(), first, "idempotent");
    }

    #[test]
    fn stage4_session_rows_move_to_workspaces_of_their_profiles() {
        let db = db();
        let def = profiles::ensure_default(&db).unwrap();
        let work = profiles::create(&db, "Praca", None).unwrap();
        for (i, p) in [def.id, work.id, def.id].iter().enumerate() {
            db.conn()
                .execute(
                    "INSERT INTO session_tabs (position, profile_id, url, title, pinned, active) VALUES (?1, ?2, 'https://x/', '', 0, 0)",
                    params![i as i64, p.to_string()],
                )
                .unwrap();
        }
        let all = ensure(&db, &def.id).unwrap();
        assert_eq!(all.len(), 2);
        let w_work = all.iter().find(|w| w.profile_id == work.id).unwrap();
        assert_eq!(w_work.name, "Praca");
        let nulls: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM session_tabs WHERE workspace_id IS NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(nulls, 0);
        let in_work: i64 = db
            .conn()
            .query_row(
                "SELECT count(*) FROM session_tabs WHERE workspace_id = ?1",
                params![w_work.id.to_string()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(in_work, 1);
    }

    #[test]
    fn create_update_delete_and_validation() {
        let db = db();
        let def = profiles::ensure_default(&db).unwrap();
        ensure(&db, &def.id).unwrap();
        let w = create(&db, &def.id, "  Zakupy ", Some("#123456"), Some("🛒")).unwrap();
        assert_eq!((w.name.as_str(), w.icon.as_str(), w.position), ("Zakupy", "🛒", 1));
        let w = update(&db, &w.id, Some("Dom"), None, Some("D")).unwrap();
        assert_eq!((w.name.as_str(), w.icon.as_str(), w.color.as_str()), ("Dom", "D", "#123456"));
        assert!(create(&db, &def.id, "", None, None).is_err());
        assert!(create(&db, &def.id, "x", Some("red"), None).is_err());
        assert!(create(&db, &def.id, "x", None, Some("too long")).is_err());
        assert!(create(&db, &Uuid::new_v4(), "x", None, None).is_err(), "unknown profile");
        delete(&db, &w.id).unwrap();
        let last = list(&db).unwrap()[0].id;
        assert!(matches!(delete(&db, &last), Err(DataError::Conflict(_))));
    }

    #[test]
    fn deleting_a_profile_removes_its_workspaces() {
        let db = db();
        let def = profiles::ensure_default(&db).unwrap();
        ensure(&db, &def.id).unwrap();
        let work = profiles::create(&db, "Praca", None).unwrap();
        create(&db, &work.id, "Praca", None, None).unwrap();
        profiles::delete(&db, &work.id).unwrap();
        assert!(list(&db).unwrap().iter().all(|w| w.profile_id == def.id));
    }
}
