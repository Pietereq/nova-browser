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
pub mod login;
#[cfg(windows)]
mod util;
pub use login::PageSecret;

#[cfg(windows)]
pub use host::{create_environment, DownloadAction, EngineHost, EnvironmentConfig, ExtensionInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    InProgress,
    Interrupted,
    Completed,
}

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

/// Preferred colour scheme reported to pages (`prefers-color-scheme`), per WebView2 profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorScheme {
    #[default]
    Auto,
    Light,
    Dark,
}

/// Browser shortcuts the app handles itself. Keys WebView2 already handles in pages (reload, back/forward,
/// find, zoom, print, DevTools) are not listed and keep their native behaviour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    NewTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    /// Ctrl+1..8 select that tab, Ctrl+9 the last one.
    SelectTab(u8),
    LastTab,
    FocusAddress,
    Bookmark,
    History,
    /// Ctrl+Alt+1..9 (left Alt only; AltGr types characters): switch to that workspace.
    Workspace(u8),
    /// Ctrl+Shift+A: search open tabs of all workspaces.
    SearchTabs,
    /// Ctrl+Shift+L: saved logins for this page (D-020).
    Passwords,
    /// Ctrl+K: the command palette (Stage 11).
    Palette,
    /// Ctrl+J: the downloads panel (Stage 11).
    Downloads,
    /// F9: reading mode (Stage 11).
    Reader,
    /// Ctrl+Shift+F: focus mode on/off (D-027).
    FocusMode,
}

/// Maps a key press to a shortcut. `vk` is a Windows virtual-key code. Pure, so it is unit-tested.
pub fn shortcut_for(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    const VK_TAB: u32 = 0x09;
    const VK_F6: u32 = 0x75;
    const VK_F9: u32 = 0x78;
    let key = char::from_u32(vk).filter(|c| c.is_ascii_alphanumeric());
    match (ctrl, shift, alt, vk, key) {
        (true, false, false, _, Some('T')) => Some(Shortcut::NewTab),
        (true, true, false, _, Some('T')) => Some(Shortcut::ReopenClosedTab),
        (true, false, false, _, Some('W')) => Some(Shortcut::CloseTab),
        (true, false, false, VK_TAB, _) => Some(Shortcut::NextTab),
        (true, true, false, VK_TAB, _) => Some(Shortcut::PreviousTab),
        (true, false, false, _, Some(c @ '1'..='8')) => Some(Shortcut::SelectTab(c as u8 - b'0')),
        (true, false, false, _, Some('9')) => Some(Shortcut::LastTab),
        (true, false, false, _, Some('L')) | (false, false, true, _, Some('D')) | (false, false, false, VK_F6, _) => {
            Some(Shortcut::FocusAddress)
        }
        (true, false, false, _, Some('D')) => Some(Shortcut::Bookmark),
        (true, false, false, _, Some('H')) => Some(Shortcut::History),
        (true, false, true, _, Some(c @ '1'..='9')) => Some(Shortcut::Workspace(c as u8 - b'0')),
        (true, true, false, _, Some('A')) => Some(Shortcut::SearchTabs),
        (true, true, false, _, Some('L')) => Some(Shortcut::Passwords),
        (true, true, false, _, Some('F')) => Some(Shortcut::FocusMode),
        (true, false, false, _, Some('K')) => Some(Shortcut::Palette),
        (true, false, false, _, Some('J')) => Some(Shortcut::Downloads),
        (false, false, false, VK_F9, _) => Some(Shortcut::Reader),
        _ => None,
    }
}

/// A key with modifiers, as the engine sees it (`vk` is a Windows virtual-key code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub vk: u32,
}

/// The user's changed shortcuts (D-028): each listed shortcut fires on its own chord (or never, for None) and no
/// longer on its default keys. Shortcuts not listed keep their defaults.
static KEYMAP: std::sync::RwLock<Vec<(Shortcut, Option<Chord>)>> = std::sync::RwLock::new(Vec::new());

pub fn set_keymap(overrides: Vec<(Shortcut, Option<Chord>)>) {
    *KEYMAP.write().unwrap_or_else(|e| e.into_inner()) = overrides;
}

