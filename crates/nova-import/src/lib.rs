//! Import from other browsers (Stage 6, D-019): find installed browsers and their profiles, then read
//! bookmarks and history into the neutral types of `nova-data`, which writes them.
//!
//! Safety rules (SECURITY.md §4): source files are never modified. SQLite databases are copied to a private
//! temporary folder first (they are locked while the browser runs) and only the copy is opened. Passwords are
//! out of scope here (D-006: CSV only, Stage 7). The UI picks a source by its `id`; paths never come from the UI.

mod chromium;
mod firefox;
#[cfg(debug_assertions)]
pub mod sample;
pub mod sessions;
mod temp;

use std::path::{Path, PathBuf};

use nova_data::{bookmarks::ImportNode, history::ImportedPage};
use serde::Serialize;
use ts_rs::TS;

pub use sessions::OpenTab;
pub use temp::TempCopy;

/// Files larger than this are not read (a real bookmarks file is a few MB at most).
pub const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;
/// At most this many pages are read from a history (Chromium keeps 90 days; Firefox caps its own size).
pub const MAX_PAGES: usize = 500_000;
/// At most this many visits are read from a history.
pub const MAX_VISITS: usize = 3_000_000;
/// At most this many bookmarks and folders are read.
pub const MAX_BOOKMARK_NODES: usize = 200_000;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The browser holds the file so it cannot be copied; closing the browser helps.
    #[error("{0} is using its files")]
    Locked(String),
    #[error("unreadable {what}: {message}")]
    Format { what: &'static str, message: String },
    #[error(transparent)]
    Sqlite(#[from] nova_storage::rusqlite::Error),
}

impl ImportError {
    pub(crate) fn format(what: &'static str, message: impl ToString) -> Self {
        Self::Format { what, message: message.to_string() }
    }
}

pub type Result<T> = std::result::Result<T, ImportError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Brave,
    Opera,
    OperaGx,
    Firefox,
}

impl BrowserKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Opera => "Opera",
            Self::OperaGx => "Opera GX",
            Self::Firefox => "Firefox",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Opera => "opera",
            Self::OperaGx => "operagx",
            Self::Firefox => "firefox",
        }
    }
}

/// One profile of an installed browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SourceProfile {
    /// Stable key, e.g. `chrome:Default` or `firefox:Profiles/abc.default-release`.
    pub id: String,
    pub browser: BrowserKind,
    pub browser_name: String,
    /// The name the user sees in that browser ("Osoba 1", "default-release").
    pub profile_name: String,
    pub has_bookmarks: bool,
    pub has_history: bool,
    /// A session file with open tabs was found.
    pub has_tabs: bool,
    #[serde(skip)]
    #[ts(skip)]
    pub path: PathBuf,
}

/// What to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub bookmarks: bool,
    pub history: bool,
    pub tabs: bool,
}

impl Selection {
    pub const ALL: Self = Self { bookmarks: true, history: true, tabs: true };
}

/// Data read from one profile, ready for `nova_data::{bookmarks, history}::import`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportData {
    pub bookmarks: Vec<ImportNode>,
    pub history: Vec<ImportedPage>,
    /// Open tabs, in window and tab order (Stage 6b).
    pub tabs: Vec<OpenTab>,
    /// Parts that could not be read (the rest still imports), in Polish for the UI.
    pub warnings: Vec<String>,
}

impl ImportData {
    pub fn bookmark_count(&self) -> usize {
        fn count(n: &[ImportNode]) -> usize {
            n.iter()
                .map(|n| match n {
                    ImportNode::Folder { children, .. } => count(children),
                    ImportNode::Bookmark { .. } => 1,
                })
                .sum()
        }
        count(&self.bookmarks)
    }

    pub fn folder_count(&self) -> usize {
        fn count(n: &[ImportNode]) -> usize {
            n.iter()
                .map(|n| match n {
                    ImportNode::Folder { children, .. } => 1 + count(children),
                    ImportNode::Bookmark { .. } => 0,
                })
                .sum()
        }
        count(&self.bookmarks)
    }

    pub fn visit_count(&self) -> usize {
        self.history.iter().map(|p| p.visits.len()).sum()
    }
}

