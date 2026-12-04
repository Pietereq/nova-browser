//! The window session in `app.db`: open tabs of every workspace, their groups, the closed-tab stack and the
//! current workspace, restored lazily on the next start (D-015, D-017). Also the clean-exit flag used for crash
//! recovery.

use nova_storage::{rusqlite::params, Database};
use nova_tabs::{ClosedTab, Group, SavedTab};
use uuid::Uuid;

use crate::Result;

/// Favicons larger than this are not persisted (they are re-fetched when the page loads).
pub const MAX_FAVICON_CHARS: usize = 32 * 1024;

const CLEAN_EXIT: &str = "clean_exit";
const CURRENT_WORKSPACE: &str = "current_workspace";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Session {
    pub tabs: Vec<SavedTab>,
    pub groups: Vec<Group>,
    pub closed: Vec<ClosedTab>,
    pub current: Option<Uuid>,
}

fn small(favicon: &Option<String>) -> Option<&str> {
    favicon.as_deref().filter(|f| f.len() <= MAX_FAVICON_CHARS)
}

/// Replaces the saved session in one transaction.
pub fn save(db: &Database, s: &Session) -> Result<()> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM session_tabs", [])?;
    tx.execute("DELETE FROM tab_groups", [])?;
    tx.execute("DELETE FROM closed_tabs", [])?;
    {
        let mut g = tx
            .prepare("INSERT INTO tab_groups (id, workspace_id, name, color, collapsed) VALUES (?1, ?2, ?3, ?4, ?5)")?;
        for x in &s.groups {
            g.execute(params![x.id.to_string(), x.workspace.to_string(), x.name, x.color, x.collapsed as i64])?;
        }
        let mut t = tx.prepare(
            "INSERT INTO session_tabs
               (position, workspace_id, profile_id, group_id, url, title, favicon, pinned, active, split_ratio)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for (i, x) in s.tabs.iter().enumerate() {
            t.execute(params![
                i as i64,
                x.workspace.to_string(),
                x.profile.to_string(),
                x.group.map(|g| g.to_string()),
                x.url,
                x.title,
                small(&x.favicon),
                x.pinned as i64,
                x.active as i64,
                x.split.map(i64::from)
            ])?;
        }
        let mut c = tx.prepare(
            "INSERT INTO closed_tabs (seq, workspace_id, profile_id, url, title, favicon, pinned, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (i, x) in s.closed.iter().enumerate() {
            c.execute(params![
                i as i64,
                x.workspace.to_string(),
                x.profile.to_string(),
                x.url,
                x.title,
                small(&x.favicon),
                x.pinned as i64,
                x.index as i64
            ])?;
        }
    }
    match s.current {
        Some(w) => tx.execute(
            "INSERT INTO app_state (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![CURRENT_WORKSPACE, w.to_string()],
        )?,
        None => tx.execute("DELETE FROM app_state WHERE key = ?1", params![CURRENT_WORKSPACE])?,
    };
    tx.commit()?;
    Ok(())
}

fn uuid(s: &str) -> Option<Uuid> {
    Uuid::parse_str(s).ok()
}

/// Loads the saved session. Rows of deleted profiles or workspaces were removed by the foreign keys; rows not yet
/// assigned to a workspace (run [`crate::workspaces::ensure`] first) are skipped.
pub fn load(db: &Database) -> Result<Session> {
    let conn = db.conn();
    let mut groups = vec![];
    {
        let mut stmt = conn.prepare("SELECT id, workspace_id, name, color, collapsed FROM tab_groups")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for row in rows {
            let (id, ws, name, color, collapsed) = row?;
            let (Some(id), Some(workspace)) = (uuid(&id), uuid(&ws)) else { continue };
            groups.push(Group { id, workspace, name, color, collapsed: collapsed == 1 });
        }
    }
    let mut tabs = vec![];
    {
        let mut stmt = conn.prepare(
            "SELECT workspace_id, profile_id, group_id, url, title, favicon, pinned, active, split_ratio
             FROM session_tabs WHERE workspace_id IS NOT NULL ORDER BY position",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<i64>>(8)?,
            ))
        })?;
        for row in rows {
            let (ws, profile, group, url, title, favicon, pinned, active, split) = row?;
            let (Some(workspace), Some(profile)) = (uuid(&ws), uuid(&profile)) else { continue };
            tabs.push(SavedTab {
                workspace,
                profile,
                group: group.as_deref().and_then(uuid),
                url,
                title,
                favicon,
                pinned: pinned == 1,
                active: active == 1,
                split: split.and_then(|r| u16::try_from(r).ok()),
            });
        }
    }
    let mut closed = vec![];
    {
        let mut stmt = conn.prepare(
            "SELECT workspace_id, profile_id, url, title, favicon, pinned, position FROM closed_tabs ORDER BY seq",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        for row in rows {
            let (ws, profile, url, title, favicon, pinned, index) = row?;
            let (Some(workspace), Some(profile)) = (uuid(&ws), uuid(&profile)) else { continue };
            closed.push(ClosedTab {
                workspace,
                profile,
                url,
                title,
                favicon,
                pinned: pinned == 1,
                index: index.max(0) as usize,
            });
        }
    }
    let current = get_state(&conn, CURRENT_WORKSPACE)?.as_deref().and_then(uuid);
    Ok(Session { tabs, groups, closed, current })
}

