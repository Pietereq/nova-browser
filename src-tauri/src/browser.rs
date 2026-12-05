//! Browser window logic: the tab model (`nova-tabs`) ↔ engine views ↔ UI.
//!
//! [`BrowserState`] turns engine events and user commands into [`Effect`]s without touching the engine, so the
//! rules are unit-tested. [`run_effects`] executes them on the UI thread: it reconciles engine views with the
//! tab plan, writes history, and sends the tab list to the UI.
//!
//! Workspaces (D-017): the window shows one workspace; every workspace has exactly one profile, and new tabs
//! get the profile of their workspace (links: of their opener, which is the same).
//!
//! Split view (D-018): a pair of tabs is shown side by side; [`pane_rect`] is the one place that turns the content
//! rectangle into the two page rectangles (the UI draws the divider and the focus ring from the snapshot's `panes`).

use std::collections::HashMap;

use base64::Engine as _;
use nova_data::workspaces::Workspace;
use nova_engine::{EngineEvent, EngineHost, HistoryAction, Shortcut, ViewId};
use nova_tabs::{GroupId, Op, Pane, Placement, TabId, TabStrip, WorkspaceId};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;
use uuid::Uuid;

use crate::core::{AppCore, CssRect};

/// Default number of live engine views: the active tab plus recently used ones (D-015). Others are discarded and
/// reload when activated. The user setting `performance.liveTabs` changes it (D-025).
pub const MAX_LIVE_VIEWS: usize = 4;

static LIVE_BUDGET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MAX_LIVE_VIEWS);

/// Live views kept now (the performance setting, D-025); at least 2 (a split shows two pages).
pub fn live_budget() -> usize {
    LIVE_BUDGET.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_live_budget(n: usize) {
    LIVE_BUDGET.store(n.max(2), std::sync::atomic::Ordering::Relaxed);
}

/// Seconds a loaded tab stays in the background before it is put to sleep; 0 = never (D-025).
static SLEEP_AFTER_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(300);

pub fn set_sleep_after_secs(secs: u64) {
    SLEEP_AFTER_SECS.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// The engine shortcut of a remappable command id (`nova_data::keys::DEFAULTS`).
pub fn shortcut_of(id: &str) -> Option<Shortcut> {
    Some(match id {
        "newTab" => Shortcut::NewTab,
        "closeTab" => Shortcut::CloseTab,
        "reopenClosedTab" => Shortcut::ReopenClosedTab,
        "nextTab" => Shortcut::NextTab,
        "previousTab" => Shortcut::PreviousTab,
        "focusAddress" => Shortcut::FocusAddress,
        "bookmark" => Shortcut::Bookmark,
        "history" => Shortcut::History,
        "searchTabs" => Shortcut::SearchTabs,
        "passwords" => Shortcut::Passwords,
        "palette" => Shortcut::Palette,
        "downloads" => Shortcut::Downloads,
        "reader" => Shortcut::Reader,
        "focusMode" => Shortcut::FocusMode,
        _ => return None,
    })
}

/// Hands the user's changed shortcuts to the engine, which takes them while a page has focus (D-028).
pub fn apply_keys(keys: &nova_data::keys::KeyBindings) {
    let map = keys
        .overrides()
        .into_iter()
        .filter_map(|(id, chord)| {
            let chord = chord.map(|c| nova_engine::Chord { ctrl: c.ctrl, shift: c.shift, alt: c.alt, vk: c.vk() });
            Some((shortcut_of(id)?, chord))
        })
        .collect();
    nova_engine::set_keymap(map);
}

/// Applies the performance settings (live-tab budget, background sleep).
pub fn apply_performance(p: &nova_data::settings::PerformanceSettings) {
    set_live_budget(p.live_tabs as usize);
    set_sleep_after_secs(u64::from(p.sleep_after_minutes) * 60);
}

/// Background sleep: every few seconds, hidden views past the setting are suspended on the UI thread.
pub fn start_sleep_timer(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || loop {
        let secs = SLEEP_AFTER_SECS.load(std::sync::atomic::Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_secs(if secs > 0 && secs < 60 { 2 } else { 15 }));
        let secs = SLEEP_AFTER_SECS.load(std::sync::atomic::Ordering::Relaxed);
        if secs == 0 {
            continue;
        }
        let _ = app.run_on_main_thread(move || {
            crate::bridge::with_host_on_main(|h| h.suspend_hidden(std::time::Duration::from_secs(secs)));
        });
    });
}

/// Space between the two pages of a split (CSS px); the UI draws the divider in it.
pub const SPLIT_GAP: f64 = 8.0;
/// Margin around each page of a split (CSS px) where the UI draws the focus ring.
pub const PANE_INSET: f64 = 2.0;

/// Rectangle of a page inside the content area (CSS px). `Full` is the content area itself.
pub fn pane_rect(content: CssRect, pane: Pane) -> CssRect {
    let half = |ratio: u16, right: bool| {
        let avail = (content.width - SPLIT_GAP).max(0.0);
        let left_w = (avail * f64::from(ratio) / 1000.0).round();
        let (x, w) = if right { (content.x + left_w + SPLIT_GAP, avail - left_w) } else { (content.x, left_w) };
        CssRect {
            x: x + PANE_INSET,
            y: content.y + PANE_INSET,
            width: (w - 2.0 * PANE_INSET).max(0.0),
            height: (content.height - 2.0 * PANE_INSET).max(0.0),
        }
    };
    match pane {
        Pane::Full => content,
        Pane::Left(r) => half(r, false),
        Pane::Right(r) => half(r, true),
    }
}

pub const TABS_EVENT: &str = "browser://tabs";
pub const BROWSER_EVENT: &str = "browser://event";

/// Per-tab state that only exists while the tab has a live view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Runtime {
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    crashed: bool,
    /// Completed top-level navigations of the current view (benchmarks wait on this).
    loads: u32,
    /// The page plays sound / is muted (D-029).
    audible: bool,
    muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TabInfo {
    #[ts(type = "number")]
    pub id: TabId,
    pub workspace_id: Uuid,
    pub profile_id: Uuid,
    pub group_id: Option<Uuid>,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
    /// Has a live engine view (false: restored or discarded, loads when activated).
    pub live: bool,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub crashed: bool,
    /// Playing sound right now, and muted (D-029).
    pub audible: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GroupInfo {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub color: String,
    pub collapsed: bool,
}

/// A pair of tabs shown side by side (D-018).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SplitInfo {
    #[ts(type = "number")]
    pub left: TabId,
    #[ts(type = "number")]
    pub right: TabId,
    /// Width of the left page, per mille.
    pub ratio: u16,
}

/// Where a page of the shown split is drawn (CSS px), for the divider and the focus ring.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PaneInfo {
    #[ts(type = "number")]
    pub tab: TabId,
    pub rect: CssRect,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserSnapshot {
    /// Tabs of every workspace, in window order (the UI lists the current workspace's, tab search uses all).
    pub tabs: Vec<TabInfo>,
    /// Active tab of the current workspace.
    #[ts(type = "number | null")]
    pub active_id: Option<TabId>,
    pub current_workspace: Uuid,
    pub workspaces: Vec<Workspace>,
    pub groups: Vec<GroupInfo>,
    pub can_reopen: bool,
    /// The active tab's page is bookmarked in its profile.
    pub active_bookmarked: bool,
    /// Splits of every workspace.
    pub splits: Vec<SplitInfo>,
    /// Pages of the shown split (empty when a single page is shown).
    pub panes: Vec<PaneInfo>,
}

/// What the UI must do in response to a shortcut pressed inside a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiAction {
    FocusAddress,
    Bookmark,
    History,
    SearchTabs,
    Passwords,
    Palette,
    Downloads,
    Reader,
    FocusMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum BrowserEvent {
    /// A navigation or external-protocol launch was refused by policy.
    Blocked {
        #[ts(type = "number")]
        tab: TabId,
        reason: String,
    },
    /// The engine could not create the page view; the tab was reset to blank.
    CreateFailed {
        #[ts(type = "number")]
        tab: TabId,
    },
    Ui {
        action: UiAction,
    },
}

/// Tab shortcuts the UI forwards when they are pressed while the UI (not a page) has focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
// Names mirror `nova_engine::Shortcut` and the UI key bindings on purpose.
#[allow(clippy::enum_variant_names)]
pub enum TabShortcut {
    NewTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    SelectTab { number: u8 },
    LastTab,
    SelectWorkspace { number: u8 },
}

impl From<TabShortcut> for Shortcut {
    fn from(s: TabShortcut) -> Self {
        match s {
            TabShortcut::NewTab => Shortcut::NewTab,
            TabShortcut::CloseTab => Shortcut::CloseTab,
            TabShortcut::ReopenClosedTab => Shortcut::ReopenClosedTab,
            TabShortcut::NextTab => Shortcut::NextTab,
            TabShortcut::PreviousTab => Shortcut::PreviousTab,
            TabShortcut::SelectTab { number } => Shortcut::SelectTab(number),
            TabShortcut::LastTab => Shortcut::LastTab,
            TabShortcut::SelectWorkspace { number } => Shortcut::Workspace(number),
        }
    }
}

/// Work produced by state changes, executed on the UI thread by [`run_effects`].
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Reconcile engine views with the tab plan, then publish the tab list.
    Sync,
    /// Only publish the tab list (metadata changed).
    Publish,
    Navigate {
        view: ViewId,
        url: String,
    },
    History {
        view: ViewId,
        action: HistoryAction,
    },
    RecordVisit {
        profile: Uuid,
        url: String,
        title: String,
    },
    UpdateTitle {
        profile: Uuid,
        url: String,
        title: String,
    },
    Emit(BrowserEvent),
    /// Keyboard focus to the UI webview (address bar, panels).
    FocusUi,
    /// Keyboard focus to the active page (tab switched from inside a page).
    FocusPage,
}

