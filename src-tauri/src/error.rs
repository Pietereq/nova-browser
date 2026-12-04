//! The one error type that crosses IPC. The UI gets a stable `code` to branch on and a human message.
//! Internal details (paths, SQL, COM HRESULTs) go to the log, not to the UI.

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ErrorCode {
    Validation,
    NotFound,
    Conflict,
    Blocked,
    Engine,
    Storage,
    Internal,
    /// The password vault is locked or does not exist yet.
    Locked,
    /// Wrong master password, recovery key or backup password.
    Denied,
    /// Too many wrong passwords; wait (vault status says how long).
    RateLimited,
}

#[derive(Debug, Clone, Serialize, TS, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[error("{code:?}: {message}")]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    /// Which input field was wrong, for validation errors.
    pub field: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), field: None }
    }

    /// Names the input field a validation error is about.
    pub fn with_field(mut self, field: &str) -> Self {
        self.field = Some(field.to_string());
        self
    }

    pub fn internal(context: &str, detail: impl std::fmt::Display) -> Self {
        tracing::error!(context, error = %detail, "internal error");
        Self::new(ErrorCode::Internal, "Something went wrong. Details are in the log.")
    }
}

impl From<nova_data::DataError> for AppError {
    fn from(e: nova_data::DataError) -> Self {
        use nova_data::DataError as D;
        match e {
            D::Validation { field, message } => Self { code: ErrorCode::Validation, message, field: Some(field) },
            D::NotFound(what) => Self::new(ErrorCode::NotFound, format!("{what} not found")),
            D::Conflict(msg) => Self::new(ErrorCode::Conflict, msg),
            D::Storage(err) => {
                tracing::error!(error = %err, "storage error");
                Self::new(ErrorCode::Storage, "The browser database could not be read or written.")
            }
        }
    }
}

impl From<nova_engine::EngineError> for AppError {
    fn from(e: nova_engine::EngineError) -> Self {
        use nova_engine::EngineError as E;
        match e {
            E::Blocked(reason) => Self::new(ErrorCode::Blocked, format!("This address is not allowed ({reason}).")),
            E::NoSuchView(id) => Self::new(ErrorCode::NotFound, format!("view {id} not found")),
            other => {
                tracing::error!(error = %other, "engine error");
                Self::new(ErrorCode::Engine, "The browser engine reported an error.")
            }
        }
    }
}

impl From<nova_security::BlockReason> for AppError {
    fn from(r: nova_security::BlockReason) -> Self {
        Self::new(ErrorCode::Blocked, format!("This address is not allowed ({}).", r.code()))
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_details_do_not_leak_to_ui() {
        let e: AppError = nova_data::DataError::Storage(nova_storage::StorageError::Io(std::io::Error::other(
            "C:\\Users\\secret\\path\\app.db locked",
        )))
        .into();
        assert_eq!(e.code, ErrorCode::Storage);
        assert!(!e.message.contains("secret"));
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("\"code\":\"storage\""));
    }

    #[test]
    fn validation_keeps_field() {
        let e: AppError =
            nova_data::DataError::Validation { field: "sidebar.width".into(), message: "too small".into() }.into();
        assert_eq!(e.field.as_deref(), Some("sidebar.width"));
        assert_eq!(e.code, ErrorCode::Validation);
    }
}
