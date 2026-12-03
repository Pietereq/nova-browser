//! Tab model of one browser window, independent of WebView2 and Tauri so every rule is unit-tested.
//!
//! [`TabStrip`] owns order, pinning, activation and the closed-tab stack. [`TabStrip::plan`] compares which tabs
//! should have a live engine view with the views that exist and returns the engine operations to get there
//! (D-015: lazy loading, only the active tab and a few recently used tabs stay live).

use std::collections::{HashMap, VecDeque};

use uuid::Uuid;

pub type TabId = u64;
/// Engine view identifier (`nova_engine::ViewId`), kept opaque here.
pub type ViewId = u64;

/// How many closed tabs can be reopened.
pub const CLOSED_STACK: usize = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub profile: Uuid,
    /// Empty for a new, blank tab.
    pub url: String,
    pub title: String,
    /// `data:image/png;base64,…`, small.
    pub favicon: Option<String>,
    pub pinned: bool,
    /// Tab this one was opened from, forgotten once the user switches away (closing returns to it).
    pub opener: Option<TabId>,
    /// Activation counter value of the last activation (0 = never activated in this session).
    pub last_active: u64,
    /// Live engine view, if any.
    pub view: Option<ViewId>,
}

/// A tab restored from the saved session (no view, not yet loaded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedTab {
    pub profile: Uuid,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ClosedTab {
    tab: SavedTab,
    index: usize,
}

/// Where a new tab goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// After the opener and the tabs already opened from it (links, `window.open`).
    AfterOpener(TabId),
    /// At the end of the strip (Ctrl+T, "new tab" button).
    End,
}

/// Engine work needed to match the model. Executed in order by the app on the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Create a view for `tab` (attach its id with [`TabStrip::attach_view`]); `visible` = it is the active tab.
    Create {
        tab: TabId,
        profile: Uuid,
        url: String,
        visible: bool,
    },
    Show(ViewId),
    Hide(ViewId),
    /// Destroy the view (tab closed, or discarded to free memory; the tab keeps url/title/favicon).
    Close(ViewId),
}

#[derive(Debug, Default)]
pub struct TabStrip {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: TabId,
    clock: u64,
    closed: VecDeque<ClosedTab>,
    /// Views that must be closed at the next plan (their tab is gone).
    orphans: Vec<ViewId>,
    /// Views currently shown, so `plan` only emits changes.
    shown: Option<ViewId>,
}

impl TabStrip {
    pub fn new() -> Self {
        Self { next_id: 1, ..Self::default() }
    }

    /// Restores a saved session. No views are created until [`plan`](Self::plan) asks for them, and then only
    /// for the active tab: the others load when first activated.
    pub fn restore(saved: Vec<SavedTab>, active_index: Option<usize>) -> Self {
        let mut s = Self::new();
        // Pinned first, keeping relative order (a damaged session must not break the invariant).
        let (pinned, normal): (Vec<_>, Vec<_>) = saved.into_iter().partition(|t| t.pinned);
        for t in pinned.into_iter().chain(normal) {
            let id = s.alloc();
            s.tabs.push(Tab {
                id,
                profile: t.profile,
                url: t.url,
                title: t.title,
                favicon: t.favicon,
                pinned: t.pinned,
                opener: None,
                last_active: 0,
                view: None,
            });
        }
        if let Some(i) = active_index.filter(|i| *i < s.tabs.len()).or(if s.tabs.is_empty() { None } else { Some(0) }) {
            let id = s.tabs[i].id;
            s.activate(id);
        }
        s
    }

