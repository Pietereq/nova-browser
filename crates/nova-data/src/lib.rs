//! Persisted browser data: settings, profile registry and session (global `app.db`); history and bookmarks
//! (per-profile `nova.db`).

pub mod adblock;
pub mod bookmarks;
pub mod downloads;
pub mod extensions;
pub mod history;
pub mod keys;
pub mod profiles;
pub mod session;
pub mod settings;
pub mod setups;
pub mod widgets;
pub mod workspaces;

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error(transparent)]
    Storage(#[from] nova_storage::StorageError),
    #[error("invalid value for `{field}`: {message}")]
    Validation { field: String, message: String },
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
}

impl From<nova_storage::rusqlite::Error> for DataError {
    fn from(e: nova_storage::rusqlite::Error) -> Self {
        Self::Storage(e.into())
    }
}

impl DataError {
    pub(crate) fn invalid(field: &str, message: impl Into<String>) -> Self {
        Self::Validation { field: field.to_string(), message: message.into() }
    }
}

pub type Result<T> = std::result::Result<T, DataError>;

pub(crate) fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub(crate) fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn now_millis() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Only web pages are remembered in history and offered as bookmarks.
pub(crate) fn is_web_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}