fn get_state(conn: &nova_storage::rusqlite::Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM app_state WHERE key = ?1")?;
    let mut rows = stmt.query(params![key])?;
    Ok(match rows.next()? {
        Some(r) => Some(r.get(0)?),
        None => None,
    })
}

/// Marks the start of a run and returns whether the previous run ended cleanly. A first run (no flag yet) counts
/// as clean. The flag is set back with [`mark_clean_exit`] after the final session save.
pub fn begin_run(db: &Database) -> Result<bool> {
    let conn = db.conn();
    let previous = get_state(&conn, CLEAN_EXIT)?;
    conn.execute(
        "INSERT INTO app_state (key, value) VALUES (?1, '0') ON CONFLICT(key) DO UPDATE SET value = '0'",
        params![CLEAN_EXIT],
    )?;
    Ok(previous.as_deref() != Some("0"))
}

pub fn mark_clean_exit(db: &Database) -> Result<()> {
    db.conn().execute(
        "INSERT INTO app_state (key, value) VALUES (?1, '1') ON CONFLICT(key) DO UPDATE SET value = '1'",
        params![CLEAN_EXIT],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profiles, workspaces};
    use nova_storage::APP_MIGRATIONS;

    fn setup() -> (Database, Uuid, Uuid, Uuid) {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        let def = profiles::ensure_default(&db).unwrap();
        let w = workspaces::ensure(&db, &def.id).unwrap()[0].id;
        (db, def.id, w, Uuid::new_v4())
    }

    fn tab(ws: Uuid, p: Uuid, u: &str, active: bool) -> SavedTab {
        SavedTab {
            workspace: ws,
            profile: p,
            group: None,
            url: u.into(),
            title: format!("T {u}"),
            favicon: Some("data:image/png;base64,AAAA".into()),
            pinned: false,
            active,
            split: None,
        }
    }

    #[test]
    fn round_trip_with_groups_closed_tabs_and_current_workspace() {
        let (db, p, w, gid) = setup();
        let g = Group { id: gid, workspace: w, name: "G".into(), color: "#3fb68b".into(), collapsed: true };
        let mut t1 = tab(w, p, "https://a/", true);
        t1.group = Some(gid);
        t1.split = Some(420);
        let s = Session {
            tabs: vec![t1, tab(w, p, "https://b/", false)],
            groups: vec![g],
            closed: vec![ClosedTab {
                workspace: w,
                profile: p,
                url: "https://c/".into(),
                title: "C".into(),
                favicon: None,
                pinned: false,
                index: 3,
            }],
            current: Some(w),
        };
        save(&db, &s).unwrap();
        assert_eq!(load(&db).unwrap(), s);

        // Saving again replaces, never appends.
        save(&db, &Session { tabs: s.tabs[1..].to_vec(), current: Some(w), ..Default::default() }).unwrap();
        let again = load(&db).unwrap();
        assert_eq!((again.tabs.len(), again.groups.len(), again.closed.len()), (1, 0, 0));
    }

    #[test]
    fn deleting_a_workspace_or_profile_cascades() {
        let (db, def, w, _) = setup();
        let work = profiles::create(&db, "Praca", None).unwrap();
        let ww = workspaces::create(&db, &work.id, "Praca", None, None).unwrap();
        let s = Session {
            tabs: vec![tab(w, def, "https://a/", true), tab(ww.id, work.id, "https://b/", true)],
            current: Some(ww.id),
            ..Default::default()
        };
        save(&db, &s).unwrap();
        workspaces::delete(&db, &ww.id).unwrap();
        assert_eq!(load(&db).unwrap().tabs.len(), 1);
    }

    #[test]
    fn oversized_favicon_is_dropped() {
        let (db, p, w, _) = setup();
        let mut big = tab(w, p, "https://a/", true);
        big.favicon = Some("x".repeat(MAX_FAVICON_CHARS + 1));
        save(&db, &Session { tabs: vec![big], ..Default::default() }).unwrap();
        assert_eq!(load(&db).unwrap().tabs[0].favicon, None);
    }

    #[test]
    fn clean_exit_flag_detects_a_crash() {
        let (db, ..) = setup();
        assert!(begin_run(&db).unwrap(), "first run counts as clean");
        mark_clean_exit(&db).unwrap();
        assert!(begin_run(&db).unwrap(), "normal exit");
        // No mark_clean_exit: the process was killed.
        assert!(!begin_run(&db).unwrap(), "crash detected");
        assert!(!begin_run(&db).unwrap(), "still flagged until a clean exit");
        mark_clean_exit(&db).unwrap();
        assert!(begin_run(&db).unwrap());
    }
}