/// The shortcut for a key press with the user's keymap applied.
pub fn active_shortcut(vk: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    resolve(&KEYMAP.read().unwrap_or_else(|e| e.into_inner()), vk, ctrl, shift, alt)
}

/// `shortcut_for` with `overrides` applied. Pure, so it is unit-tested.
pub fn resolve(
    overrides: &[(Shortcut, Option<Chord>)],
    vk: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<Shortcut> {
    let pressed = Chord { ctrl, shift, alt, vk };
    if let Some((s, _)) = overrides.iter().find(|(_, c)| *c == Some(pressed)) {
        return Some(*s);
    }
    shortcut_for(vk, ctrl, shift, alt).filter(|d| !overrides.iter().any(|(s, _)| s == d))
}

/// What a page request loads (from WebView2's resource context), for content blocking (D-021).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    /// The page's own top-level document. Passed once per top-level navigation start (redirects included)
    /// so the filter can reset per-page state; the answer is ignored and the document is never blocked.
    Document,
    /// A frame inside the page.
    Subdocument,
    Stylesheet,
    Image,
    Media,
    Font,
    Script,
    Xhr,
    WebSocket,
    Ping,
    Other,
}

impl ResourceKind {
    /// The request type name used by filter lists (Adblock Plus syntax).
    pub fn filter_type(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Subdocument => "subdocument",
            Self::Stylesheet => "stylesheet",
            Self::Image => "image",
            Self::Media => "media",
            Self::Font => "font",
            Self::Script => "script",
            Self::Xhr => "xmlhttprequest",
            Self::WebSocket => "websocket",
            Self::Ping => "ping",
            Self::Other => "other",
        }
    }
}

/// One request a page makes, offered to the request filter.
#[derive(Debug, Clone, Copy)]
pub struct RequestInfo<'a> {
    pub view: ViewId,
    /// The view's WebView2 profile name (`ProfileSpec::engine_name`).
    pub profile: &'a str,
    pub url: &'a str,
    /// Address of the page's top-level document.
    pub page_url: &'a str,
    pub kind: ResourceKind,
}

/// Decides on the UI thread whether a request is blocked (true). Must be fast: it runs for every request.
pub type RequestFilter = std::rc::Rc<dyn Fn(&RequestInfo) -> bool>;

/// Script run at the start of every document of a view, chosen per engine profile name (`None`: no script).
/// Used for page fixes that must run before the page's own scripts (D-029: YouTube ads).
pub type DocumentScript = std::rc::Rc<dyn Fn(&str) -> Option<String>>;

