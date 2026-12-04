//! Tab model of one browser window, independent of WebView2 and Tauri so every rule is unit-tested.
//!
//! [`TabStrip`] owns workspaces' tab order, pinning, groups, activation and the closed-tab stack.
//! [`TabStrip::plan`] compares which tabs should have a live engine view with the views that exist and returns the
//! engine operations to get there (D-015: lazy loading, only the active tab and a few recently used tabs stay live).
//!
//! Workspaces (D-017): every tab belongs to one workspace; the window shows one workspace at a time (`current`).
//! Index-based operations (Ctrl+1..9, move, pinned count, cycling) work inside the current workspace. All tabs live
//! in one vector; each workspace's tabs keep their relative order in it. Inside a workspace pinned tabs come first and
//! the tabs of a group are contiguous ([`TabStrip::normalize`] restores both after every change).
//!
//! Split view (D-018): two tabs of a workspace can form a pair ([`Split`]). The right tab always follows the left one
//! and shares its group; activating either shows both, and the active one is the focused half.

use std::collections::{HashMap, VecDeque};

use uuid::Uuid;

pub type TabId = u64;
/// Engine view identifier (`nova_engine::ViewId`), kept opaque here.
pub type ViewId = u64;
pub type WorkspaceId = Uuid;
pub type GroupId = Uuid;

/// How many closed tabs can be reopened (whole window, all workspaces).
pub const CLOSED_STACK: usize = 25;
/// Split ratio limits and default, in per mille of the content width given to the left page.
pub const SPLIT_MIN: u16 = 200;
pub const SPLIT_MAX: u16 = 800;
pub const SPLIT_DEFAULT: u16 = 500;

/// Two tabs shown side by side (D-018).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub left: TabId,
    pub right: TabId,
    /// Width of the left page in per mille of the content area ([`SPLIT_MIN`]..=[`SPLIT_MAX`]).
    pub ratio: u16,
}

/// Where a shown tab is drawn inside the content area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Full,
    Left(u16),
    Right(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub workspace: WorkspaceId,
    pub profile: Uuid,
    pub group: Option<GroupId>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    pub workspace: WorkspaceId,
    pub name: String,
    /// `#rrggbb`
    pub color: String,
    pub collapsed: bool,
}

/// A tab of the saved session (no view, not yet loaded). Saved in window order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedTab {
    pub workspace: WorkspaceId,
    pub profile: Uuid,
    pub group: Option<GroupId>,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
    /// The active tab of its workspace.
    pub active: bool,
    /// Set on the left tab of a split: ratio in per mille; the right tab is the next saved tab.
    pub split: Option<u16>,
}

/// An entry of the closed-tab stack (persisted with the session).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab {
    pub workspace: WorkspaceId,
    pub profile: Uuid,
    pub url: String,
    pub title: String,
    pub favicon: Option<String>,
    pub pinned: bool,
    /// Position inside its workspace when it was closed.
    pub index: usize,
}

/// Where a new tab goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// After the opener and the tabs already opened from it (links, `window.open`); same workspace and group.
    AfterOpener(TabId),
    /// At the end of the current workspace (Ctrl+T, "new tab" button).
    End,
    /// At the end of a given workspace (a page moved to a workspace of another profile).
    EndOf(WorkspaceId),
}

/// Engine work needed to match the model. Executed in order by the app on the UI thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Create a view for `tab` (attach its id with [`TabStrip::created`]); `visible` = it is the active tab.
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

#[derive(Debug)]
pub struct TabStrip {
    tabs: Vec<Tab>,
    groups: Vec<Group>,
    current: WorkspaceId,
    /// Active tab per workspace.
    actives: HashMap<WorkspaceId, TabId>,
    next_id: TabId,
    clock: u64,
    closed: VecDeque<ClosedTab>,
    /// Views that must be closed at the next plan (their tab is gone).
    orphans: Vec<ViewId>,
    /// Views currently shown (one, or two in a split), so `plan` only emits changes.
    shown: Vec<ViewId>,
    splits: Vec<Split>,
}

impl TabStrip {
    pub fn new(current: WorkspaceId) -> Self {
        Self {
            tabs: vec![],
            groups: vec![],
            current,
            actives: HashMap::new(),
            next_id: 1,
            clock: 0,
            closed: VecDeque::new(),
            orphans: vec![],
            shown: vec![],
            splits: vec![],
        }
    }

