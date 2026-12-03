use std::path::{Path, PathBuf};

/// Where NOVA keeps its data. Everything lives under one root (default `%LOCALAPPDATA%\dev.novabrowser.app`).
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    pub app_db: PathBuf,
    pub logs: PathBuf,
    /// WebView2 user data folder (shared environment; profiles are subfolders managed by WebView2).
    pub webview2: PathBuf,
    /// Per-profile data written by NOVA itself: `Profiles/<uuid>/nova.db` (history, bookmarks).
    pub profiles: PathBuf,
}

impl AppPaths {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            app_db: root.join("app.db"),
            logs: root.join("Logs"),
            webview2: root.join("WebView2"),
            profiles: root.join("Profiles"),
        }
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.root)?;
        std::fs::create_dir_all(&self.logs)?;
        std::fs::create_dir_all(&self.webview2)?;
        Ok(())
    }
}
