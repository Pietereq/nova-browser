//! Browser engine host: one shared WebView2 environment and the content views (tabs) created from it.
//!
//! Content views are plain `ICoreWebView2Controller`s parented to the app window. They never get any
//! application bridge: web messages and host objects are disabled, so pages have no channel to the app.
//!
//! **Threading:** everything in this crate must be used on the UI thread that owns the parent window
//! (WebView2 is single-threaded apartment). Completion callbacks and events arrive on that thread via
//! its message loop. Types here are intentionally `!Send`.

#[cfg(windows)]
mod host;
#[cfg(windows)]
mod util;

#[cfg(windows)]
pub use host::{create_environment, EngineHost, EnvironmentConfig};

/// Identifier of a content view, unique for the life of the process.
pub type ViewId = u64;

/// Physical-pixel rectangle relative to the parent window's client area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Which WebView2 profile a view uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileSpec {
    /// WebView2 `ProfileName` (`[A-Za-z0-9_-]`, ≤ 64 chars).
    pub engine_name: String,
    /// InPrivate: nothing persisted after the last view of this profile closes.
    pub in_private: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryAction {
    Back,
    Forward,
    Reload,
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    /// The controller exists; pending bounds/visibility/URL were applied.
    Ready {
        view: ViewId,
    },
    CreateFailed {
        view: ViewId,
        error: String,
    },
    NavigationStarting {
        view: ViewId,
        url: String,
    },
    NavigationCompleted {
        view: ViewId,
        success: bool,
        http_status: i32,
    },
    /// Back/forward availability changed.
    HistoryChanged {
        view: ViewId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    SourceChanged {
        view: ViewId,
        url: String,
    },
    TitleChanged {
        view: ViewId,
        title: String,
    },
    /// A navigation or external-protocol launch was refused by policy.
    NavigationBlocked {
        view: ViewId,
        url: String,
        reason: &'static str,
    },
    /// `window.open` / target=_blank. Suppressed; the app decides what to do (tabs arrive in Stage 4).
    NewWindowRequested {
        view: ViewId,
        url: String,
    },
    ProcessFailed {
        view: ViewId,
        kind: i32,
    },
    /// A page managed to post a web message although messaging is disabled (tripwire; never expected).
    WebMessageDropped {
        view: ViewId,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("WebView2: {0}")]
    WebView2(String),
    #[error("WebView2 runtime is too old for: {0}")]
    Unsupported(&'static str),
    #[error("no such view: {0}")]
    NoSuchView(ViewId),
    #[error("navigation blocked: {0}")]
    Blocked(&'static str),
}

#[cfg(windows)]
impl From<windows::core::Error> for EngineError {
    fn from(e: windows::core::Error) -> Self {
        Self::WebView2(e.message().to_string())
    }
}

#[cfg(windows)]
impl From<webview2_com::Error> for EngineError {
    fn from(e: webview2_com::Error) -> Self {
        Self::WebView2(format!("{e:?}"))
    }
}

pub type Result<T> = std::result::Result<T, EngineError>;