/// Browsers and profiles installed for the current Windows user.
pub fn detect() -> Vec<SourceProfile> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let (mut local, mut roaming) = (var("LOCALAPPDATA"), var("APPDATA"));
    // Debug builds only: the self-test points detection at sample profiles (`sample::write`).
    #[cfg(debug_assertions)]
    if let (Some(l), Some(r)) = (var("NOVA_IMPORT_LOCAL"), var("NOVA_IMPORT_ROAMING")) {
        (local, roaming) = (Some(l), Some(r));
    }
    match (local, roaming) {
        (Some(l), Some(r)) => detect_in(&l, &r),
        _ => vec![],
    }
}

/// `detect` with explicit `%LOCALAPPDATA%` and `%APPDATA%` (tests use sample folders).
pub fn detect_in(local: &Path, roaming: &Path) -> Vec<SourceProfile> {
    let mut out = vec![];
    for (kind, dir) in [
        (BrowserKind::Chrome, local.join(r"Google\Chrome\User Data")),
        (BrowserKind::Edge, local.join(r"Microsoft\Edge\User Data")),
        (BrowserKind::Brave, local.join(r"BraveSoftware\Brave-Browser\User Data")),
    ] {
        out.extend(chromium::profiles(kind, &dir));
    }
    for (kind, dir) in [
        (BrowserKind::Opera, roaming.join(r"Opera Software\Opera Stable")),
        (BrowserKind::OperaGx, roaming.join(r"Opera Software\Opera GX Stable")),
    ] {
        out.extend(chromium::opera_profile(kind, &dir));
    }
    out.extend(firefox::profiles(&roaming.join(r"Mozilla\Firefox")));
    out
}

/// Reads the selected data of a profile. A part that fails becomes a warning when the other part was read;
/// if everything selected fails, the first error is returned.
pub fn read(src: &SourceProfile, what: Selection) -> Result<ImportData> {
    let firefox = src.browser == BrowserKind::Firefox;
    let rest = Selection { tabs: false, ..what };
    let wants_rest = (rest.bookmarks && src.has_bookmarks) || (rest.history && src.has_history);
    let mut data = ImportData::default();
    let mut first_error = None;
    let mut rest_ok = false;
    if wants_rest {
        match if firefox { firefox::read(src, rest) } else { chromium::read(src, rest) } {
            Ok(d) => {
                data = d;
                rest_ok = true;
            }
            Err(e) => {
                data.warnings.push(describe(&e, src));
                first_error = Some(e);
            }
        }
    }
    let mut tabs_ok = false;
    if what.tabs && src.has_tabs {
        let file = if firefox { sessions::firefox_file(&src.path) } else { sessions::chromium_file(&src.path) };
        let r = match file {
            Some(f) if firefox => sessions::firefox_tabs(&f, &src.browser_name),
            Some(f) => sessions::chromium_tabs(&f, &src.browser_name),
            None => Ok(vec![]),
        };
        match r {
            Ok(t) => {
                data.tabs = t;
                tabs_ok = true;
            }
            Err(e) => {
                data.warnings.push(format!("Otwarte karty: {}", describe(&e, src)));
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) if !rest_ok && !tabs_ok => Err(e),
        _ => Ok(data),
    }
}

pub(crate) fn source(kind: BrowserKind, sub: &str, profile_name: String, path: PathBuf) -> SourceProfile {
    let (has_bookmarks, has_history, has_tabs) = match kind {
        BrowserKind::Firefox => {
            let p = path.join("places.sqlite").is_file();
            (p, p, sessions::firefox_file(&path).is_some())
        }
        _ => {
            (path.join("Bookmarks").is_file(), path.join("History").is_file(), sessions::chromium_file(&path).is_some())
        }
    };
    SourceProfile {
        id: format!("{}:{sub}", kind.key()),
        browser: kind,
        browser_name: kind.name().to_string(),
        profile_name,
        has_bookmarks,
        has_history,
        has_tabs,
        path,
    }
}

/// User-facing (Polish) description of a failure, for warnings.
pub fn describe(e: &ImportError, src: &SourceProfile) -> String {
    match e {
        ImportError::Locked(_) => {
            format!(
                "{} używa teraz tych plików. Zamknij przeglądarkę {} i spróbuj ponownie.",
                src.browser_name, src.browser_name
            )
        }
        ImportError::Format { what, .. } => format!("Nie udało się odczytać: {what} (nieznany lub uszkodzony format)."),
        ImportError::Sqlite(_) => {
            "Nie udało się odczytać bazy danych przeglądarki (nieznany lub uszkodzony format).".into()
        }
        ImportError::Io(e) => format!("Błąd odczytu pliku: {e}"),
    }
}