/// Why a workspace operation was refused (mapped to a user message by the command layer).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NoSuchTab,
    NoSuchWorkspace,
    NoSuchGroup,
    LastWorkspace,
    /// Pinned tab, tab already in a split, or a tab of another workspace.
    NotSplittable,
}

pub struct BrowserState {
    pub strip: TabStrip,
    /// Workspaces in switcher order (kept in sync with `app.db` by `AppCore`).
    pub workspaces: Vec<Workspace>,
    runtime: HashMap<TabId, Runtime>,
    /// Content rectangle reported by the UI; no views are shown before the first one.
    pub content: Option<CssRect>,
    /// An overlay covers the page: every view is hidden (D-014).
    pub overlay: bool,
}

fn favicon_data_url(png: &[u8]) -> Option<String> {
    (!png.is_empty())
        .then(|| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

impl BrowserState {
    pub fn new(strip: TabStrip, workspaces: Vec<Workspace>) -> Self {
        Self { strip, workspaces, runtime: HashMap::new(), content: None, overlay: false }
    }

    /// Completed navigations of a tab (0 until its first page has loaded).
    pub fn loads_of(&self, tab: TabId) -> u32 {
        self.runtime.get(&tab).map_or(0, |r| r.loads)
    }

    /// Is the active tab's page still loading?
    pub fn active_loading(&self) -> bool {
        self.strip.active().and_then(|id| self.runtime.get(&id)).is_some_and(|r| r.loading)
    }

    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    /// Profile of the current workspace (new tabs use it).
    pub fn current_profile(&self) -> Option<Uuid> {
        self.workspace(self.strip.current()).map(|w| w.profile_id)
    }

    pub fn snapshot(&self) -> BrowserSnapshot {
        let tabs = self
            .strip
            .tabs()
            .iter()
            .map(|t| {
                let rt = if t.view.is_some() {
                    self.runtime.get(&t.id).copied().unwrap_or_default()
                } else {
                    Runtime::default()
                };
                TabInfo {
                    id: t.id,
                    workspace_id: t.workspace,
                    profile_id: t.profile,
                    group_id: t.group,
                    url: t.url.clone(),
                    title: t.title.clone(),
                    favicon: t.favicon.clone(),
                    pinned: t.pinned,
                    live: t.view.is_some(),
                    loading: rt.loading,
                    can_go_back: rt.can_go_back,
                    can_go_forward: rt.can_go_forward,
                    crashed: rt.crashed,
                    audible: rt.audible,
                    muted: rt.muted,
                }
            })
            .collect();
        let groups = self
            .strip
            .groups()
            .iter()
            .map(|g| GroupInfo {
                id: g.id,
                workspace_id: g.workspace,
                name: g.name.clone(),
                color: g.color.clone(),
                collapsed: g.collapsed,
            })
            .collect();
        let splits =
            self.strip.splits().iter().map(|s| SplitInfo { left: s.left, right: s.right, ratio: s.ratio }).collect();
        let shown = self.strip.shown_tabs();
        let panes = match self.content {
            Some(c) if shown.len() == 2 => {
                shown.iter().map(|t| PaneInfo { tab: *t, rect: pane_rect(c, self.strip.pane(*t)) }).collect()
            }
            _ => vec![],
        };
        BrowserSnapshot {
            tabs,
            active_id: self.strip.active(),
            current_workspace: self.strip.current(),
            workspaces: self.workspaces.clone(),
            groups,
            can_reopen: self.strip.can_reopen(),
            active_bookmarked: false,
            splits,
            panes,
        }
    }

    /// Where a tab's page goes (CSS px), given the content area.
    pub fn rect_for(&self, tab: TabId, content: CssRect) -> CssRect {
        pane_rect(content, self.strip.pane(tab))
    }

    // ---- split view (D-018) ----

    /// Pairs `left` with `right`, or with a new blank tab (address bar focused). The right tab gets the focus.
    pub fn create_split(&mut self, left: TabId, right: Option<TabId>) -> Result<(TabId, Vec<Effect>), Refused> {
        if self.strip.get(left).is_none() || right.is_some_and(|r| self.strip.get(r).is_none()) {
            return Err(Refused::NoSuchTab);
        }
        let r = self.strip.create_split(left, right).ok_or(Refused::NotSplittable)?;
        let mut fx = vec![Effect::Sync];
        if right.is_none() {
            fx.push(Effect::Emit(BrowserEvent::Ui { action: UiAction::FocusAddress }));
            fx.push(Effect::FocusUi);
        }
        Ok((r, fx))
    }

    pub fn end_split(&mut self, tab: TabId) -> Vec<Effect> {
        if self.strip.end_split(tab) {
            vec![Effect::Sync]
        } else {
            vec![]
        }
    }

    pub fn set_split_ratio(&mut self, tab: TabId, ratio: u16) -> Vec<Effect> {
        if self.strip.set_split_ratio(tab, ratio) {
            vec![Effect::Sync]
        } else {
            vec![]
        }
    }

    /// Opens a tab in the current workspace (or next to `opener`, in its workspace). `url` empty = blank tab
    /// (address bar focused by the UI).
    pub fn open(&mut self, url: &str, opener: Option<TabId>, background: bool) -> (Option<TabId>, Vec<Effect>) {
        let profile = match opener.and_then(|o| self.strip.get(o)) {
            Some(o) => Some(o.profile),
            None => self.current_profile(),
        };
        let Some(profile) = profile else { return (None, vec![]) };
        let placement = match opener.filter(|o| self.strip.get(*o).is_some()) {
            Some(o) => Placement::AfterOpener(o),
            None => Placement::End,
        };
        let id = self.strip.open(profile, url, placement, !background);
        let mut fx = vec![Effect::Sync];
        if url.is_empty() && !background {
            fx.push(Effect::Emit(BrowserEvent::Ui { action: UiAction::FocusAddress }));
            fx.push(Effect::FocusUi);
        }
        (Some(id), fx)
    }

    /// Loads `url` (already resolved and checked) in a tab.
    pub fn navigate(&mut self, tab: TabId, url: &str) -> Vec<Effect> {
        let Some(t) = self.strip.get_mut(tab) else { return vec![] };
        match t.view {
            Some(view) => {
                self.runtime.entry(tab).or_default().loading = true;
                vec![Effect::Navigate { view, url: url.to_string() }, Effect::Publish]
            }
            None => {
                t.url = url.to_string();
                t.title.clear();
                t.favicon = None;
                vec![Effect::Sync]
            }
        }
    }

    pub fn history(&mut self, tab: TabId, action: HistoryAction) -> Vec<Effect> {
        match self.strip.get(tab) {
            Some(t) => match t.view {
                Some(view) => vec![Effect::History { view, action }],
                // A discarded tab reloads by getting a view again.
                None if action == HistoryAction::Reload => vec![Effect::Sync],
                None => vec![],
            },
            None => vec![],
        }
    }

    /// Activates a tab (a tab of another workspace switches to it: tab search).
    pub fn activate(&mut self, tab: TabId) -> Vec<Effect> {
        if self.strip.activate(tab) {
            vec![Effect::Sync]
        } else {
            vec![]
        }
    }

    /// The current workspace always shows a tab: when it has none left, a blank one opens.
    fn ensure_current_has_tab(&mut self, fx: &mut Vec<Effect>) {
        if self.strip.visible().is_empty() {
            fx.extend(self.open("", None, false).1);
        }
    }

    /// Closes a tab. The current workspace always keeps one tab: closing the last opens a blank one.
    pub fn close(&mut self, tab: TabId) -> Vec<Effect> {
        if self.strip.get(tab).is_none() {
            return vec![];
        }
        self.strip.close(tab);
        self.runtime.remove(&tab);
        let mut fx = vec![Effect::Sync];
        self.ensure_current_has_tab(&mut fx);
        fx
    }

    /// Moves a tab inside its workspace, optionally into a group.
    pub fn move_tab(&mut self, tab: TabId, index: usize, group: Option<GroupId>) -> Vec<Effect> {
        if self.strip.move_to(tab, index, group) {
            vec![Effect::Publish]
        } else {
            vec![]
        }
    }

    // ---- workspaces ----

    pub fn switch_workspace(&mut self, ws: WorkspaceId) -> Result<Vec<Effect>, Refused> {
        if self.workspace(ws).is_none() {
            return Err(Refused::NoSuchWorkspace);
        }
        let mut fx = vec![Effect::Sync];
        self.strip.switch_workspace(ws);
        self.ensure_current_has_tab(&mut fx);
        Ok(fx)
    }

    /// Moves a tab to another workspace. Same profile: the page moves as it is. Another profile: the page is
    /// opened again in the target workspace (its cookies and logins stay behind) and the tab closes here.
    /// Returns the effects and whether the page was reopened.
    pub fn move_to_workspace(&mut self, tab: TabId, ws: WorkspaceId) -> Result<(Vec<Effect>, bool), Refused> {
        let target = self.workspace(ws).map(|w| w.profile_id).ok_or(Refused::NoSuchWorkspace)?;
        let t = self.strip.get(tab).cloned().ok_or(Refused::NoSuchTab)?;
        if t.workspace == ws {
            return Ok((vec![], false));
        }
        let reopened = t.profile != target;
        if reopened {
            self.strip.reopen_in(tab, ws, target);
            self.runtime.remove(&tab);
        } else {
            self.strip.move_to_workspace(tab, ws);
        }
        let mut fx = vec![Effect::Sync];
        self.ensure_current_has_tab(&mut fx);
        Ok((fx, reopened))
    }

    /// Removes a workspace from the window (the caller deletes it from the database). The current one is left
    /// first for its neighbour in the switcher.
    pub fn remove_workspace(&mut self, ws: WorkspaceId) -> Result<Vec<Effect>, Refused> {
        let i = self.workspaces.iter().position(|w| w.id == ws).ok_or(Refused::NoSuchWorkspace)?;
        if self.workspaces.len() <= 1 {
            return Err(Refused::LastWorkspace);
        }
        let mut fx = vec![];
        if self.strip.current() == ws {
            let next = self.workspaces.get(i + 1).or_else(|| self.workspaces.get(i.wrapping_sub(1))).map(|w| w.id);
            if let Some(n) = next {
                fx = self.switch_workspace(n)?;
            }
        }
        let gone: Vec<TabId> = self.strip.workspace_tabs(ws).iter().map(|t| t.id).collect();
        for t in gone {
            self.runtime.remove(&t);
        }
        self.strip.remove_workspace(ws);
        self.workspaces.remove(i);
        fx.push(Effect::Sync);
        Ok(fx)
    }

    // ---- groups ----

    pub fn create_group(&mut self, tabs: &[TabId], name: &str, color: &str) -> Result<(GroupId, Vec<Effect>), Refused> {
        let id = self.strip.create_group(tabs, name, color).ok_or(Refused::NoSuchTab)?;
        Ok((id, vec![Effect::Publish]))
    }

    pub fn update_group(
        &mut self,
        id: GroupId,
        name: Option<&str>,
        color: Option<&str>,
        collapsed: Option<bool>,
    ) -> Result<Vec<Effect>, Refused> {
        if self.strip.update_group(id, name, color, collapsed) {
            // Collapsing may move activation out of the group.
            Ok(vec![Effect::Sync])
        } else {
            Err(Refused::NoSuchGroup)
        }
    }

    pub fn set_tab_group(&mut self, tab: TabId, group: Option<GroupId>) -> Result<Vec<Effect>, Refused> {
        if self.strip.set_tab_group(tab, group) {
            Ok(vec![Effect::Publish])
        } else {
            Err(Refused::NoSuchGroup)
        }
    }

    pub fn ungroup(&mut self, id: GroupId) -> Result<Vec<Effect>, Refused> {
        if self.strip.ungroup(id) {
            Ok(vec![Effect::Publish])
        } else {
            Err(Refused::NoSuchGroup)
        }
    }

    pub fn close_group(&mut self, id: GroupId) -> Result<Vec<Effect>, Refused> {
        let members: Vec<TabId> = self.strip.tabs().iter().filter(|t| t.group == Some(id)).map(|t| t.id).collect();
        if members.is_empty() {
            return Err(Refused::NoSuchGroup);
        }
        self.strip.close_group(id);
        for m in members {
            self.runtime.remove(&m);
        }
        let mut fx = vec![Effect::Sync];
        self.ensure_current_has_tab(&mut fx);
        Ok(fx)
    }

    /// "Zacznij od pustej" after a crash: closes every tab of every workspace (they can be reopened from the
    /// closed-tab stack) and leaves one blank tab in the current workspace.
    pub fn start_fresh(&mut self) -> Vec<Effect> {
        let all: Vec<TabId> = self.strip.tabs().iter().map(|t| t.id).collect();
        for t in all {
            self.strip.close(t);
        }
        self.runtime.clear();
        let mut fx = vec![Effect::Sync];
        self.ensure_current_has_tab(&mut fx);
        fx
    }

    /// Handles a shortcut. `from_page`: pressed while a page had focus (focus follows the new active tab).
    pub fn shortcut(&mut self, s: Shortcut, from_page: bool) -> Vec<Effect> {
        let switched = |fx: Option<TabId>| -> Vec<Effect> {
            match (fx, from_page) {
                (Some(_), true) => vec![Effect::Sync, Effect::FocusPage],
                (Some(_), false) => vec![Effect::Sync],
                (None, _) => vec![],
            }
        };
        let ui = |action| vec![Effect::Emit(BrowserEvent::Ui { action }), Effect::FocusUi];
        match s {
            Shortcut::NewTab => self.open("", None, false).1,
            Shortcut::CloseTab => match self.strip.active() {
                Some(t) => {
                    let mut fx = self.close(t);
                    if from_page && self.strip.active_tab().is_some_and(|t| !t.url.is_empty()) {
                        fx.push(Effect::FocusPage);
                    }
                    fx
                }
                None => vec![],
            },
            Shortcut::ReopenClosedTab => switched(self.strip.reopen_closed()),
            Shortcut::NextTab => switched(self.strip.cycle(true)),
            Shortcut::PreviousTab => switched(self.strip.cycle(false)),
            Shortcut::SelectTab(n) => switched(self.strip.select_number(n as usize)),
            Shortcut::LastTab => switched(self.strip.select_last()),
            Shortcut::Workspace(n) => {
                let Some(ws) = (n as usize).checked_sub(1).and_then(|i| self.workspaces.get(i)).map(|w| w.id) else {
                    return vec![];
                };
                if ws == self.strip.current() {
                    return vec![];
                }
                let mut fx = self.switch_workspace(ws).unwrap_or_default();
                let blank = self.strip.active_tab().is_none_or(|t| t.url.is_empty());
                if from_page && !blank {
                    fx.push(Effect::FocusPage);
                }
                fx
            }
            Shortcut::FocusAddress => ui(UiAction::FocusAddress),
            Shortcut::Bookmark => ui(UiAction::Bookmark),
            Shortcut::History => ui(UiAction::History),
            Shortcut::SearchTabs => ui(UiAction::SearchTabs),
            Shortcut::Passwords => ui(UiAction::Passwords),
            Shortcut::Palette => ui(UiAction::Palette),
            Shortcut::Downloads => ui(UiAction::Downloads),
            Shortcut::Reader => ui(UiAction::Reader),
            Shortcut::FocusMode => ui(UiAction::FocusMode),
        }
    }

    /// Applies an engine event to the model.
    pub fn on_engine_event(&mut self, ev: &EngineEvent) -> Vec<Effect> {
        if let EngineEvent::WebMessageDropped { .. }
        | EngineEvent::LoginSubmitted { .. }
        | EngineEvent::DomContentLoaded { .. }
        | EngineEvent::CloseRequested { .. }
        | EngineEvent::DownloadStarted { .. }
        | EngineEvent::DownloadProgress { .. }
        | EngineEvent::DownloadStateChanged { .. } = ev
        {
            return vec![]; // logged by the engine / handled by the vault (crate::vault)
        }
        let view = match ev {
            EngineEvent::Ready { view }
            | EngineEvent::CreateFailed { view, .. }
            | EngineEvent::NavigationStarting { view, .. }
            | EngineEvent::NavigationCompleted { view, .. }
            | EngineEvent::HistoryChanged { view, .. }
            | EngineEvent::SourceChanged { view, .. }
            | EngineEvent::TitleChanged { view, .. }
            | EngineEvent::AudioChanged { view, .. }
            | EngineEvent::NavigationBlocked { view, .. }
            | EngineEvent::NewWindowRequested { view, .. }
            | EngineEvent::FaviconChanged { view, .. }
            | EngineEvent::Shortcut { view, .. }
            | EngineEvent::ProcessFailed { view, .. }
            | EngineEvent::Focused { view }
            | EngineEvent::WebMessageDropped { view }
            | EngineEvent::LoginSubmitted { view, .. }
            | EngineEvent::DomContentLoaded { view }
            | EngineEvent::CloseRequested { view } => *view,
            EngineEvent::DownloadStarted { .. }
            | EngineEvent::DownloadProgress { .. }
            | EngineEvent::DownloadStateChanged { .. } => return vec![], // crate::downloads
        };
        let Some(tab) = self.strip.tab_for_view(view).map(|t| (t.id, t.profile)) else { return vec![] };
        let (id, profile) = tab;
        let rt = self.runtime.entry(id).or_default();
        match ev {
            EngineEvent::Ready { .. } => vec![],
            EngineEvent::CreateFailed { .. } => {
                self.strip.detach_view(view);
                if let Some(t) = self.strip.get_mut(id) {
                    t.url.clear(); // do not retry forever; the user can type the address again
                }
                vec![Effect::Emit(BrowserEvent::CreateFailed { tab: id }), Effect::Sync]
            }
            EngineEvent::NavigationStarting { .. } => {
                rt.loading = true;
                rt.crashed = false;
                vec![Effect::Publish]
            }
            EngineEvent::NavigationCompleted { success, .. } => {
                rt.loading = false;
                rt.loads = rt.loads.wrapping_add(1);
                let t = self.strip.get(id).expect("tab exists");
                if *success {
                    vec![Effect::RecordVisit { profile, url: t.url.clone(), title: t.title.clone() }, Effect::Publish]
                } else {
                    vec![Effect::Publish]
                }
            }
            EngineEvent::HistoryChanged { can_go_back, can_go_forward, .. } => {
                rt.can_go_back = *can_go_back;
                rt.can_go_forward = *can_go_forward;
                vec![Effect::Publish]
            }
            EngineEvent::SourceChanged { url, .. } => {
                if let Some(t) = self.strip.get_mut(id) {
                    t.url = url.clone();
                }
                vec![Effect::Publish]
            }
            EngineEvent::TitleChanged { title, .. } => {
                let t = self.strip.get_mut(id).expect("tab exists");
                t.title = title.clone();
                vec![Effect::UpdateTitle { profile, url: t.url.clone(), title: title.clone() }, Effect::Publish]
            }
            EngineEvent::AudioChanged { playing, muted, .. } => {
                if (rt.audible, rt.muted) == (*playing, *muted) {
                    return vec![];
                }
                rt.audible = *playing;
                rt.muted = *muted;
                vec![Effect::Publish]
            }
            EngineEvent::FaviconChanged { png, .. } => {
                if let Some(t) = self.strip.get_mut(id) {
                    t.favicon = favicon_data_url(png);
                }
                vec![Effect::Publish]
            }
            EngineEvent::NavigationBlocked { reason, .. } => {
                vec![Effect::Emit(BrowserEvent::Blocked { tab: id, reason: (*reason).to_string() })]
            }
            EngineEvent::NewWindowRequested { url, user_initiated, .. } => {
                // A link or window.open becomes a tab next to its opener, in the opener's workspace and profile
                // (logins never cross profiles). Pages cannot steal focus without a user gesture: those open behind.
                if nova_security::check_navigation(url) != nova_security::NavigationDecision::Allow {
                    return vec![Effect::Emit(BrowserEvent::Blocked { tab: id, reason: "new-window".into() })];
                }
                self.open(url, Some(id), !*user_initiated).1
            }
            EngineEvent::Shortcut { shortcut, .. } => self.shortcut(*shortcut, true),
            EngineEvent::ProcessFailed { .. } => {
                rt.loading = false;
                rt.crashed = true;
                vec![Effect::Publish]
            }
            // Clicking into the other page of the shown split makes it the active (focused) tab.
            EngineEvent::Focused { .. } => {
                if self.strip.focus(id) {
                    vec![Effect::Publish]
                } else {
                    vec![]
                }
            }
            EngineEvent::WebMessageDropped { .. }
            | EngineEvent::LoginSubmitted { .. }
            | EngineEvent::DomContentLoaded { .. }
            | EngineEvent::CloseRequested { .. }
            | EngineEvent::DownloadStarted { .. }
            | EngineEvent::DownloadProgress { .. }
            | EngineEvent::DownloadStateChanged { .. } => vec![],
        }
    }
}

/// Whether executing `fx` needs the engine (run via `bridge::call`) or only the app.
fn needs_publish(fx: &[Effect]) -> bool {
    fx.iter().any(|e| matches!(e, Effect::Sync | Effect::Publish))
}

/// Executes effects on the UI thread. `host` is the engine of the main window.
pub fn run_effects(app: &AppHandle, host: &EngineHost, fx: Vec<Effect>) {
    if fx.is_empty() {
        return;
    }
    let core = app.state::<AppCore>();
    if fx.contains(&Effect::Sync) {
        sync(app, host);
    }
    for e in &fx {
        match e {
            Effect::Sync | Effect::Publish | Effect::FocusPage => {}
            Effect::Navigate { view, url } => {
                if let Err(e) = host.navigate(*view, url) {
                    tracing::warn!(error = %e, "navigate failed");
                }
            }
            Effect::History { view, action } => {
                let _ = host.history(*view, *action);
            }
            Effect::RecordVisit { profile, url, title } => {
                let (app, profile, url, title) = (app.clone(), *profile, url.clone(), title.clone());
                tauri::async_runtime::spawn_blocking(move || {
                    let core = app.state::<AppCore>();
                    if let Err(e) =
                        core.profile_db(profile).and_then(|db| Ok(nova_data::history::record_visit(&db, &url, &title)?))
                    {
                        tracing::warn!(error = %e.message, "recording history failed");
                    }
                });
            }
            Effect::UpdateTitle { profile, url, title } => {
                let (app, profile, url, title) = (app.clone(), *profile, url.clone(), title.clone());
                tauri::async_runtime::spawn_blocking(move || {
                    let core = app.state::<AppCore>();
                    let _ = core.profile_db(profile).map(|db| nova_data::history::update_title(&db, &url, &title));
                });
            }
            Effect::Emit(ev) => {
                let _ = app.emit_to("main", BROWSER_EVENT, ev);
            }
            Effect::FocusUi => focus_ui(app),
        }
    }
    if fx.contains(&Effect::FocusPage) {
        if let Some(v) = core.browser().strip.active_tab().and_then(|t| t.view) {
            let _ = host.focus(v);
        }
    }
    if needs_publish(&fx) {
        core.mark_session_dirty();
        publish(app);
    }
}

/// Makes engine views match the tab plan (UI thread).
fn sync(app: &AppHandle, host: &EngineHost) {
    let core = app.state::<AppCore>();
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let mut failed = vec![];
    {
        let mut b = core.browser();
        let bounds = b.content.and_then(|r| r.to_physical(scale).ok()).filter(|r| r.width > 0 && r.height > 0);
        let hide = b.overlay || bounds.is_none();
        let content = b.content.unwrap_or(CssRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 });
        // Physical bounds of a tab's page (its half in a split).
        let bounds_of = |b: &BrowserState, tab: TabId| b.rect_for(tab, content).to_physical(scale).unwrap_or_default();
        let plan = b.strip.plan(live_budget(), hide);
        for op in plan {
            match op {
                Op::Create { tab, profile, url, visible } => {
                    let bounds = bounds_of(&b, tab);
                    match host.create_view(&AppCore::engine_spec(&profile), &url, bounds, visible) {
                        Ok(v) => {
                            b.strip.created(tab, v, visible);
                            b.runtime.insert(tab, Runtime { loading: true, ..Runtime::default() });
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "creating a page view failed");
                            if let Some(t) = b.strip.get_mut(tab) {
                                t.url.clear();
                            }
                            failed.push(tab);
                        }
                    }
                }
                Op::Show(v) => {
                    if let Some(tab) = b.strip.tab_for_view(v).map(|t| t.id) {
                        let _ = host.set_bounds(v, bounds_of(&b, tab));
                    }
                    let _ = host.set_visible(v, true);
                }
                Op::Hide(v) => {
                    let _ = host.set_visible(v, false);
                }
                Op::Close(v) => {
                    let _ = host.close(v);
                }
            }
        }
        // Discarded tabs lose their live-only state.
        let live: Vec<TabId> = b.strip.tabs().iter().filter(|t| t.view.is_some()).map(|t| t.id).collect();
        b.runtime.retain(|id, _| live.contains(id));
        if !hide {
            // Layout may change without a show/hide (resize, divider drag, split created or ended).
            for tab in b.strip.shown_tabs() {
                if let Some(v) = b.strip.get(tab).and_then(|t| t.view) {
                    let _ = host.set_bounds(v, bounds_of(&b, tab));
                }
            }
        }
    }
    for tab in failed {
        let _ = app.emit_to("main", BROWSER_EVENT, BrowserEvent::CreateFailed { tab });
    }
}