    /// Restores a saved session. No views are created until [`plan`](Self::plan) asks for them, and then only
    /// for the active tab of the current workspace: the others load when first activated.
    pub fn restore(current: WorkspaceId, saved: Vec<SavedTab>, groups: Vec<Group>, closed: Vec<ClosedTab>) -> Self {
        let mut s = Self::new(current);
        s.groups = groups;
        let mut actives = vec![];
        let mut pending_split: Option<(TabId, WorkspaceId, u16)> = None;
        let mut splits = vec![];
        for t in saved {
            let id = s.alloc();
            if let Some((left, ws, ratio)) = pending_split.take() {
                if ws == t.workspace && !t.pinned {
                    splits.push(Split { left, right: id, ratio });
                }
            }
            if let Some(r) = t.split.filter(|_| !t.pinned) {
                pending_split = Some((id, t.workspace, r.clamp(SPLIT_MIN, SPLIT_MAX)));
            }
            // A group that does not exist (or belongs elsewhere) is dropped rather than breaking invariants.
            let group =
                t.group.filter(|g| !t.pinned && s.groups.iter().any(|x| x.id == *g && x.workspace == t.workspace));
            if t.active {
                actives.push((t.workspace, id));
            }
            s.tabs.push(Tab {
                id,
                workspace: t.workspace,
                profile: t.profile,
                group,
                url: t.url,
                title: t.title,
                favicon: t.favicon,
                pinned: t.pinned,
                opener: None,
                last_active: 0,
                view: None,
            });
        }
        s.splits = splits;
        s.normalize();
        s.groups.retain(|g| s.tabs.iter().any(|t| t.group == Some(g.id)));
        for (ws, id) in actives {
            s.actives.entry(ws).or_insert(id);
        }
        // Every workspace with tabs has an active one.
        let firsts: Vec<(WorkspaceId, TabId)> = s.tabs.iter().map(|t| (t.workspace, t.id)).collect();
        for (ws, id) in firsts {
            s.actives.entry(ws).or_insert(id);
        }
        if let Some(id) = s.active() {
            s.activate_inner(id, false);
        }
        s.closed = closed.into_iter().rev().take(CLOSED_STACK).rev().collect();
        s
    }

    fn alloc(&mut self) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // ---- queries ----

    /// All tabs of all workspaces, in window order.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// Tabs of one workspace, in order.
    pub fn workspace_tabs(&self, ws: WorkspaceId) -> Vec<&Tab> {
        self.tabs.iter().filter(|t| t.workspace == ws).collect()
    }

