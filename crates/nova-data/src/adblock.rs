//! Content blocking data (D-021): sites where blocking is off (per profile `nova.db`) and one daily total of
//! blocked requests (global `app.db`). No list of visited sites is stored.

use nova_storage::{rusqlite::params, Database};

use crate::{now_unix, DataError, Result};

/// Normalizes a site for the exception list: lowercase host without `www.`.
pub fn site_key(host: &str) -> Result<String> {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h).to_string();
    let ok = !h.is_empty() && h.len() <= 253 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b));
    if !ok {
        return Err(DataError::invalid("host", "not a host name"));
    }
    Ok(h)
}

pub fn exceptions(db: &Database) -> Result<Vec<String>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT host FROM adblock_exceptions ORDER BY host")?;
    let v = st.query_map([], |r| r.get(0))?.collect::<std::result::Result<Vec<String>, _>>()?;
    Ok(v)
}

/// Turns blocking off (`allowed = true`) or back on for a site.
pub fn set_exception(db: &Database, host: &str, allowed: bool) -> Result<String> {
    let h = site_key(host)?;
    if allowed {
        db.conn().execute(
            "INSERT INTO adblock_exceptions (host, added_at) VALUES (?1, ?2) ON CONFLICT (host) DO NOTHING",
            params![h, now_unix()],
        )?;
    } else {
        db.conn().execute("DELETE FROM adblock_exceptions WHERE host = ?1", [&h])?;
    }
    Ok(h)
}

/// Adds `n` to the total of `day` (YYYY-MM-DD).
pub fn add_blocked(db: &Database, day: &str, n: u64) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    db.conn().execute(
        "INSERT INTO adblock_daily (day, blocked) VALUES (?1, ?2)
         ON CONFLICT (day) DO UPDATE SET blocked = blocked + excluded.blocked",
        params![day, n as i64],
    )?;
    Ok(())
}

/// The last `days` daily totals, newest first.
pub fn daily(db: &Database, days: u32) -> Result<Vec<(String, u64)>> {
    let c = db.conn();
    let mut st = c.prepare("SELECT day, blocked FROM adblock_daily ORDER BY day DESC LIMIT ?1")?;
    let v = st
        .query_map([days], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(v)
}

/// Deletes all daily totals.
pub fn clear_daily(db: &Database) -> Result<()> {
    db.conn().execute("DELETE FROM adblock_daily", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::{APP_MIGRATIONS, PROFILE_MIGRATIONS};

    #[test]
    fn exceptions_are_normalized_and_toggle() {
        let db = Database::open_in_memory(PROFILE_MIGRATIONS).unwrap();
        assert_eq!(set_exception(&db, "WWW.Example.com.", true).unwrap(), "example.com");
        set_exception(&db, "example.com", true).unwrap();
        set_exception(&db, "news.example", true).unwrap();
        assert_eq!(exceptions(&db).unwrap(), ["example.com", "news.example"]);
        set_exception(&db, "www.example.com", false).unwrap();
        assert_eq!(exceptions(&db).unwrap(), ["news.example"]);
        assert!(set_exception(&db, "a b", true).is_err());
        assert!(set_exception(&db, "", true).is_err());
    }

    #[test]
    fn daily_totals_add_up() {
        let db = Database::open_in_memory(APP_MIGRATIONS).unwrap();
        add_blocked(&db, "2026-12-03", 5).unwrap();
        add_blocked(&db, "2026-12-04", 2).unwrap();
        add_blocked(&db, "2026-12-04", 3).unwrap();
        add_blocked(&db, "2026-12-04", 0).unwrap();
        assert_eq!(daily(&db, 7).unwrap(), [("2026-12-04".to_string(), 5), ("2026-12-03".to_string(), 5)]);
        clear_daily(&db).unwrap();
        assert!(daily(&db, 7).unwrap().is_empty());
    }
}
