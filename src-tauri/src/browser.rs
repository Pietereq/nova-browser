//! Browser window logic: the tab model (`nova-tabs`) ↔ engine views ↔ UI.
//!
//! [`BrowserState`] turns engine events and user commands into [`Effect`]s without touching the engine, so the
//! rules are unit-tested. [`run_effects`] executes them on the UI thread: it reconciles engine views with the
//! tab plan, writes history, and sends the tab list to the UI.

use std::collections::HashMap;

use base64::Engine as _;
use nova_engine::{EngineEvent, EngineHost, HistoryAction, Shortcut, ViewId};
use nova_tabs::{Op, Placement, TabId, TabStrip};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;
use uuid::Uuid;

use crate::core::{AppCore, CssRect};

/// Live engine views kept at most: the active tab plus recently used ones (D-015). Others are discarded and
/// reload when activated. Becomes a user setting with the performance manager (Stage 12).
pub const MAX_LIVE_VIEWS: usize = 4;

pub const TABS_EVENT: &str = "browser://tabs";
pub const BROWSER_EVENT: &str = "browser://event";

/// Per-tab state that only exists while the tab has a live view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Runtime {
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    crashed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TabInfo {
    #[ts(type = "number")]
    pub id: TabId,
    pub profile_id: Uuid,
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BrowserSnapshot {
    pub tabs: Vec<TabInfo>,
    #[ts(type = "number | null")]
    pub active_id: Option<TabId>,
    pub can_reopen: bool,
    /// The active tab's page is bookmarked in its profile.
    pub active_bookmarked: bool,
}

/// What the UI must do in response to a shortcut pressed inside a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiAction {
    FocusAddress,
    Bookmark,
    History,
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

pub struct BrowserState {
    pub strip: TabStrip,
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
    pub fn new(strip: TabStrip) -> Self {
        Self { strip, runtime: HashMap::new(), content: None, overlay: false }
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
                    profile_id: t.profile,
                    url: t.url.clone(),
                    title: t.title.clone(),
                    favicon: t.favicon.clone(),
                    pinned: t.pinned,
                    live: t.view.is_some(),
                    loading: rt.loading,
                    can_go_back: rt.can_go_back,
                    can_go_forward: rt.can_go_forward,
                    crashed: rt.crashed,
                }
            })
            .collect();
        BrowserSnapshot {
            tabs,
            active_id: self.strip.active(),
            can_reopen: self.strip.can_reopen(),
            active_bookmarked: false,
        }
    }

    /// Opens a tab. `url` empty = blank tab (address bar focused by the UI).
    pub fn open(&mut self, profile: Uuid, url: &str, opener: Option<TabId>, background: bool) -> (TabId, Vec<Effect>) {
        let placement = opener.map(Placement::AfterOpener).unwrap_or(Placement::End);
        let id = self.strip.open(profile, url, placement, !background);
        let mut fx = vec![Effect::Sync];
        if url.is_empty() && !background {
            fx.push(Effect::Emit(BrowserEvent::Ui { action: UiAction::FocusAddress }));
            fx.push(Effect::FocusUi);
        }
        (id, fx)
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

    pub fn activate(&mut self, tab: TabId) -> Vec<Effect> {
        if self.strip.activate(tab) {
            vec![Effect::Sync]
        } else {
            vec![]
        }
    }

    /// Closes a tab. The window always keeps one tab: closing the last opens a blank one in its profile.
    pub fn close(&mut self, tab: TabId) -> Vec<Effect> {
        let Some(profile) = self.strip.get(tab).map(|t| t.profile) else { return vec![] };
        self.strip.close(tab);
        self.runtime.remove(&tab);
        if self.strip.tabs().is_empty() {
            return self.open(profile, "", None, false).1;
        }
        vec![Effect::Sync]
    }

    /// A blank tab (no page yet) can still change its profile.
    pub fn set_profile(&mut self, tab: TabId, profile: Uuid) -> Result<Vec<Effect>, &'static str> {
        let t = self.strip.get_mut(tab).ok_or("no such tab")?;
        if t.view.is_some() || !t.url.is_empty() {
            return Err("only a blank tab can change its profile");
        }
        t.profile = profile;
        Ok(vec![Effect::Publish])
    }

    /// Handles a shortcut. `from_page`: pressed while a page had focus (focus follows the new active tab).
    pub fn shortcut(&mut self, s: Shortcut, from_page: bool) -> Vec<Effect> {
        let profile = self.strip.active_tab().map(|t| t.profile);
        let switched = |fx: Option<TabId>| -> Vec<Effect> {
            match (fx, from_page) {
                (Some(_), true) => vec![Effect::Sync, Effect::FocusPage],
                (Some(_), false) => vec![Effect::Sync],
                (None, _) => vec![],
            }
        };
        let ui = |action| vec![Effect::Emit(BrowserEvent::Ui { action }), Effect::FocusUi];
        match s {
            Shortcut::NewTab => match profile {
                Some(p) => self.open(p, "", None, false).1,
                None => vec![],
            },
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
            Shortcut::FocusAddress => ui(UiAction::FocusAddress),
            Shortcut::Bookmark => ui(UiAction::Bookmark),
            Shortcut::History => ui(UiAction::History),
        }
    }

    /// Applies an engine event to the model.
    pub fn on_engine_event(&mut self, ev: &EngineEvent) -> Vec<Effect> {
        if let EngineEvent::WebMessageDropped { .. } = ev {
            return vec![]; // logged by the engine
        }
        let view = match ev {
            EngineEvent::Ready { view }
            | EngineEvent::CreateFailed { view, .. }
            | EngineEvent::NavigationStarting { view, .. }
            | EngineEvent::NavigationCompleted { view, .. }
            | EngineEvent::HistoryChanged { view, .. }
            | EngineEvent::SourceChanged { view, .. }
            | EngineEvent::TitleChanged { view, .. }
            | EngineEvent::NavigationBlocked { view, .. }
            | EngineEvent::NewWindowRequested { view, .. }
            | EngineEvent::FaviconChanged { view, .. }
            | EngineEvent::Shortcut { view, .. }
            | EngineEvent::ProcessFailed { view, .. }
            | EngineEvent::WebMessageDropped { view } => *view,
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
                // A link or window.open becomes a tab next to its opener, in the opener's profile (logins
                // never cross profiles). Pages cannot steal focus without a user gesture: those open behind.
                if nova_security::check_navigation(url) != nova_security::NavigationDecision::Allow {
                    return vec![Effect::Emit(BrowserEvent::Blocked { tab: id, reason: "new-window".into() })];
                }
                self.open(profile, url, Some(id), !*user_initiated).1
            }
            EngineEvent::Shortcut { shortcut, .. } => self.shortcut(*shortcut, true),
            EngineEvent::ProcessFailed { .. } => {
                rt.loading = false;
                rt.crashed = true;
                vec![Effect::Publish]
            }
            EngineEvent::WebMessageDropped { .. } => vec![],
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
        let bounds = bounds.unwrap_or_default();
        for op in b.strip.plan(MAX_LIVE_VIEWS, hide) {
            match op {
                Op::Create { tab, profile, url, visible } => {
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
                    let _ = host.set_bounds(v, bounds);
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
            if let Some(v) = b.strip.active_tab().and_then(|t| t.view) {
                let _ = host.set_bounds(v, bounds);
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

    fn p() -> Uuid {
        Uuid::from_u128(7)
    }

    fn state_with_live_tab() -> (BrowserState, TabId) {
        let mut strip = TabStrip::new();
        let t = strip.open(p(), "https://a.example/", Placement::End, true);
        let mut b = BrowserState::new(strip);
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
        let fx = b.shortcut(Shortcut::NewTab, true);
        assert!(fx.contains(&Effect::FocusUi));
        assert!(b.strip.active_tab().unwrap().url.is_empty());
        assert_eq!(b.strip.active_tab().unwrap().profile, p(), "new tab uses the current tab's profile");
    }

    #[test]
    fn navigate_blank_vs_live_tab() {
        let mut strip = TabStrip::new();
        let blank = strip.open(p(), "", Placement::End, true);
        let mut b = BrowserState::new(strip);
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
    fn only_blank_tabs_change_profile() {
        let (mut b, live) = state_with_live_tab();
        assert!(b.set_profile(live, Uuid::from_u128(8)).is_err());
        let (blank, _) = b.open(p(), "", None, false);
        assert!(b.set_profile(blank, Uuid::from_u128(8)).is_ok());
        assert_eq!(b.strip.get(blank).unwrap().profile, Uuid::from_u128(8));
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
}