/// Sends the tab list to the UI.
pub fn publish(app: &AppHandle) {
    let core = app.state::<AppCore>();
    let (mut snap, active) = {
        let b = core.browser();
        (b.snapshot(), b.strip.active_tab().map(|t| (t.profile, t.url.clone())))
    };
    if let Some((profile, url)) = active.filter(|(_, u)| !u.is_empty()) {
        snap.active_bookmarked =
            core.profile_db(profile).ok().and_then(|db| nova_data::bookmarks::find(&db, &url).ok().flatten()).is_some();
    }
    let _ = app.emit_to("main", TABS_EVENT, snap);
}

/// Moves keyboard focus from a page into the UI webview.
fn focus_ui(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let _ = w.with_webview(|wv| {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC;
        // SAFETY: called by Tauri on the UI thread with the live controller of the UI webview.
        unsafe {
            let _ = wv.controller().MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_defaults_match_the_engine() {
        // nova_data::keys::DEFAULTS is what the settings UI shows; the engine must fire exactly those chords.
        for (id, chords) in nova_data::keys::DEFAULTS {
            let shortcut = shortcut_of(id).unwrap_or_else(|| panic!("{id} has no engine shortcut"));
            for text in chords {
                let c = nova_data::keys::Chord::parse(text).unwrap();
                assert_eq!(nova_engine::shortcut_for(c.vk(), c.ctrl, c.shift, c.alt), Some(shortcut), "{text}");
            }
        }
    }

    fn p() -> Uuid {
        Uuid::from_u128(7)
    }

    fn p2() -> Uuid {
        Uuid::from_u128(8)
    }

    fn ws(id: u128, profile: Uuid, name: &str) -> Workspace {
        Workspace {
            id: Uuid::from_u128(id),
            profile_id: profile,
            name: name.into(),
            color: "#ff6b81".into(),
            icon: name[..1].into(),
            position: id as i64,
            created_at: 0,
        }
    }

    fn w1() -> Uuid {
        Uuid::from_u128(1)
    }
    fn w2() -> Uuid {
        Uuid::from_u128(2)
    }
    fn w3() -> Uuid {
        Uuid::from_u128(3)
    }

    /// Workspaces: Osobisty (p), Projekt (p), Praca (p2).
    fn state_with_live_tab() -> (BrowserState, TabId) {
        let mut strip = TabStrip::new(w1());
        let t = strip.open(p(), "https://a.example/", Placement::End, true);
        let mut b = BrowserState::new(strip, vec![ws(1, p(), "Osobisty"), ws(2, p(), "Projekt"), ws(3, p2(), "Praca")]);
        b.strip.created(t, 100, true);
        (b, t)
    }

    #[test]
    fn engine_events_update_tab_and_record_history() {
        let (mut b, t) = state_with_live_tab();
        b.on_engine_event(&EngineEvent::NavigationStarting { view: 100, url: "https://a.example/".into() });
        assert!(b.snapshot().tabs[0].loading);
        b.on_engine_event(&EngineEvent::SourceChanged { view: 100, url: "https://a.example/x".into() });
        let fx = b.on_engine_event(&EngineEvent::TitleChanged { view: 100, title: "X".into() });
        assert!(fx.contains(&Effect::UpdateTitle {
            profile: p(),
            url: "https://a.example/x".into(),
            title: "X".into()
        }));
        let fx = b.on_engine_event(&EngineEvent::NavigationCompleted { view: 100, success: true, http_status: 200 });
        assert!(fx.contains(&Effect::RecordVisit {
            profile: p(),
            url: "https://a.example/x".into(),
            title: "X".into()
        }));
        let fx = b.on_engine_event(&EngineEvent::NavigationCompleted { view: 100, success: false, http_status: 0 });
        assert!(!fx.iter().any(|e| matches!(e, Effect::RecordVisit { .. })), "failed loads are not history");
        b.on_engine_event(&EngineEvent::HistoryChanged { view: 100, can_go_back: true, can_go_forward: false });
        b.on_engine_event(&EngineEvent::FaviconChanged { view: 100, png: vec![1, 2, 3] });
        let s = b.snapshot();
        let tab = &s.tabs[0];
        assert_eq!((tab.id, tab.title.as_str(), tab.loading, tab.can_go_back), (t, "X", false, true));
        assert_eq!(tab.favicon.as_deref(), Some("data:image/png;base64,AQID"));
        b.on_engine_event(&EngineEvent::FaviconChanged { view: 100, png: vec![] });
        assert_eq!(b.snapshot().tabs[0].favicon, None);
    }

    #[test]
    fn events_for_unknown_views_are_ignored() {
        let (mut b, _) = state_with_live_tab();
        assert!(b.on_engine_event(&EngineEvent::TitleChanged { view: 999, title: "x".into() }).is_empty());
    }

    #[test]
    fn new_window_opens_tab_next_to_opener_in_same_profile() {
        let (mut b, t) = state_with_live_tab();
        b.strip.open(p(), "https://z.example/", Placement::End, false);
        let fx = b.on_engine_event(&EngineEvent::NewWindowRequested {
            view: 100,
            url: "https://b.example/".into(),
            user_initiated: true,
        });
        assert!(fx.contains(&Effect::Sync));
        let s = b.snapshot();
        assert_eq!(s.tabs[1].url, "https://b.example/");
        assert_eq!(s.tabs[1].profile_id, p());
        assert_eq!(s.active_id, Some(s.tabs[1].id), "user click opens in front");

        b.on_engine_event(&EngineEvent::NewWindowRequested {
            view: 100,
            url: "https://c.example/".into(),
            user_initiated: false,
        });
        assert_eq!(b.snapshot().active_id, Some(s.tabs[1].id), "script popups open behind");
        let _ = t;
    }

    #[test]
    fn new_window_with_blocked_url_opens_nothing() {
        let (mut b, _) = state_with_live_tab();
        let fx = b.on_engine_event(&EngineEvent::NewWindowRequested {
            view: 100,
            url: "javascript:alert(1)".into(),
            user_initiated: true,
        });
        assert!(matches!(fx[0], Effect::Emit(BrowserEvent::Blocked { .. })));
        assert_eq!(b.strip.tabs().len(), 1);
    }

    #[test]
    fn create_failure_resets_tab_without_retry_loop() {
        let (mut b, t) = state_with_live_tab();
        let fx = b.on_engine_event(&EngineEvent::CreateFailed { view: 100, error: "x".into() });
        assert!(fx.contains(&Effect::Emit(BrowserEvent::CreateFailed { tab: t })));
        assert!(b.strip.get(t).unwrap().url.is_empty());
        assert!(b.strip.plan(MAX_LIVE_VIEWS, false).is_empty(), "blank tab: nothing to create");
    }

    #[test]
    fn closing_last_tab_leaves_blank_tab_and_focuses_address() {
        let (mut b, t) = state_with_live_tab();
        let fx = b.close(t);
        assert_eq!(b.strip.tabs().len(), 1);
        assert!(b.strip.tabs()[0].url.is_empty());
        assert!(fx.contains(&Effect::Emit(BrowserEvent::Ui { action: UiAction::FocusAddress })));
        assert!(b.strip.can_reopen());
    }

    #[test]
    fn shortcuts_from_page_move_focus_with_the_tab() {
        let (mut b, _) = state_with_live_tab();
        b.strip.open(p(), "https://b.example/", Placement::End, false);
        assert_eq!(b.shortcut(Shortcut::NextTab, true), vec![Effect::Sync, Effect::FocusPage]);
        assert_eq!(b.shortcut(Shortcut::NextTab, false), vec![Effect::Sync]);
        assert!(b.shortcut(Shortcut::SelectTab(8), true).is_empty(), "no 8th tab: nothing happens");
        assert_eq!(
            b.shortcut(Shortcut::FocusAddress, true),
            vec![Effect::Emit(BrowserEvent::Ui { action: UiAction::FocusAddress }), Effect::FocusUi]
        );
        assert_eq!(
            b.shortcut(Shortcut::SearchTabs, true),
            vec![Effect::Emit(BrowserEvent::Ui { action: UiAction::SearchTabs }), Effect::FocusUi]
        );
        let fx = b.shortcut(Shortcut::NewTab, true);
        assert!(fx.contains(&Effect::FocusUi));
        assert!(b.strip.active_tab().unwrap().url.is_empty());
        assert_eq!(b.strip.active_tab().unwrap().profile, p(), "new tab uses the workspace's profile");
    }

    #[test]
    fn navigate_blank_vs_live_tab() {
        let mut strip = TabStrip::new(w1());
        let blank = strip.open(p(), "", Placement::End, true);
        let mut b = BrowserState::new(strip, vec![ws(1, p(), "Osobisty")]);
        assert_eq!(b.navigate(blank, "https://a.example/"), vec![Effect::Sync]);
        assert_eq!(b.strip.get(blank).unwrap().url, "https://a.example/");
        b.strip.created(blank, 5, true);
        assert_eq!(
            b.navigate(blank, "https://b.example/")[0],
            Effect::Navigate { view: 5, url: "https://b.example/".into() }
        );
        assert!(b.snapshot().tabs[0].loading);
    }

    #[test]
    fn discarded_tab_shows_no_live_state_and_reload_recreates() {
        let (mut b, t) = state_with_live_tab();
        b.on_engine_event(&EngineEvent::HistoryChanged { view: 100, can_go_back: true, can_go_forward: true });
        b.strip.detach_view(100);
        let s = b.snapshot();
        assert!(!s.tabs[0].live && !s.tabs[0].can_go_back);
        assert_eq!(b.history(t, HistoryAction::Reload), vec![Effect::Sync]);
        assert!(b.history(t, HistoryAction::Back).is_empty());
    }

    // ---- workspaces (D-017) ----

    #[test]
    fn switching_to_an_empty_workspace_opens_a_blank_tab_in_its_profile() {
        let (mut b, t) = state_with_live_tab();
        let fx = b.switch_workspace(w3()).unwrap();
        assert!(fx.contains(&Effect::FocusUi), "blank tab: address bar takes focus");
        let active = b.strip.active_tab().unwrap();
        assert_eq!((active.workspace, active.profile, active.url.as_str()), (w3(), p2(), ""));
        b.switch_workspace(w1()).unwrap();
        assert_eq!(b.strip.active(), Some(t), "back where the user was");
        assert_eq!(b.switch_workspace(Uuid::from_u128(99)), Err(Refused::NoSuchWorkspace));
        let s = b.snapshot();
        assert_eq!((s.current_workspace, s.workspaces.len(), s.tabs.len()), (w1(), 3, 2));
    }

    #[test]
    fn workspace_shortcut_uses_switcher_order() {
        let (mut b, _) = state_with_live_tab();
        assert!(b.shortcut(Shortcut::Workspace(1), true).is_empty(), "already there");
        assert!(b.shortcut(Shortcut::Workspace(9), true).is_empty(), "no 9th workspace");
        let fx = b.shortcut(Shortcut::Workspace(2), true);
        assert!(fx.contains(&Effect::Sync));
        assert!(!fx.contains(&Effect::FocusPage), "blank tab: focus stays in the UI");
        assert_eq!(b.strip.current(), w2());
    }

    #[test]
    fn moving_a_tab_within_a_profile_keeps_the_page() {
        let (mut b, t) = state_with_live_tab();
        let other = b.strip.open(p(), "https://b.example/", Placement::End, false);
        let (fx, reopened) = b.move_to_workspace(t, w2()).unwrap();
        assert!(!reopened);
        assert!(fx.contains(&Effect::Sync));
        let moved = b.strip.get(t).unwrap();
        assert_eq!((moved.workspace, moved.view), (w2(), Some(100)));
        assert_eq!(b.strip.active(), Some(other), "source workspace keeps a tab");
    }

    #[test]
    fn moving_a_tab_to_another_profile_reopens_the_page_there() {
        let (mut b, t) = state_with_live_tab();
        let (fx, reopened) = b.move_to_workspace(t, w3()).unwrap();
        assert!(reopened);
        assert!(b.strip.get(t).is_none(), "the original tab (and its view) is closed");
        let there = b.strip.workspace_tabs(w3());
        assert_eq!((there.len(), there[0].profile, there[0].url.as_str()), (1, p2(), "https://a.example/"));
        assert_eq!(there[0].view, None, "loads when the user opens that workspace");
        let here = b.strip.visible();
        assert!(here.len() == 1 && here[0].url.is_empty(), "the emptied workspace gets a blank tab");
        assert!(!b.strip.can_reopen(), "a moved tab is not offered as a closed tab");
        assert!(fx.contains(&Effect::FocusUi));
        assert_eq!(b.move_to_workspace(999, w2()), Err(Refused::NoSuchTab));
    }

    #[test]
    fn removing_the_current_workspace_switches_to_its_neighbour() {
        let (mut b, t) = state_with_live_tab();
        b.switch_workspace(w2()).unwrap();
        b.switch_workspace(w1()).unwrap();
        b.remove_workspace(w1()).unwrap();
        assert_eq!(b.strip.current(), w2());
        assert!(b.strip.get(t).is_none());
        assert_eq!(b.workspaces.len(), 2);
        assert!(b.strip.plan(MAX_LIVE_VIEWS, false).contains(&Op::Close(100)));
        b.remove_workspace(w3()).unwrap();
        assert_eq!(b.remove_workspace(w2()), Err(Refused::LastWorkspace));
    }

    #[test]
    fn groups_through_browser_state() {
        let (mut b, t) = state_with_live_tab();
        let u = b.strip.open(p(), "https://b.example/", Placement::End, false);
        let (g, _) = b.create_group(&[t, u], "Zakupy", "#3fb68b").unwrap();
        let s = b.snapshot();
        assert_eq!(s.groups.len(), 1);
        assert!(s.tabs.iter().all(|x| x.group_id == Some(g)));
        b.update_group(g, Some("Dom"), None, Some(false)).unwrap();
        assert_eq!(b.snapshot().groups[0].name, "Dom");
        b.set_tab_group(u, None).unwrap();
        let fx = b.close_group(g).unwrap();
        assert!(fx.contains(&Effect::Sync));
        assert_eq!(b.strip.tabs().len(), 1);
        assert_eq!(b.update_group(g, None, None, None), Err(Refused::NoSuchGroup));
    }

    #[test]
    fn start_fresh_closes_everything_but_allows_reopen() {
        let (mut b, _) = state_with_live_tab();
        b.strip.open(p2(), "https://w.example/", Placement::EndOf(w3()), false);
        let fx = b.start_fresh();
        assert!(fx.contains(&Effect::FocusUi));
        assert_eq!(b.strip.tabs().len(), 1);
        assert!(b.strip.tabs()[0].url.is_empty());
        assert!(b.strip.can_reopen());
        assert!(b.strip.plan(MAX_LIVE_VIEWS, false).contains(&Op::Close(100)));
    }

    #[test]
    fn pane_rects_split_the_content_with_a_gap_and_insets() {
        let c = CssRect { x: 300.0, y: 40.0, width: 1008.0, height: 700.0 };
        assert_eq!(pane_rect(c, Pane::Full), c);
        let l = pane_rect(c, Pane::Left(500));
        let r = pane_rect(c, Pane::Right(500));
        assert_eq!(l, CssRect { x: 302.0, y: 42.0, width: 496.0, height: 696.0 });
        assert_eq!(r, CssRect { x: 810.0, y: 42.0, width: 496.0, height: 696.0 });
        // Halves plus gap and insets cover the content exactly, for any ratio.
        for ratio in [200, 333, 777, 800] {
            let (l, r) = (pane_rect(c, Pane::Left(ratio)), pane_rect(c, Pane::Right(ratio)));
            let covered = (l.width + 2.0 * PANE_INSET) + SPLIT_GAP + (r.width + 2.0 * PANE_INSET);
            assert_eq!(covered, c.width, "ratio {ratio}");
            assert_eq!(r.x + r.width + PANE_INSET, c.x + c.width);
        }
    }

    #[test]
    fn split_shows_two_panes_and_focus_follows_clicks() {
        let (mut b, t) = state_with_live_tab();
        b.content = Some(CssRect { x: 0.0, y: 0.0, width: 808.0, height: 600.0 });
        let other = b.strip.open(p(), "https://b.example/", Placement::End, false);
        b.strip.created(other, 101, false);
        let (right, fx) = b.create_split(t, Some(other)).unwrap();
        assert_eq!((right, fx), (other, vec![Effect::Sync]));
        let snap = b.snapshot();
        assert_eq!(snap.splits, vec![SplitInfo { left: t, right: other, ratio: 500 }]);
        assert_eq!(snap.panes.iter().map(|p| p.tab).collect::<Vec<_>>(), vec![t, other]);
        assert_eq!(snap.active_id, Some(other));
        // Clicking into the left page focuses it; nothing else is re-laid out.
        assert_eq!(b.on_engine_event(&EngineEvent::Focused { view: 100 }), vec![Effect::Publish]);
        assert_eq!(b.strip.active(), Some(t));
        assert!(b.on_engine_event(&EngineEvent::Focused { view: 100 }).is_empty(), "already focused");
        assert_eq!(b.set_split_ratio(t, 650), vec![Effect::Sync]);
        assert_eq!(b.end_split(t), vec![Effect::Sync]);
        assert!(b.snapshot().panes.is_empty());
    }

    #[test]
    fn split_with_a_new_tab_focuses_the_address_bar_and_refusals_are_typed() {
        let (mut b, t) = state_with_live_tab();
        let (right, fx) = b.create_split(t, None).unwrap();
        assert!(b.strip.get(right).unwrap().url.is_empty());
        assert!(fx.contains(&Effect::FocusUi));
        assert_eq!(b.create_split(t, None), Err(Refused::NotSplittable), "already in a split");
        assert_eq!(b.create_split(999, None), Err(Refused::NoSuchTab));
    }
}
