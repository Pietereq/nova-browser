//! Saved setups (D-027): named snapshots of the whole look (the look sections of the settings), so a user can keep
//! several complete versions of NOVA and switch between them. Stored as one JSON row (key `setups`) in the
//! settings table; what a snapshot holds is decided by the caller (`look::SECTIONS`).

use nova_storage::{rusqlite::params, Database};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use uuid::Uuid;

use crate::{now_unix, DataError, Result};

const KEY: &str = "setups";
pub const SETUPS_MAX: usize = 40;
pub const SETUP_NAME_MAX: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Setup {
    pub id: Uuid,
    pub name: String,
    /// Unix seconds of the last save.
    pub saved_at: i64,
    /// The look sections, as a settings merge patch.
    pub look: Value,
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > SETUP_NAME_MAX || n.chars().any(char::is_control) {
        return Err(DataError::invalid("setup.name", format!("1–{SETUP_NAME_MAX} characters")));
    }
    Ok(n.to_string())
}

pub fn list(db: &Database) -> Result<Vec<Setup>> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = ?1")?;
    let mut rows = stmt.query(params![KEY])?;
    let Some(r) = rows.next()? else { return Ok(Vec::new()) };
    let raw: String = r.get(0)?;
    Ok(serde_json::from_str(&raw).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "saved setups unreadable; starting with none");
        Vec::new()
    }))
}

fn store(db: &Database, all: &[Setup]) -> Result<()> {
    let json = serde_json::to_string(all).map_err(|e| DataError::invalid("setups", e.to_string()))?;
    db.conn().execute(
        "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![KEY, json, now_unix()],
    )?;
    Ok(())
}

/// Saves `look` under `name`; a setup with the same name is overwritten.
pub fn save(db: &Database, name: &str, look: Value) -> Result<Setup> {
    let name = check_name(name)?;
    let mut all = list(db)?;
    let setup = match all.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&name)) {
        Some(s) => {
            s.look = look;
            s.saved_at = now_unix();
            s.clone()
        }
        None => {
            if all.len() >= SETUPS_MAX {
                return Err(DataError::invalid("setups", format!("at most {SETUPS_MAX} setups")));
            }
            let s = Setup { id: Uuid::new_v4(), name, saved_at: now_unix(), look };
            all.push(s.clone());
            s
        }
    };
    store(db, &all)?;
    Ok(setup)
}

pub fn get(db: &Database, id: &Uuid) -> Result<Setup> {
    list(db)?.into_iter().find(|s| s.id == *id).ok_or_else(|| DataError::NotFound("setup".into()))
}

pub fn rename(db: &Database, id: &Uuid, name: &str) -> Result<Setup> {
    let name = check_name(name)?;
    let mut all = list(db)?;
    if all.iter().any(|s| s.id != *id && s.name.eq_ignore_ascii_case(&name)) {
        return Err(DataError::invalid("setup.name", "a setup with this name exists"));
    }
    let s = all.iter_mut().find(|s| s.id == *id).ok_or_else(|| DataError::NotFound("setup".into()))?;
    s.name = name;
    let out = s.clone();
    store(db, &all)?;
    Ok(out)
}

/// A copy named "<name> (kopia)" (or with a number when that exists).
pub fn duplicate(db: &Database, id: &Uuid) -> Result<Setup> {
    let src = get(db, id)?;
    let all = list(db)?;
    let base: String = src.name.chars().take(SETUP_NAME_MAX - 10).collect();
    let name = (1..)
        .map(|i| if i == 1 { format!("{base} (kopia)") } else { format!("{base} (kopia {i})") })
        .find(|n| !all.iter().any(|s| s.name.eq_ignore_ascii_case(n)))
        .expect("free name");
    save(db, &name, src.look)
}

pub fn delete(db: &Database, id: &Uuid) -> Result<()> {
    let mut all = list(db)?;
    let before = all.len();
    all.retain(|s| s.id != *id);
    if all.len() == before {
        return Err(DataError::NotFound("setup".into()));
    }
    store(db, &all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::APP_MIGRATIONS;
    use serde_json::json;

    #[test]
    fn save_overwrite_rename_duplicate_delete() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        assert!(list(&db).unwrap().is_empty());
        let a = save(&db, " Praca ", json!({"appearance": {"corners": "sharp"}})).unwrap();
        assert_eq!(a.name, "Praca");
        let a2 = save(&db, "praca", json!({"appearance": {"corners": "round"}})).unwrap();
        assert_eq!((a2.id, list(&db).unwrap().len()), (a.id, 1), "same name overwrites");
        assert_eq!(get(&db, &a.id).unwrap().look["appearance"]["corners"], "round");
        let d = duplicate(&db, &a.id).unwrap();
        assert_eq!(d.name, "Praca (kopia)");
        assert_eq!(duplicate(&db, &a.id).unwrap().name, "Praca (kopia 2)");
        assert!(rename(&db, &d.id, "PRACA").is_err(), "names stay unique");
        assert_eq!(rename(&db, &d.id, "Gry").unwrap().name, "Gry");
        assert!(save(&db, "", json!({})).is_err());
        delete(&db, &a.id).unwrap();
        assert!(delete(&db, &a.id).is_err());
        assert_eq!(list(&db).unwrap().len(), 2);
    }
}
