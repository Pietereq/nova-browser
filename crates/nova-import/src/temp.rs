//! Private temporary copies of another browser's SQLite files. The source is only read; the copy (with its
//! `-wal` / `-journal` companions, so recent changes are included) is opened and deleted afterwards.

use std::path::{Path, PathBuf};

use nova_storage::rusqlite::{Connection, OpenFlags};

use crate::{ImportError, Result};

/// A folder in `%TEMP%` holding copies; removed when dropped.
pub struct TempCopy {
    dir: PathBuf,
    db: PathBuf,
}

/// Windows "file in use" errors (sharing / lock violation).
fn locked(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(32) | Some(33))
}

impl TempCopy {
    /// Copies `src` (and its companions, when present) into a new temporary folder.
    pub fn of(src: &Path, browser: &str) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("nova-import-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir)?;
        let name = src.file_name().ok_or_else(|| ImportError::format("baza danych", "no file name"))?;
        let copy = Self { db: dir.join(name), dir };
        let mut files = vec![(src.to_path_buf(), copy.db.clone())];
        for suffix in ["-wal", "-journal"] {
            let mut s = src.as_os_str().to_owned();
            s.push(suffix);
            let s = PathBuf::from(s);
            if s.is_file() {
                let mut d = copy.db.as_os_str().to_owned();
                d.push(suffix);
                files.push((s, PathBuf::from(d)));
            }
        }
        for (from, to) in files {
            std::fs::copy(&from, &to).map_err(|e| {
                if locked(&e) {
                    ImportError::Locked(browser.into())
                } else {
                    e.into()
                }
            })?;
        }
        Ok(copy)
    }

    /// Opens the copy. Read-write only so SQLite can apply the copied journal; the source is untouched.
    pub fn open(&self) -> Result<Connection> {
        let c =
            Connection::open_with_flags(&self.db, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        c.busy_timeout(std::time::Duration::from_secs(2))?;
        // Fails early with a clear error if this is not a database.
        c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
        Ok(c)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.dir) {
            tracing::warn!(error = %e, "could not remove the temporary import copy");
        }
    }
}
