//! The window session: open tabs saved in `app.db` and restored lazily on the next start (D-015).

use nova_storage::{rusqlite::params, Database};
use nova_tabs::SavedTab;
use uuid::Uuid;

use crate::Result;

/// Favicons larger than this are not persisted (they are re-fetched when the page loads).
pub const MAX_FAVICON_CHARS: usize = 32 * 1024;

/// Replaces the saved session in one transaction.
pub fn save(db: &Database, tabs: &[SavedTab], active: Option<usize>) -> Result<()> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM session_tabs", [])?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO session_tabs (position, profile_id, url, title, favicon, pinned, active)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, t) in tabs.iter().enumerate() {
            let favicon = t.favicon.as_deref().filter(|f| f.len() <= MAX_FAVICON_CHARS);
            stmt.execute(params![
                i as i64,
                t.profile.to_string(),
                t.url,
                t.title,
                favicon,
                t.pinned as i64,
                (active == Some(i)) as i64
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Loads the saved session. Rows whose profile no longer exists were removed by the foreign key.
pub fn load(db: &Database) -> Result<(Vec<SavedTab>, Option<usize>)> {
    let conn = db.conn();
    let mut stmt =
        conn.prepare("SELECT profile_id, url, title, favicon, pinned, active FROM session_tabs ORDER BY position")?;
    let mut tabs = vec![];
    let mut active = None;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    for row in rows {
        let (profile, url, title, favicon, pinned, is_active) = row?;
        let Ok(profile) = Uuid::parse_str(&profile) else { continue };
        if is_active == 1 {
            active = Some(tabs.len());
        }
        tabs.push(SavedTab { profile, url, title, favicon, pinned: pinned == 1 });
    }
    Ok((tabs, active))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles;
    use nova_storage::APP_MIGRATIONS;

    #[test]
    fn round_trip_and_profile_cascade() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        let def = profiles::ensure_default(&db).unwrap();
        let work = profiles::create(&db, "Work", None).unwrap();
        let t = |p: Uuid, u: &str, pinned| SavedTab {
            profile: p,
            url: u.into(),
            title: format!("T {u}"),
            favicon: Some("data:image/png;base64,AAAA".into()),
            pinned,
        };
        let tabs = vec![t(def.id, "https://a/", true), t(work.id, "https://b/", false), t(def.id, "https://c/", false)];
        save(&db, &tabs, Some(1)).unwrap();
        assert_eq!(load(&db).unwrap(), (tabs.clone(), Some(1)));

        // Saving again replaces, never appends.
        save(&db, &tabs[..1], Some(0)).unwrap();
        assert_eq!(load(&db).unwrap().0.len(), 1);

        save(&db, &tabs, Some(1)).unwrap();
        profiles::delete(&db, &work.id).unwrap();
        let (left, _) = load(&db).unwrap();
        assert_eq!(left.len(), 2, "tabs of a deleted profile are gone");
    }

    #[test]
    fn oversized_favicon_is_dropped() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        let def = profiles::ensure_default(&db).unwrap();
        let big = SavedTab {
            profile: def.id,
            url: "https://a/".into(),
            title: String::new(),
            favicon: Some("x".repeat(MAX_FAVICON_CHARS + 1)),
            pinned: false,
        };
        save(&db, &[big], None).unwrap();
        assert_eq!(load(&db).unwrap().0[0].favicon, None);
    }
}