    /// Tabs of the current workspace, in order.
    pub fn visible(&self) -> Vec<&Tab> {
        self.workspace_tabs(self.current)
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn current(&self) -> WorkspaceId {
        self.current
    }

    /// Active tab of the current workspace.
    pub fn active(&self) -> Option<TabId> {
        self.actives.get(&self.current).copied()
    }

    pub fn active_in(&self, ws: WorkspaceId) -> Option<TabId> {
        self.actives.get(&ws).copied()
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active().and_then(|id| self.get(id))
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// Position inside its workspace.
    pub fn index_of(&self, id: TabId) -> Option<usize> {
        let ws = self.get(id)?.workspace;
        self.tabs.iter().filter(|t| t.workspace == ws).position(|t| t.id == id)
    }

    fn global_index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn tab_for_view(&self, view: ViewId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.view == Some(view))
    }

    /// Pinned tabs of the current workspace.
    pub fn pinned_count(&self) -> usize {
        self.pinned_in(self.current)
    }

    fn pinned_in(&self, ws: WorkspaceId) -> usize {
        self.tabs.iter().filter(|t| t.workspace == ws && t.pinned).count()
    }

    pub fn splits(&self) -> &[Split] {
        &self.splits
    }

    /// The split a tab belongs to.
    pub fn split_of(&self, id: TabId) -> Option<Split> {
        self.splits.iter().copied().find(|s| s.left == id || s.right == id)
    }

    /// The other half of a split.
    pub fn partner(&self, id: TabId) -> Option<TabId> {
        self.split_of(id).map(|s| if s.left == id { s.right } else { s.left })
    }

    /// Tabs shown in the current workspace: the active tab, plus its partner when it is in a split.
    pub fn shown_tabs(&self) -> Vec<TabId> {
        let Some(a) = self.active() else { return vec![] };
        match self.split_of(a) {
            Some(s) => vec![s.left, s.right],
            None => vec![a],
        }
    }

    /// Where a shown tab is drawn; `Full` for tabs that are not in the active split.
    pub fn pane(&self, id: TabId) -> Pane {
        match self.active().and_then(|a| self.split_of(a)) {
            Some(s) if s.left == id => Pane::Left(s.ratio),
            Some(s) if s.right == id => Pane::Right(s.ratio),
            _ => Pane::Full,
        }
    }

    fn end_split_of(&mut self, id: TabId) {
        self.splits.retain(|s| s.left != id && s.right != id);
    }

    pub fn has_profile(&self, profile: Uuid) -> bool {
        self.tabs.iter().any(|t| t.profile == profile)
    }

    // ---- workspaces ----

    /// Shows another workspace. Returns its active tab (None: it has no tabs, the caller opens one).
    pub fn switch_workspace(&mut self, ws: WorkspaceId) -> Option<TabId> {
        if ws != self.current {
            if let Some(prev) = self.active_tab().map(|t| t.id) {
                if let Some(t) = self.get_mut(prev) {
                    t.opener = None;
                }
            }
            self.current = ws;
        }
        let id = self.active()?;
        self.activate_inner(id, false);
        Some(id)
    }

    /// Moves a tab to the end of another workspace (metadata only: the caller checks that the profile is the same;
    /// for another profile it closes the tab and opens the URL there instead). The tab leaves its group.
    pub fn move_to_workspace(&mut self, id: TabId, ws: WorkspaceId) -> bool {
        let Some(from) = self.get(id).map(|t| t.workspace) else { return false };
        if from == ws {
            return true;
        }
        self.end_split_of(id);
        if self.actives.get(&from) == Some(&id) {
            self.actives.remove(&from);
            if let Some(next) = self.neighbour_after_removal(id) {
                self.actives.insert(from, next);
            }
        }
        let gi = self.global_index(id).expect("tab exists");
        let mut tab = self.tabs.remove(gi);
        tab.workspace = ws;
        tab.group = None;
        tab.opener = None;
        tab.pinned = false;
        for t in &mut self.tabs {
            if t.opener == Some(id) {
                t.opener = None;
            }
        }
        let at = self.tabs.iter().rposition(|t| t.workspace == ws).map_or(self.tabs.len(), |i| i + 1);
        self.tabs.insert(at, tab);
        self.actives.entry(ws).or_insert(id);
        self.drop_empty_groups();
        true
    }

    /// Removes a workspace and its tabs (views are closed at the next plan, nothing goes to the closed stack).
    /// The caller switches to another workspace first.
    pub fn remove_workspace(&mut self, ws: WorkspaceId) {
        let (gone, kept): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(|t| t.workspace == ws);
        self.tabs = kept;
        for t in gone {
            self.end_split_of(t.id);
            if let Some(v) = t.view {
                self.orphans.push(v);
                self.shown.retain(|x| *x != v);
            }
        }
        self.actives.remove(&ws);
        self.groups.retain(|g| g.workspace != ws);
        self.closed.retain(|c| c.workspace != ws);
    }

    // ---- tabs ----

    /// Opens a tab and returns its id. It joins the opener's workspace and group, or the current workspace.
    pub fn open(&mut self, profile: Uuid, url: &str, placement: Placement, activate: bool) -> TabId {
        let id = self.alloc();
        let opener = match placement {
            Placement::AfterOpener(o) => self.get(o).cloned(),
            Placement::End | Placement::EndOf(_) => None,
        };
        let ws = match (&opener, placement) {
            (Some(o), _) => o.workspace,
            (None, Placement::EndOf(ws)) => ws,
            (None, _) => self.current,
        };
        let group = opener.as_ref().and_then(|o| o.group);
        let at = match &opener {
            None => self.tabs.iter().rposition(|t| t.workspace == ws).map_or(self.tabs.len(), |i| i + 1),
            Some(o) => {
                let mut j = self.global_index(o.id).expect("opener exists") + 1;
                while j < self.tabs.len() && self.tabs[j].opener == Some(o.id) {
                    j += 1;
                }
                j
            }
        };
        self.tabs.insert(
            at,
            Tab {
                id,
                workspace: ws,
                profile,
                group,
                url: url.to_string(),
                title: String::new(),
                favicon: None,
                pinned: false,
                opener: opener.map(|o| o.id),
                last_active: 0,
                view: None,
            },
        );
        self.normalize();
        if (activate && ws == self.current) || !self.actives.contains_key(&ws) {
            if ws == self.current {
                self.activate_inner(id, false);
            } else {
                self.actives.insert(ws, id);
            }
        }
        id
    }

    /// User switched to `id` (a tab of another workspace switches the workspace too). False if there is no such tab.
    pub fn activate(&mut self, id: TabId) -> bool {
        let Some(ws) = self.get(id).map(|t| t.workspace) else { return false };
        if ws != self.current {
            self.switch_workspace(ws);
        }
        self.activate_inner(id, true)
    }

    fn activate_inner(&mut self, id: TabId, by_user: bool) -> bool {
        let Some(tab) = self.get(id) else { return false };
        let (ws, group) = (tab.workspace, tab.group);
        if by_user && self.actives.get(&ws) != Some(&id) {
            // Like Chrome: once the user moves elsewhere, closing a tab no longer jumps back to its opener.
            if let Some(prev) = self.actives.get(&ws).copied() {
                if let Some(p) = self.get_mut(prev) {
                    p.opener = None;
                }
            }
        }
        // The active tab is never hidden inside a collapsed group.
        if let Some(g) = group.and_then(|g| self.groups.iter_mut().find(|x| x.id == g)) {
            g.collapsed = false;
        }
        self.clock += 1;
        let clock = self.clock;
        if let Some(t) = self.get_mut(id) {
            t.last_active = clock;
        }
        self.actives.insert(ws, id);
        true
    }

    /// The tab that takes over when `id` leaves its workspace: its opener, else the next tab, else the previous one.
    fn neighbour_after_removal(&self, id: TabId) -> Option<TabId> {
        let tab = self.get(id)?;
        let list = self.workspace_tabs(tab.workspace);
        let i = list.iter().position(|t| t.id == id)?;
        tab.opener
            .filter(|o| self.get(*o).is_some_and(|t| t.workspace == tab.workspace))
            .or_else(|| list.get(i + 1).map(|t| t.id))
            .or_else(|| i.checked_sub(1).and_then(|j| list.get(j)).map(|t| t.id))
    }

    /// Closes a tab. Its view (if any) is closed at the next plan. Returns the new active tab of the current workspace.
    pub fn close(&mut self, id: TabId) -> Option<TabId> {
        self.close_inner(id, true)
    }

    /// Moves a tab to a workspace of another profile: the tab is closed (not put on the closed stack, it was moved,
    /// not closed) and its page opened at the end of `ws` in `profile`, keeping title and favicon until it loads.
    /// Returns the new tab (none for a blank tab).
    pub fn reopen_in(&mut self, id: TabId, ws: WorkspaceId, profile: Uuid) -> Option<TabId> {
        let (url, title, favicon) = self.get(id).map(|t| (t.url.clone(), t.title.clone(), t.favicon.clone()))?;
        self.close_inner(id, false);
        if url.is_empty() {
            return None;
        }
        let new = self.open(profile, &url, Placement::EndOf(ws), false);
        if let Some(t) = self.get_mut(new) {
            t.title = title;
            t.favicon = favicon;
        }
        Some(new)
    }

    fn close_inner(&mut self, id: TabId, remember: bool) -> Option<TabId> {
        let Some(ws) = self.get(id).map(|t| t.workspace) else { return self.active() };
        let index = self.index_of(id).unwrap_or(0);
        // Closing the focused half of a split focuses the other half.
        let next = if self.actives.get(&ws) == Some(&id) {
            Some(self.partner(id).or_else(|| self.neighbour_after_removal(id)))
        } else {
            None
        };
        self.end_split_of(id);
        let gi = self.global_index(id).expect("tab exists");
        let tab = self.tabs.remove(gi);
        if let Some(v) = tab.view {
            self.orphans.push(v);
            self.shown.retain(|x| *x != v);
        }
        if remember && !tab.url.is_empty() {
            self.closed.push_back(ClosedTab {
                workspace: tab.workspace,
                profile: tab.profile,
                url: tab.url.clone(),
                title: tab.title.clone(),
                favicon: tab.favicon.clone(),
                pinned: tab.pinned,
                index,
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
        if let Some(next) = next {
            self.actives.remove(&ws);
            if let Some(n) = next {
                if ws == self.current {
                    self.activate_inner(n, false);
                } else {
                    self.actives.insert(ws, n);
                }
            }
        }
        self.drop_empty_groups();
        self.active()
    }

    /// Something can be reopened in the current workspace.
    pub fn can_reopen(&self) -> bool {
        self.closed.iter().any(|c| c.workspace == self.current)
    }

    /// Reopens the most recently closed tab of the current workspace at its old position and activates it.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let k = self.closed.iter().rposition(|c| c.workspace == self.current)?;
        let c = self.closed.remove(k)?;
        let id = self.alloc();
        let tab = Tab {
            id,
            workspace: c.workspace,
            profile: c.profile,
            group: None,
            url: c.url,
            title: c.title,
            favicon: c.favicon,
            pinned: c.pinned,
            opener: None,
            last_active: 0,
            view: None,
        };
        let at = self.global_slot(c.workspace, c.index);
        self.tabs.insert(at, tab);
        self.normalize();
        self.activate_inner(id, true);
        Some(id)
    }

    /// Global vector index at which a tab becomes the `index`-th of workspace `ws`.
    fn global_slot(&self, ws: WorkspaceId, index: usize) -> usize {
        let positions: Vec<usize> =
            self.tabs.iter().enumerate().filter(|(_, t)| t.workspace == ws).map(|(i, _)| i).collect();
        match positions.get(index) {
            Some(&g) => g,
            None => positions.last().map_or(self.tabs.len(), |&g| g + 1),
        }
    }

    /// Moves a tab to `index` inside its workspace and into `group` (None: no group). Pinned tabs stay first and
    /// never join groups; group members stay contiguous.
    pub fn move_to(&mut self, id: TabId, index: usize, group: Option<GroupId>) -> bool {
        // A split moves as a unit; `index` then counts the workspace's tabs without both of its tabs.
        let split = self.split_of(id);
        let id = split.map_or(id, |s| s.left);
        let Some(tab) = self.get(id).cloned() else { return false };
        let group = group.filter(|g| !tab.pinned && self.group(*g).is_some_and(|x| x.workspace == tab.workspace));
        let mut moving = vec![];
        for m in [Some(id), split.map(|s| s.right)].into_iter().flatten() {
            let gi = self.global_index(m).expect("tab exists");
            let mut t = self.tabs.remove(gi);
            t.group = group;
            moving.push(t);
        }
        let ws = tab.workspace;
        let pinned = self.pinned_in(ws);
        let count = self.tabs.iter().filter(|t| t.workspace == ws).count();
        let index = if tab.pinned { index.min(pinned) } else { index.clamp(pinned, count) };
        let at = self.global_slot(ws, index);
        for (k, t) in moving.into_iter().enumerate() {
            self.tabs.insert(at + k, t);
        }
        self.normalize();
        self.drop_empty_groups();
        true
    }

    /// Pins (end of the pinned tabs, leaves its group) or unpins (start of the other tabs).
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) -> bool {
        let Some(tab) = self.get(id) else { return false };
        if tab.pinned == pinned {
            return true;
        }
        let ws = tab.workspace;
        self.end_split_of(id);
        let gi = self.global_index(id).expect("tab exists");
        let mut tab = self.tabs.remove(gi);
        tab.pinned = pinned;
        tab.group = None;
        let at = self.global_slot(ws, self.pinned_in(ws));
        self.tabs.insert(at, tab);
        self.normalize();
        self.drop_empty_groups();
        true
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab inside the current workspace, wrapping around.
    pub fn cycle(&mut self, forward: bool) -> Option<TabId> {
        let list: Vec<TabId> = self.visible().iter().map(|t| t.id).collect();
        let n = list.len();
        let i = self.active().and_then(|a| list.iter().position(|t| *t == a))?;
        let j = if forward { (i + 1) % n } else { (i + n - 1) % n };
        let id = list[j];
        self.activate(id);
        Some(id)
    }

    /// Ctrl+1..8 (1-based) inside the current workspace; out of range does nothing.
    pub fn select_number(&mut self, n: usize) -> Option<TabId> {
        let id = self.visible().get(n.checked_sub(1)?)?.id;
        self.activate(id);
        Some(id)
    }

    pub fn select_last(&mut self) -> Option<TabId> {
        let id = self.visible().last()?.id;
        self.activate(id);
        Some(id)
    }

    // ---- split view (D-018) ----

    /// Pairs `left` with `right` (an unpinned tab of the same workspace, not in a split), or with a new blank tab
    /// when `right` is None. The right tab moves next to the left one, joins its group and gets the focus.
    /// Returns the right tab.
    pub fn create_split(&mut self, left: TabId, right: Option<TabId>) -> Option<TabId> {
        let l = self.get(left)?.clone();
        if l.pinned || self.split_of(left).is_some() {
            return None;
        }
        let right = match right {
            Some(r) => {
                let t = self.get(r)?;
                if r == left || t.pinned || t.workspace != l.workspace || self.split_of(r).is_some() {
                    return None;
                }
                r
            }
            None => self.open(l.profile, "", Placement::AfterOpener(left), false),
        };
        self.splits.push(Split { left, right, ratio: SPLIT_DEFAULT });
        self.normalize();
        self.drop_empty_groups();
        self.activate(right);
        Some(right)
    }

    /// Ends the split `id` belongs to; both tabs stay open where they are.
    pub fn end_split(&mut self, id: TabId) -> bool {
        let had = self.split_of(id).is_some();
        self.end_split_of(id);
        had
    }

    /// Sets the width of the left page (per mille, clamped to [`SPLIT_MIN`]..=[`SPLIT_MAX`]).
    pub fn set_split_ratio(&mut self, id: TabId, ratio: u16) -> bool {
        match self.splits.iter_mut().find(|s| s.left == id || s.right == id) {
            Some(s) => {
                s.ratio = ratio.clamp(SPLIT_MIN, SPLIT_MAX);
                true
            }
            None => false,
        }
    }

    /// The other half of the active split got focus (the user clicked into it): it becomes the active tab.
    /// Nothing changes for a page that is not shown.
    pub fn focus(&mut self, id: TabId) -> bool {
        if self.active() == Some(id) || !self.shown_tabs().contains(&id) {
            return false;
        }
        self.activate_inner(id, true)
    }

    // ---- groups ----

    /// Groups `tabs` (unpinned tabs of the first tab's workspace) at the position of the first one.
    pub fn create_group(&mut self, tabs: &[TabId], name: &str, color: &str) -> Option<GroupId> {
        // Both halves of a split go into the group together.
        let mut with_pairs: Vec<TabId> = vec![];
        for t in tabs {
            let pair = self.split_of(*t).map_or(vec![*t], |s| vec![s.left, s.right]);
            for x in pair {
                if !with_pairs.contains(&x) {
                    with_pairs.push(x);
                }
            }
        }
        let tabs = &with_pairs[..];
        let first = tabs.iter().find_map(|id| self.get(*id).filter(|t| !t.pinned))?.clone();
        let id = Uuid::new_v4();
        self.groups.push(Group {
            id,
            workspace: first.workspace,
            name: name.to_string(),
            color: color.to_string(),
            collapsed: false,
        });
        // Members are pulled together right after the first one, in the order given.
        let members: Vec<TabId> = tabs
            .iter()
            .copied()
            .filter(|t| self.get(*t).is_some_and(|x| !x.pinned && x.workspace == first.workspace))
            .collect();
        // The group goes where its earliest member (in strip order) was; no member precedes that one, so its index
        // is still valid once the members are taken out.
        let anchor_index =
            self.workspace_tabs(first.workspace).iter().position(|t| members.contains(&t.id)).unwrap_or(0);
        let mut pulled = vec![];
        for m in &members {
            let gi = self.global_index(*m).expect("member exists");
            let mut t = self.tabs.remove(gi);
            t.group = Some(id);
            pulled.push(t);
        }
        let anchor = self.global_slot(first.workspace, anchor_index);
        for (k, t) in pulled.into_iter().enumerate() {
            self.tabs.insert(anchor + k, t);
        }
        self.normalize();
        self.drop_empty_groups();
        Some(id)
    }

    /// Changes name, colour or collapsed state. A group holding the active tab cannot collapse over it: the
    /// active tab moves to the first tab after the group (or before it), like Chrome.
    pub fn update_group(
        &mut self,
        id: GroupId,
        name: Option<&str>,
        color: Option<&str>,
        collapsed: Option<bool>,
    ) -> bool {
        let Some(g) = self.groups.iter_mut().find(|g| g.id == id) else { return false };
        if let Some(n) = name {
            g.name = n.to_string();
        }
        if let Some(c) = color {
            g.color = c.to_string();
        }
        let ws = g.workspace;
        if let Some(c) = collapsed {
            g.collapsed = c;
            let active_inside = self.actives.get(&ws).and_then(|a| self.get(*a)).is_some_and(|t| t.group == Some(id));
            if c && active_inside {
                let list = self.workspace_tabs(ws);
                let last = list.iter().rposition(|t| t.group == Some(id)).unwrap_or(0);
                let first = list.iter().position(|t| t.group == Some(id)).unwrap_or(0);
                let target =
                    list.get(last + 1).or_else(|| first.checked_sub(1).and_then(|i| list.get(i))).map(|t| t.id);
                match target {
                    Some(t) if ws == self.current => {
                        // `activate_inner` would expand the group again only if the target were inside it.
                        self.activate_inner(t, false);
                    }
                    Some(t) => {
                        self.actives.insert(ws, t);
                    }
                    // Nothing else in the workspace: keep the group open.
                    None => {
                        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
                            g.collapsed = false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Puts a tab into a group (at its end) or takes it out (right after the group).
    pub fn set_tab_group(&mut self, tab: TabId, group: Option<GroupId>) -> bool {
        let tab = self.split_of(tab).map_or(tab, |s| s.left);
        let Some(t) = self.get(tab).cloned() else { return false };
        if t.pinned {
            return false;
        }
        let list = self.workspace_tabs(t.workspace);
        let index = match group {
            Some(g) => {
                if !self.group(g).is_some_and(|x| x.workspace == t.workspace) {
                    return false;
                }
                list.iter().rposition(|x| x.group == Some(g) && x.id != tab).map_or(list.len(), |i| i + 1)
            }
            None => match t.group {
                Some(old) => list.iter().rposition(|x| x.group == Some(old)).map_or(list.len(), |i| i + 1),
                None => return true,
            },
        };
        // `move_to` indexes the list without the moved tab.
        let own = list.iter().position(|x| x.id == tab).unwrap_or(0);
        let index = if own < index { index - 1 } else { index };
        self.move_to(tab, index, group)
    }

    /// Removes the group; its tabs stay where they are.
    pub fn ungroup(&mut self, id: GroupId) -> bool {
        let before = self.groups.len();
        self.groups.retain(|g| g.id != id);
        for t in &mut self.tabs {
            if t.group == Some(id) {
                t.group = None;
            }
        }
        before != self.groups.len()
    }

    /// Closes every tab of the group (they go to the closed stack). Returns the new active tab.
    pub fn close_group(&mut self, id: GroupId) -> Option<TabId> {
        let members: Vec<TabId> = self.tabs.iter().filter(|t| t.group == Some(id)).map(|t| t.id).collect();
        for m in members {
            self.close(m);
        }
        self.groups.retain(|g| g.id != id);
        self.active()
    }

    fn drop_empty_groups(&mut self) {
        let tabs = &self.tabs;
        self.groups.retain(|g| tabs.iter().any(|t| t.group == Some(g.id)));
    }

    /// Restores the per-workspace invariants without changing the workspaces' slots in the vector: pinned tabs
    /// first, and each group's tabs together at the place of the group's first tab.
    fn normalize(&mut self) {
        // Splits stay valid: both tabs exist, share a workspace, are unpinned; the right tab takes the left's group.
        let tabs = &self.tabs;
        self.splits.retain(|s| {
            let (l, r) = (tabs.iter().find(|t| t.id == s.left), tabs.iter().find(|t| t.id == s.right));
            matches!((l, r), (Some(l), Some(r)) if l.workspace == r.workspace && !l.pinned && !r.pinned && l.id != r.id)
        });
        for s in self.splits.clone() {
            let g = self.get(s.left).and_then(|t| t.group);
            if let Some(r) = self.get_mut(s.right) {
                r.group = g;
            }
        }
        let mut workspaces: Vec<WorkspaceId> = vec![];
        for t in &self.tabs {
            if !workspaces.contains(&t.workspace) {
                workspaces.push(t.workspace);
            }
        }
        for ws in workspaces {
            let slots: Vec<usize> =
                self.tabs.iter().enumerate().filter(|(_, t)| t.workspace == ws).map(|(i, _)| i).collect();
            let list: Vec<Tab> = slots.iter().map(|&i| self.tabs[i].clone()).collect();
            let mut ordered: Vec<Tab> = list.iter().filter(|t| t.pinned).cloned().collect();
            let mut placed: Vec<GroupId> = vec![];
            for t in list.iter().filter(|t| !t.pinned) {
                match t.group {
                    None => ordered.push(t.clone()),
                    Some(g) if !placed.contains(&g) => {
                        placed.push(g);
                        ordered.extend(list.iter().filter(|x| !x.pinned && x.group == Some(g)).cloned());
                    }
                    Some(_) => {}
                }
            }
            // The right tab of a split directly follows its left tab.
            for s in &self.splits {
                let Some(r) = ordered.iter().position(|t| t.id == s.right) else { continue };
                let right = ordered.remove(r);
                match ordered.iter().position(|t| t.id == s.left) {
                    Some(l) => ordered.insert(l + 1, right),
                    None => ordered.insert(r, right),
                }
            }
            for (slot, t) in slots.into_iter().zip(ordered) {
                self.tabs[slot] = t;
            }
        }
    }

    // ---- engine reconciliation ----

    pub fn attach_view(&mut self, tab: TabId, view: ViewId) {
        if let Some(t) = self.get_mut(tab) {
            t.view = Some(view);
        } else {
            self.orphans.push(view); // tab closed while its view was being created
        }
    }

    /// The engine lost a view (creation failed, renderer gone and closed). The tab stays, unloaded.
    pub fn detach_view(&mut self, view: ViewId) -> Option<TabId> {
        self.shown.retain(|v| *v != view);
        let t = self.tabs.iter_mut().find(|t| t.view == Some(view))?;
        t.view = None;
        Some(t.id)
    }

    /// Engine operations that make live views match the model.
    ///
    /// * the active tab of the current workspace (and its partner in a split) gets a view unless blank, and only
    ///   those are shown, unless `hide_all` (an overlay is drawn over the page, D-014);
    /// * at most `max_live` views exist in the whole window; the least recently used other ones are closed;
    /// * views of closed tabs are closed.
    pub fn plan(&mut self, max_live: usize, hide_all: bool) -> Vec<Op> {
        let mut ops: Vec<Op> = self.orphans.drain(..).map(Op::Close).collect();
        let keep = self.shown_tabs();
        let want_shown: Vec<ViewId> =
            if hide_all { vec![] } else { keep.iter().filter_map(|id| self.get(*id).and_then(|t| t.view)).collect() };

        // Discard least recently used other views beyond the budget.
        let mut live: Vec<&Tab> = self.tabs.iter().filter(|t| t.view.is_some() && !keep.contains(&t.id)).collect();
        live.sort_by_key(|t| std::cmp::Reverse(t.last_active));
        let budget = max_live.saturating_sub(keep.len());
        let discard: Vec<TabId> = live.iter().skip(budget).map(|t| t.id).collect();
        for id in discard {
            if let Some(t) = self.get_mut(id) {
                if let Some(v) = t.view.take() {
                    ops.push(Op::Close(v));
                    self.shown.retain(|x| *x != v);
                }
            }
        }

        let hide: Vec<ViewId> = self.shown.iter().copied().filter(|v| !want_shown.contains(v)).collect();
        for v in hide {
            if self.tabs.iter().any(|t| t.view == Some(v)) {
                ops.push(Op::Hide(v));
            }
        }
        for v in &want_shown {
            if !self.shown.contains(v) {
                ops.push(Op::Show(*v));
            }
        }
        self.shown = want_shown;

        for id in keep {
            if let Some(t) = self.get(id).filter(|t| t.view.is_none() && !t.url.is_empty()) {
                ops.push(Op::Create { tab: t.id, profile: t.profile, url: t.url.clone(), visible: !hide_all });
            }
        }
        ops
    }

    /// Marks a newly created view as shown when it is visible (call right after executing `Op::Create`).
    pub fn created(&mut self, tab: TabId, view: ViewId, visible: bool) {
        self.attach_view(tab, view);
        if visible && self.shown_tabs().contains(&tab) && !self.shown.contains(&view) {
            self.shown.push(view);
        }
    }

    // ---- persistence ----

    /// Session to persist: tabs (blank tabs are not saved), the groups they use, and the closed-tab stack.
    pub fn session(&self) -> (Vec<SavedTab>, Vec<Group>, Vec<ClosedTab>) {
        let tabs: Vec<SavedTab> = self
            .tabs
            .iter()
            .filter(|t| !t.url.is_empty())
            .map(|t| SavedTab {
                workspace: t.workspace,
                profile: t.profile,
                group: t.group,
                url: t.url.clone(),
                title: t.title.clone(),
                favicon: t.favicon.clone(),
                pinned: t.pinned,
                active: self.actives.get(&t.workspace) == Some(&t.id),
                // Only a pair whose right tab is saved too (not blank) can be restored.
                split: self
                    .splits
                    .iter()
                    .find(|s| s.left == t.id && self.get(s.right).is_some_and(|r| !r.url.is_empty()))
                    .map(|s| s.ratio),
            })
            .collect();
        let groups = self.groups.iter().filter(|g| tabs.iter().any(|t| t.group == Some(g.id))).cloned().collect();
        (tabs, groups, self.closed.iter().cloned().collect())
    }

    /// Live views keyed by tab (diagnostics).
    pub fn live_views(&self) -> HashMap<TabId, ViewId> {
        self.tabs.iter().filter_map(|t| t.view.map(|v| (t.id, v))).collect()
    }
}

#[cfg(test)]
mod tests;
