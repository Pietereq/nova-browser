//! Content of the new tab cards (D-028): a note and a task list. Local only, one JSON row (key `widgets`) in the
//! settings table; the cards themselves are chosen in `settings.newTab.widgets`.

use nova_storage::{rusqlite::params, Database};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{now_unix, DataError, Result};

const KEY: &str = "widgets";
pub const NOTES_MAX: usize = 20_000;
pub const TODOS_MAX: usize = 100;
pub const TODO_TEXT_MAX: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct WidgetData {
    pub notes: String,
    pub todos: Vec<Todo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Todo {
    pub text: String,
    pub done: bool,
}

impl WidgetData {
    pub fn validate(&self) -> Result<()> {
        if self.notes.chars().count() > NOTES_MAX {
            return Err(DataError::invalid("widgets.notes", format!("at most {NOTES_MAX} characters")));
        }
        if self.todos.len() > TODOS_MAX {
            return Err(DataError::invalid("widgets.todos", format!("at most {TODOS_MAX} tasks")));
        }
        for t in &self.todos {
            let n = t.text.trim().chars().count();
            if n == 0 || n > TODO_TEXT_MAX || t.text.chars().any(char::is_control) {
                return Err(DataError::invalid("widgets.todos", format!("tasks of 1–{TODO_TEXT_MAX} characters")));
            }
        }
        Ok(())
    }
}

pub fn get(db: &Database) -> Result<WidgetData> {
    let conn = db.conn();
    let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = ?1")?;
    let mut rows = stmt.query(params![KEY])?;
    let Some(r) = rows.next()? else { return Ok(WidgetData::default()) };
    let raw: String = r.get(0)?;
    Ok(serde_json::from_str(&raw).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "new tab card content unreadable; starting empty");
        WidgetData::default()
    }))
}

pub fn set(db: &Database, data: &WidgetData) -> Result<()> {
    data.validate()?;
    let json = serde_json::to_string(data).map_err(|e| DataError::invalid("widgets", e.to_string()))?;
    db.conn().execute(
        "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![KEY, json, now_unix()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::APP_MIGRATIONS;

    #[test]
    fn stores_notes_and_tasks_and_rejects_bad_ones() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        assert_eq!(get(&db).unwrap(), WidgetData::default());
        let data = WidgetData { notes: "zakupy".into(), todos: vec![Todo { text: "mleko".into(), done: true }] };
        set(&db, &data).unwrap();
        assert_eq!(get(&db).unwrap(), data);
        let blank = WidgetData { notes: String::new(), todos: vec![Todo { text: "  ".into(), done: false }] };
        assert!(set(&db, &blank).is_err());
        let long = WidgetData { notes: "x".repeat(NOTES_MAX + 1), todos: vec![] };
        assert!(set(&db, &long).is_err());
        assert_eq!(get(&db).unwrap(), data, "a rejected save changes nothing");
    }
}