/// Time spent in the request handler (filter included), for measurements.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FilterStats {
    pub calls: u64,
    pub blocked: u64,
    pub total_us: f64,
    pub max_us: f64,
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
    /// The page started or stopped playing sound, or was muted / unmuted (D-029).
    AudioChanged {
        view: ViewId,
        playing: bool,
        muted: bool,
    },
    /// A navigation or external-protocol launch was refused by policy.
    NavigationBlocked {
        view: ViewId,
        url: String,
        reason: &'static str,
    },
    /// `window.open` / target=_blank. No popup window is created; the app opens a tab instead.
    NewWindowRequested {
        view: ViewId,
        url: String,
        user_initiated: bool,
    },
    /// The page's favicon changed. `png` is empty when the page has none.
    FaviconChanged {
        view: ViewId,
        png: Vec<u8>,
    },
    /// A browser shortcut was pressed while the page had keyboard focus (already marked handled).
    Shortcut {
        view: ViewId,
        shortcut: Shortcut,
    },
    ProcessFailed {
        view: ViewId,
        kind: i32,
    },
    /// A download began (Stage 11). `path` is where WebView2 saves it.
    DownloadStarted {
        view: ViewId,
        id: u64,
        url: String,
        path: String,
        mime: String,
        total: Option<u64>,
    },
    DownloadProgress {
        id: u64,
        received: u64,
        total: Option<u64>,
    },
    /// `reason` groups WebView2's interrupt reason ("paused", "canceled", "network", "blocked", …; "none").
    DownloadStateChanged {
        id: u64,
        state: DownloadState,
        reason: String,
        received: u64,
        path: String,
    },
    /// The page received keyboard focus (the user clicked or tabbed into it).
    Focused {
        view: ViewId,
    },
    /// The top-level document's DOM is ready (cosmetic filtering runs then).
    DomContentLoaded {
        view: ViewId,
    },
    /// The page called `window.close()` (extension popups close themselves this way).
    CloseRequested {
        view: ViewId,
    },
    /// A message on the web-message channel that is not a valid login report (logged and dropped).
    WebMessageDropped {
        view: ViewId,
    },
    /// The login-capture script saw a login form submitted in the top frame (D-020). `url` comes from
    /// WebView2, not from the page.
    LoginSubmitted {
        view: ViewId,
        url: String,
        username: String,
        password: PageSecret,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_table() {
        let k = |c: char| c as u32;
        assert_eq!(shortcut_for(k('T'), true, false, false), Some(Shortcut::NewTab));
        assert_eq!(shortcut_for(k('T'), true, true, false), Some(Shortcut::ReopenClosedTab));
        assert_eq!(shortcut_for(k('W'), true, false, false), Some(Shortcut::CloseTab));
        assert_eq!(shortcut_for(0x09, true, false, false), Some(Shortcut::NextTab));
        assert_eq!(shortcut_for(0x09, true, true, false), Some(Shortcut::PreviousTab));
        assert_eq!(shortcut_for(k('1'), true, false, false), Some(Shortcut::SelectTab(1)));
        assert_eq!(shortcut_for(k('8'), true, false, false), Some(Shortcut::SelectTab(8)));
        assert_eq!(shortcut_for(k('9'), true, false, false), Some(Shortcut::LastTab));
        assert_eq!(shortcut_for(k('L'), true, false, false), Some(Shortcut::FocusAddress));
        assert_eq!(shortcut_for(k('D'), false, false, true), Some(Shortcut::FocusAddress));
        assert_eq!(shortcut_for(0x75, false, false, false), Some(Shortcut::FocusAddress));
        assert_eq!(shortcut_for(k('D'), true, false, false), Some(Shortcut::Bookmark));
        assert_eq!(shortcut_for(k('H'), true, false, false), Some(Shortcut::History));
        assert_eq!(shortcut_for(k('1'), true, false, true), Some(Shortcut::Workspace(1)));
        assert_eq!(shortcut_for(k('9'), true, false, true), Some(Shortcut::Workspace(9)));
        assert_eq!(shortcut_for(k('0'), true, false, true), None);
        assert_eq!(shortcut_for(k('A'), true, true, false), Some(Shortcut::SearchTabs));
        assert_eq!(shortcut_for(k('L'), true, true, false), Some(Shortcut::Passwords));
        assert_eq!(shortcut_for(k('K'), true, false, false), Some(Shortcut::Palette));
        assert_eq!(shortcut_for(k('J'), true, false, false), Some(Shortcut::Downloads));
        assert_eq!(shortcut_for(0x78, false, false, false), Some(Shortcut::Reader));
        assert_eq!(shortcut_for('F' as u32, true, true, false), Some(Shortcut::FocusMode));
        assert_eq!(shortcut_for('F' as u32, true, false, false), None, "Ctrl+F stays the page's find");
        // Left to WebView2 / the page.
        assert_eq!(shortcut_for(k('R'), true, false, false), None);
        assert_eq!(shortcut_for(k('F'), true, false, false), None);
        assert_eq!(shortcut_for(k('T'), false, false, false), None);
        assert_eq!(shortcut_for(k('W'), true, false, true), None);
    }

    #[test]
    fn user_keymap_moves_and_turns_off_shortcuts() {
        let k = |c: char| c as u32;
        let e = Chord { ctrl: true, shift: false, alt: false, vk: k('E') };
        let map = vec![(Shortcut::FocusAddress, Some(e)), (Shortcut::Reader, None)];
        assert_eq!(resolve(&map, k('E'), true, false, false), Some(Shortcut::FocusAddress));
        assert_eq!(resolve(&map, k('L'), true, false, false), None, "old default is gone");
        assert_eq!(resolve(&map, 0x75, false, false, false), None, "all its defaults are gone");
        assert_eq!(resolve(&map, 0x78, false, false, false), None, "turned off");
        assert_eq!(resolve(&map, k('T'), true, false, false), Some(Shortcut::NewTab), "others unchanged");
        assert_eq!(resolve(&[], k('T'), true, false, false), Some(Shortcut::NewTab));
    }
}
