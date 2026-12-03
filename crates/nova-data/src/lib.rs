//! Settings and profile registry, persisted in the global `app.db`.

pub mod profiles;
pub mod settings;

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