    fn alloc(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.get(id))
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn tab_for_view(&self, view: ViewId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.view == Some(view))
    }

    pub fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|t| t.pinned).count()
    }

    pub fn has_profile(&self, profile: Uuid) -> bool {
        self.tabs.iter().any(|t| t.profile == profile)
    }

    /// Opens a tab and returns its id.
    pub fn open(&mut self, profile: Uuid, url: &str, placement: Placement, activate: bool) -> TabId {
        let id = self.alloc();
        let index = match placement {
            Placement::End => self.tabs.len(),
            Placement::AfterOpener(opener) => match self.index_of(opener) {
                None => self.tabs.len(),
                Some(i) => {
                    let mut j = i + 1;
                    while j < self.tabs.len() && self.tabs[j].opener == Some(opener) {
                        j += 1;
                    }
                    j.max(self.pinned_count())
                }
            },
        };
        let opener = match placement {
            Placement::AfterOpener(o) if self.get(o).is_some() => Some(o),
            _ => None,
        };
        self.tabs.insert(
            index,
            Tab {
                id,
                profile,
                url: url.to_string(),
                title: String::new(),
                favicon: None,
                pinned: false,
                opener,
                last_active: 0,
                view: None,
            },
        );
        if activate || self.active.is_none() {
            self.activate_inner(id, false);
        }
        id
    }

    /// User switched to `id`. Returns false if there is no such tab.
    pub fn activate(&mut self, id: TabId) -> bool {
        self.activate_inner(id, true)
    }

    fn activate_inner(&mut self, id: TabId, by_user: bool) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        if by_user && self.active != Some(id) {
            // Like Chrome: once the user moves elsewhere, closing a tab no longer jumps back to its opener.
            if let Some(prev) = self.active.and_then(|p| self.get_mut(p)) {
                prev.opener = None;
            }
        }
        self.clock += 1;
        let clock = self.clock;
        if let Some(t) = self.get_mut(id) {
            t.last_active = clock;
        }
        self.active = Some(id);
        true
    }

    /// Closes a tab. Its view (if any) is closed at the next plan. Returns the new active tab.
    pub fn close(&mut self, id: TabId) -> Option<TabId> {
        let Some(i) = self.index_of(id) else { return self.active };
        let tab = self.tabs.remove(i);
        if let Some(v) = tab.view {
            self.orphans.push(v);
            if self.shown == Some(v) {
                self.shown = None;
            }
        }
        if !tab.url.is_empty() {
            self.closed.push_back(ClosedTab {
                tab: SavedTab {
                    profile: tab.profile,
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    favicon: tab.favicon.clone(),
                    pinned: tab.pinned,
                },
                index: i,
            });
            while self.closed.len() > CLOSED_STACK {
                self.closed.pop_front();
            }
        }
        for t in &mut self.tabs {
            if t.opener == Some(id) {
                t.opener = None;
            }
        }
        if self.active == Some(id) {
            let next = tab
                .opener
                .filter(|o| self.get(*o).is_some())
                .or_else(|| self.tabs.get(i).map(|t| t.id))
                .or_else(|| i.checked_sub(1).and_then(|j| self.tabs.get(j)).map(|t| t.id));
            self.active = None;
            if let Some(n) = next {
                self.activate_inner(n, false);
            }
        }
        self.active
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Reopens the most recently closed tab at its old position and activates it.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let c = self.closed.pop_back()?;
        let id = self.alloc();
        let pinned_count = self.pinned_count();
        let index = if c.tab.pinned { c.index.min(pinned_count) } else { c.index.clamp(pinned_count, self.tabs.len()) };
        self.tabs.insert(
            index,
            Tab {
                id,
                profile: c.tab.profile,
                url: c.tab.url,
                title: c.tab.title,
                favicon: c.tab.favicon,
                pinned: c.tab.pinned,
                opener: None,
                last_active: 0,
                view: None,
            },
        );
        self.activate_inner(id, true);
        Some(id)
    }

    /// Moves a tab to `index` (clamped so pinned tabs stay before the others).
    pub fn move_to(&mut self, id: TabId, index: usize) -> bool {
        let Some(from) = self.index_of(id) else { return false };
        let tab = self.tabs.remove(from);
        let pinned = self.pinned_count();
        let to = if tab.pinned { index.min(pinned) } else { index.clamp(pinned, self.tabs.len()) };
        self.tabs.insert(to, tab);
        true
    }

    /// Pins (moved to the end of the pinned group) or unpins (moved to the start of the others).
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) -> bool {
        let Some(from) = self.index_of(id) else { return false };
        if self.tabs[from].pinned == pinned {
            return true;
        }
        let mut tab = self.tabs.remove(from);
        tab.pinned = pinned;
        let at = self.pinned_count();
        self.tabs.insert(at, tab);
        true
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab, wrapping around.
    pub fn cycle(&mut self, forward: bool) -> Option<TabId> {
        let n = self.tabs.len();
        let i = self.active.and_then(|a| self.index_of(a))?;
        let j = if forward { (i + 1) % n } else { (i + n - 1) % n };
        let id = self.tabs[j].id;
        self.activate(id);
        Some(id)
    }

    /// Ctrl+1..8 (1-based); out of range does nothing.
    pub fn select_number(&mut self, n: usize) -> Option<TabId> {
        let id = self.tabs.get(n.checked_sub(1)?)?.id;
        self.activate(id);
        Some(id)
    }

    pub fn select_last(&mut self) -> Option<TabId> {
        let id = self.tabs.last()?.id;
        self.activate(id);
        Some(id)
    }

    pub fn attach_view(&mut self, tab: TabId, view: ViewId) {
        if let Some(t) = self.get_mut(tab) {
            t.view = Some(view);
        } else {
            self.orphans.push(view); // tab closed while its view was being created
        }
    }

    /// The engine lost a view (creation failed, renderer gone and closed). The tab stays, unloaded.
    pub fn detach_view(&mut self, view: ViewId) -> Option<TabId> {
        if self.shown == Some(view) {
            self.shown = None;
        }
        let t = self.tabs.iter_mut().find(|t| t.view == Some(view))?;
        t.view = None;
        Some(t.id)
    }

    /// Engine operations that make live views match the model.
    ///
    /// * the active tab gets a view (unless it is blank) and is the only one shown, unless `hide_all`
    ///   (an overlay is drawn over the page, D-014);
    /// * at most `max_live` views exist; the least recently used inactive ones are closed (discarded);
    /// * views of closed tabs are closed.
    pub fn plan(&mut self, max_live: usize, hide_all: bool) -> Vec<Op> {
        let mut ops: Vec<Op> = self.orphans.drain(..).map(Op::Close).collect();
        let active = self.active_tab().cloned();
        let want_shown = if hide_all { None } else { active.as_ref().and_then(|t| t.view) };

        // Discard least recently used inactive views beyond the budget.
        let mut live: Vec<&Tab> = self.tabs.iter().filter(|t| t.view.is_some() && Some(t.id) != self.active).collect();
        live.sort_by_key(|t| std::cmp::Reverse(t.last_active));
        let budget = max_live.saturating_sub(1);
        let discard: Vec<TabId> = live.iter().skip(budget).map(|t| t.id).collect();
        for id in discard {
            if let Some(t) = self.get_mut(id) {
                if let Some(v) = t.view.take() {
                    ops.push(Op::Close(v));
                    if self.shown == Some(v) {
                        self.shown = None;
                    }
                }
            }
        }

        if self.shown != want_shown {
            if let Some(v) = self.shown.take() {
                if self.tabs.iter().any(|t| t.view == Some(v)) {
                    ops.push(Op::Hide(v));
                }
            }
            if let Some(v) = want_shown {
                ops.push(Op::Show(v));
                self.shown = Some(v);
            }
        }

        if let Some(t) = active.filter(|t| t.view.is_none() && !t.url.is_empty()) {
            ops.push(Op::Create { tab: t.id, profile: t.profile, url: t.url.clone(), visible: !hide_all });
        }
        ops
    }

    /// Marks the newly created view of the active tab as shown (call right after executing `Op::Create`).
    pub fn created(&mut self, tab: TabId, view: ViewId, visible: bool) {
        self.attach_view(tab, view);
        if visible && self.active == Some(tab) {
            self.shown = Some(view);
        }
    }

    /// Session to persist: (tabs, active index). Blank tabs are not saved.
    pub fn session(&self) -> (Vec<SavedTab>, Option<usize>) {
        let kept: Vec<&Tab> = self.tabs.iter().filter(|t| !t.url.is_empty()).collect();
        let active = self.active.and_then(|a| kept.iter().position(|t| t.id == a));
        let tabs = kept
            .into_iter()
            .map(|t| SavedTab {
                profile: t.profile,
                url: t.url.clone(),
                title: t.title.clone(),
                favicon: t.favicon.clone(),
                pinned: t.pinned,
            })
            .collect();
        (tabs, active)
    }

    /// Live views keyed by tab (diagnostics).
    pub fn live_views(&self) -> HashMap<TabId, ViewId> {
        self.tabs.iter().filter_map(|t| t.view.map(|v| (t.id, v))).collect()
    }
}

#[cfg(test)]
mod tests;
