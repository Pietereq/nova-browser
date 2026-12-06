// UI state of the browser shell. Tabs, workspaces, groups, history and bookmarks live in Rust; the UI renders
// snapshots (`browser://tabs`) and turns user intents into IPC calls.
import * as api from "./api";
import type { AppInfo } from "./bindings/AppInfo";
import type { Appearance } from "./bindings/Appearance";
import type { ImportedTheme } from "./bindings/ImportedTheme";
import type { BrowserEvent } from "./bindings/BrowserEvent";
import type { BrowserSnapshot } from "./bindings/BrowserSnapshot";
import type { CssRect } from "./bindings/CssRect";
import type { ExtensionView } from "./bindings/ExtensionView";
import type { PendingInstall } from "./bindings/PendingInstall";
import type { GroupInfo } from "./bindings/GroupInfo";
import type { HistoryCommand } from "./bindings/HistoryCommand";
import type { PageCapture } from "./bindings/PageCapture";
import type { PaneInfo } from "./bindings/PaneInfo";
import type { Profile } from "./bindings/Profile";
import type { Settings } from "./bindings/Settings";
import type { SplitInfo } from "./bindings/SplitInfo";
import type { Suggestion } from "./bindings/Suggestion";
import type { TabInfo } from "./bindings/TabInfo";
import type { TabShortcut } from "./bindings/TabShortcut";
import type { VaultStatus } from "./bindings/VaultStatus";
import type { Workspace } from "./bindings/Workspace";
import type { Download } from "./bindings/Download";
import type { DownloadChange } from "./bindings/DownloadChange";
import type { ReaderDoc } from "./bindings/ReaderDoc";
import { fileName } from "./downloads";
import { LookHistory, lookOf, sameLook, scheduledMode } from "./look";
import { blockMessage } from "./messages";
import { chordLabel, chordsOf, shortcutFor, type KeyId } from "./shortcuts";
import { resolve, type Mode, type Palette } from "./themes";

export type OverlayKind =
  | "settings"
  | "flyout"
  | "history"
  | "bookmarks"
  | "menu"
  | "suggest"
  | "tabsearch"
  | "workspace"
  | "import"
  | "passwords"
  | "logins"
  | "vault"
  | "shield"
  | "extmenu"
  | "extconsent"
  | "extensions"
  | "palette"
  | "downloads"
  | "reader"
  | "customize"
  | "appmenu"
  | "bmfolder";

export type Notice = {
  kind: "error" | "info";
  text: string;
  /** Optional button; notices with an action stay until the user acts or dismisses them. */
  action?: { label: string; run: () => unknown };
};

/** What a context menu was opened for. */
export type MenuTarget =
  | { kind: "tab"; tab: number; x: number; y: number }
  | { kind: "group"; group: string; x: number; y: number };

/** Workspace editor: a new workspace, or an existing one. */
export type WorkspaceEdit = { mode: "create" } | { mode: "edit"; id: string };

export const GROUP_COLORS = ["#ff6b81", "#e0a43b", "#3fb68b", "#4aa3df", "#7c6cff", "#b36ad9", "#8b97a9"];

const ZERO: CssRect = { x: 0, y: 0, width: 0, height: 0 };

/** Resolves after Svelte flushed and the browser presented two more frames. */
function painted(): Promise<void> {
  return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
}

class Shell {
  info = $state<AppInfo | null>(null);
  settings = $state<Settings | null>(null);
  profiles = $state<Profile[]>([]);
  /** Tabs of every workspace (tab search); `tabs` is the current workspace's. */
  allTabs = $state<TabInfo[]>([]);
  activeId = $state<number | null>(null);
  currentWorkspace = $state<string | null>(null);
  workspaces = $state<Workspace[]>([]);
  groups = $state<GroupInfo[]>([]);
  canReopen = $state(false);
  activeBookmarked = $state(false);
  notice = $state<Notice | null>(null);
  overlay = $state<OverlayKind | null>(null);
  /** True while the shortcut editor records a chord (D-028): no key may run a shortcut or close a panel then. */
  recordingKeys = $state(false);
  /** Page snapshots painted under an overlay (two in a split view). */
  snapshots = $state<PageCapture[]>([]);
  /** The content area when the snapshots were taken: they follow it if the layout changes underneath (D-033). */
  snapshotBase = $state<CssRect>(ZERO);
  /** The hidden sidebar is slid out beside the page (D-033): the page moves over and keeps running. */
  peek = $state(false);
  /** Splits of every workspace, and where the pages of the shown split are (empty: one page shown). */
  splits = $state<SplitInfo[]>([]);
  panes = $state<PaneInfo[]>([]);
  /** Content area (CSS px) as last reported to Rust. */
  contentRect = $state<CssRect>(ZERO);
  systemDark = $state(true);
  /** Incremented to ask the address bar to take focus. */
  focusAddressTick = $state(0);
  /** Context menu: what for and where (CSS px). */
  menu = $state<MenuTarget | null>(null);
  workspaceEdit = $state<WorkspaceEdit | null>(null);
  /** Address-bar suggestions and the anchor rectangle of the field. */
  /** Address bar rows: the typed text itself first (kind "typed", D-035), then bookmarks and history. */
  suggestions = $state<(Omit<Suggestion, "kind"> & { kind: Suggestion["kind"] | "typed" })[]>([]);
  suggestIndex = $state(-1);
  suggestAnchor = $state<CssRect>(ZERO);
  /** Password vault state (D-020); refreshed when a vault view opens and on lock events. */
  vault = $state<VaultStatus>({ exists: false, unlocked: false, waitSeconds: 0 });
  /** Runs after the "vault" dialog unlocked or created the vault (e.g. saving an offered login). */
  afterUnlock: (() => unknown) | null = null;
  /** Where the login list opens (under the address bar). */
  loginsAnchor = $state<CssRect>(ZERO);
  /** Blocked requests on the active tab's page (D-021), pushed by Rust; `tab` says which tab it belongs to. */
  blocked = $state<{ tab: number; n: number }>({ tab: -1, n: 0 });
  /** Bumped on `adblock://status` so open views reload the list state. */
  adblockTick = $state(0);
  /** Settings section to scroll to when the panel opens (cleared by the panel). */
  settingsFocus = $state<"adblock" | "updates" | null>(null);
  /** Where the "⋯" menu opens (D-031). */
  appMenuAnchor = $state<CssRect>(ZERO);
  /** Bookmarks bar folder menu: which folder and where (D-031). */
  bmFolder = $state<{ id: string; anchor: CssRect } | null>(null);
  /** The bookmarks bar has nothing to show: it then takes no room (D-032). */
  bookmarksBarEmpty = $state(true);
  /** Bumped when bookmarks may have changed, so the bookmarks bar reloads. */
  bookmarksTick = $state(0);
  /** Last update check (D-030). */
  update = $state<import("./bindings/UpdateInfo").UpdateInfo | null>(null);

  /** Extensions of the active profile (D-022), reloaded on `extensions://changed` and on profile change. */
  extensions = $state<ExtensionView[]>([]);
  /** Profile the list above belongs to. */
  extProfile = $state<string | null>(null);
  /** A native extension popup is open above the UI. */
  extPopup = $state(false);
  /** The consent screen's install, and the overlay to go back to afterwards. */
  pendingInstall = $state<PendingInstall | null>(null);
  #extSeq = 0;
  #popupId: string | null = null;
  #popupClosedAt = 0;

  #overlaySeq = 0;

  /** Reading mode document of a tab (D-024), shown while the overlay is "reader". */
  reader = $state<{ tab: number; url: string; doc: ReaderDoc } | null>(null);
  readerBusy = $state(false);

  /** Downloads of the active profile (D-024), newest first; kept current by `downloads://changed`. */
  downloads = $state<Download[]>([]);
  #dlProfile: string | null = null;
  activeDownloads = $derived(this.downloads.filter((d) => d.status === "in_progress"));
  /** A download started since NOVA was opened: the top bar keeps its downloads button until restart (D-032). */
  #sessionStart = Date.now() / 1000 - 5;
  recentDownload = $derived(this.downloads.some((d) => d.startedAt >= this.#sessionStart));
  /** 0..1 over the running downloads that know their size; null when none does. */
  downloadProgress = $derived.by(() => {
    const known = this.activeDownloads.filter((d) => d.total);
    if (!known.length) return null;
    const total = known.reduce((n, d) => n + (d.total ?? 0), 0);
    return total ? known.reduce((n, d) => n + d.received, 0) / total : null;
  });

  /** Mode and palette as shown (D-023); null until settings are loaded. */
  #look = $derived.by(() => {
    if (!this.settings) return null;
    const look = resolve(this.settings.appearance, this.systemDark);
    // D-028: the accent can follow the colour of the active workspace, so each workspace is recognisable at a glance.
    const own = this.settings.appearance.workspaceAccent ? this.workspace?.color : undefined;
    return own && /^#[0-9a-f]{6}$/i.test(own) ? { ...look, palette: { ...look.palette, accent: own } } : look;
  });
  theme = $derived<Mode>(this.#look?.mode ?? "dark");
  palette = $derived<Palette | null>(this.#look?.palette ?? null);
  layout = $derived(this.settings?.appearance.layout ?? "vertical");
  /** Tabs in a strip across the top, no sidebar (D-035). */
  tabsTop = $derived(this.layout === "tabs");
  /** A top bar with navigation and the address field (the top bar and tabs-on-top layouts). */
  hasTopBar = $derived(this.layout !== "vertical");
  backdrop = $derived(this.settings?.appearance.backdrop ?? "solid");
  captionPlacement = $derived(this.settings?.appearance.captionPlacement ?? "abovePage");
  /** Window width in CSS px (adaptive layout, D-027). */
  windowWidth = $state(typeof window === "undefined" ? 1280 : window.innerWidth);
  /** The user expanded the sidebar although the window is below the auto-collapse width. */
  autoExpand = $state(false);
  autoCollapsed = $derived.by(() => {
    const below = this.settings?.arrangement.autoCollapseBelow ?? 0;
    return below > 0 && this.windowWidth < below && !this.autoExpand;
  });
  collapsed = $derived((this.settings?.sidebar.collapsed ?? false) || this.autoCollapsed);
  focusMode = $derived(this.settings?.arrangement.focusMode ?? false);
  /** Sidebar hidden until the pointer reaches the window edge (D-029, "Zen"); not in focus mode. */
  autoHide = $derived((this.settings?.sidebar.autoHide ?? false) && !this.focusMode && this.settings?.appearance.layout !== "tabs");
  /** Caption buttons as Windows buttons or as three coloured dots on the left (D-029). */
  macCaptions = $derived(this.settings?.appearance.captionStyle === "mac");
  sidebarOrder = $derived(this.settings?.arrangement.sidebarOrder ?? ["navigation", "address", "tabs", "workspaces", "footer"]);
  /** The top bar at the bottom of the window (D-027); not with tabs on top, whose strip stays at the top. */
  barBottom = $derived(this.settings?.arrangement.barPosition === "bottom" && this.settings?.appearance.layout !== "tabs");
  /** Interface background image as a data URL (D-027), loaded when the image fill is on. */
  backgroundUrl = $state<string | null>(null);
  /** The "Dostosuj" section to open next (D-035: the new tab page's own button opens "Nowa karta"). */
  customizeSection = $state<string | null>(null);
  #lookHistory = new LookHistory();
  /** Bumped when the undo/redo stacks change (they are not reactive themselves). */
  lookSteps = $state({ undo: 0, redo: 0 });
  sidebarWidth = $derived(this.settings?.sidebar.width ?? 260);
  sidebarRight = $derived(this.settings?.appearance.sidebarSide === "right");
  /** Visibility of buttons and sections (D-026); defaults to shown until settings load. */
  show = $derived(this.settings?.toolbar ?? null);
  tabs = $derived(this.allTabs.filter((t) => t.workspaceId === this.currentWorkspace));
  /** The active tab (there is always one once loaded). */
  page = $derived(this.tabs.find((t) => t.id === this.activeId) ?? null);
  workspace = $derived(this.workspaces.find((w) => w.id === this.currentWorkspace) ?? null);
  /** Profile of the current workspace: new tabs, history, bookmarks and suggestions use it. */
  activeProfile = $derived(
    this.profiles.find((p) => p.id === (this.page?.profileId ?? this.workspace?.profileId)) ?? null,
  );
  pinned = $derived(this.tabs.filter((t) => t.pinned));
  unpinned = $derived(this.tabs.filter((t) => !t.pinned));
  currentGroups = $derived(this.groups.filter((g) => g.workspaceId === this.currentWorkspace));

  async init(): Promise<void> {
    window.addEventListener("resize", () => {
      this.windowWidth = window.innerWidth;
      const below = this.settings?.arrangement.autoCollapseBelow ?? 0;
      if (this.autoExpand && (below === 0 || this.windowWidth >= below)) this.autoExpand = false;
    });
    window.setInterval(() => void this.applySchedule(), 30_000);
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    this.systemDark = mq.matches;
    mq.addEventListener("change", (e) => (this.systemDark = e.matches));
    await api.onTabs((s) => this.#apply(s));
    await api.onBrowserEvent((e) => this.#onEvent(e));
    await api.onVaultLocked(() => {
      this.vault = { ...this.vault, unlocked: false };
      if (this.overlay === "passwords" || this.overlay === "logins") void this.closeOverlay();
    });
    await api.onAdblockCount((tab, n) => (this.blocked = { tab, n }));
    await api.onAdblockStatus(() => this.adblockTick++);
    await api.onExtensionsChanged(() => void this.loadExtensions());
    await api.onDownload((c) => this.#onDownload(c));
    await api.onWindowActive((active) => {
      if (active) delete document.documentElement.dataset.inactive;
      else document.documentElement.dataset.inactive = "";
    });
    await api.onUpdate((u) => {
      this.update = u;
      this.notice = {
        kind: "info",
        text: `Dostępna jest NOVA ${u.latest} (masz ${u.current}).`,
        action: { label: "Zaktualizuj", run: () => this.openSettings("updates") },
      };
    });
    await api.onExtensionPopup((open) => {
      if (!open && this.extPopup) this.#popupClosedAt = performance.now();
      this.extPopup = open;
    });
    await api.onSaveOffer((o) => {
      const what = o.username ? `${o.site} (${o.username})` : o.site;
      this.notice = {
        kind: "info",
        text: o.update ? `Zaktualizować zapisane hasło do ${what}?` : `Zapisać hasło do ${what} w sejfie NOVA?`,
        action: { label: o.update ? "Zaktualizuj" : "Zapisz", run: () => this.saveOffered(o.id) },
      };
    });
    try {
      const [info, settings, profiles, snap] = await Promise.all([
        api.appInfo(),
        api.settingsGet(),
        api.profilesList(),
        api.browserState(),
      ]);
      this.info = info;
      this.settings = settings;
      this.profiles = profiles;
      this.#apply(snap);
      void this.loadExtensions();
      void this.loadDownloads();
      void this.loadBackground();
      void this.applySchedule();
      if (info.safeMode) {
        this.notice = {
          kind: "info",
          text: "Tryb awaryjny: domyślny wygląd, własny CSS wyłączony. Twój wygląd wróci po zwykłym uruchomieniu NOVA.",
          action: { label: "Zachowaj domyślny wygląd", run: () => this.resetLookForGood() },
        };
      } else if (info.settingsRecovered) {
        this.notice = { kind: "error", text: "Zapisane ustawienia były nieczytelne. Używam domyślnych." };
      } else if (info.crashRecovered) {
        this.notice = {
          kind: "info",
          text: "NOVA nie została poprawnie zamknięta. Przywrócono karty.",
          action: { label: "Zacznij od pustej", run: () => this.startFresh() },
        };
      }
    } catch (e) {
      this.#fail(e);
    }
    await api.uiReady();
  }

  #apply(s: BrowserSnapshot) {
    if (this.extPopup && s.activeId !== this.activeId) void this.closeExtPopup();
    this.allTabs = s.tabs;
    this.activeId = s.activeId;
    this.currentWorkspace = s.currentWorkspace;
    this.workspaces = s.workspaces;
    this.groups = s.groups;
    this.canReopen = s.canReopen;
    this.activeBookmarked = s.activeBookmarked;
    this.splits = s.splits;
    this.panes = s.panes;
    if (this.extProfile !== null && this.activeProfile && this.activeProfile.id !== this.extProfile) void this.loadExtensions();
    // Reading mode belongs to one page: switching tabs or navigating away closes it.
    if (this.overlay === "reader" && this.reader && (this.page?.id !== this.reader.tab || this.page?.url !== this.reader.url)) {
      void this.closeOverlay();
    }
    if (this.#dlProfile !== null && this.activeProfile && this.activeProfile.id !== this.#dlProfile) void this.loadDownloads();
  }

  /** The split a tab belongs to. */
  splitOf(id: number): SplitInfo | undefined {
    return this.splits.find((s) => s.left === id || s.right === id);
  }

  /** Shows a failed call's message. */
  showError(e: unknown) {
    this.#fail(e);
  }

  #fail(e: unknown) {
    this.notice = { kind: "error", text: api.toApiError(e).message };
  }

  #onEvent(e: BrowserEvent) {
    switch (e.kind) {
      case "blocked":
        if (e.tab === this.activeId) this.notice = { kind: "info", text: blockMessage(e.reason) };
        break;
      case "createFailed":
        this.notice = { kind: "error", text: "Nie udało się utworzyć widoku strony. Spróbuj wpisać adres ponownie." };
        break;
      case "ui":
        void this.uiAction(e.action);
        break;
    }
  }

  async #call(p: Promise<unknown>) {
    try {
      await p;
    } catch (e) {
      this.#fail(e);
    }
  }

  // ---- tabs ----

  /** Address bar submit: load in the active tab (a blank tab gets its first page). */
  async go(input: string): Promise<void> {
    if (!input.trim()) return;
    this.notice = null;
    if (this.activeId === null) await this.#call(api.tabNew(input, false));
    else await this.#call(api.tabNavigate(this.activeId, input));
  }

  /** Opens `input` in a new tab of the current workspace (middle click on bookmarks, history). */
  openInNewTab(input: string, background = false) {
    return this.#call(api.tabNew(input, background));
  }

  /** Opens "Dostosuj", optionally at one of its sections (D-035). */
  openCustomize(section: string | null = null) {
    this.customizeSection = section;
    return this.switchOverlay("customize");
  }

  newTab() {
    return this.#call(api.tabNew(null, false));
  }

  /** Activates a tab; a tab of another workspace (tab search) switches to that workspace. */
  activate(id: number) {
    if (id !== this.activeId) return this.#call(api.tabActivate(id));
  }

  /** Tabs being closed by the user: only these leave the list with an animation (not on a workspace switch). */
  closing = new Set<number>();

  close(id: number) {
    this.closing.add(id);
    setTimeout(() => this.closing.delete(id), 2000);
    return this.#call(api.tabClose(id));
  }

  /** "Wyczyść" (D-032, as in Zen and Arc): closes the unpinned tabs of this workspace; the notice can undo it. */
  async clearUnpinned() {
    const ids = this.unpinned.map((t) => t.id);
    if (!ids.length) return;
    for (const id of ids) await this.close(id);
    const n = ids.length;
    this.notice = {
      kind: "info",
      text: n === 1 ? "Zamknięto 1 kartę." : `Zamknięto karty: ${n}.`,
      action: {
        label: "Cofnij",
        run: async () => {
          this.notice = null;
          for (let i = 0; i < n; i++) await this.reopenClosed();
        },
      },
    };
  }

  /** Settings, scrolled to one part. */
  async openSettings(focus: "adblock" | "updates") {
    this.settingsFocus = focus;
    await this.openOverlay("settings");
  }

  /** Sound on or off for a tab's page (D-029). */
  toggleMute(t: { id: number; muted: boolean }) {
    return this.#call(api.tabSetMuted(t.id, !t.muted));
  }

  /** The page address to the clipboard, with a short confirmation. */
  async copyUrl(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      this.notice = { kind: "info", text: "Skopiowano adres strony." };
    } catch {
      this.notice = { kind: "error", text: "Nie udało się skopiować adresu." };
    }
  }

  /** Length of an interface animation in ms (D-029): follows the animation settings and reduced motion. */
  motionMs(base = 180): number {
    const a = this.settings?.appearance;
    if (a && !a.animations) return 0;
    if (typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches) return 0;
    return base * (a?.animationSpeed === "fast" ? 0.5 : a?.animationSpeed === "slow" ? 2 : 1);
  }

  /** Moves a tab to `index` (within the current workspace) and into `group` (null: no group). */
  move(id: number, index: number, group: string | null = null) {
    return this.#call(api.tabMove(id, index, group));
  }

  setPinned(id: number, pinned: boolean) {
    return this.#call(api.tabSetPinned(id, pinned));
  }

  reopenClosed() {
    return this.#call(api.tabShortcut({ kind: "reopenClosedTab" }));
  }

  history(action: HistoryCommand) {
    if (this.activeId !== null) return this.#call(api.tabHistory(this.activeId, action));
  }

  tabShortcut(s: TabShortcut) {
    return this.#call(api.tabShortcut(s));
  }

  async toggleBookmark() {
    if (!this.page?.url) return;
    try {
      const now = await api.bookmarkToggleActive();
      this.bookmarksTick++;
      this.notice = { kind: "info", text: now ? "Dodano do zakładek." : "Usunięto z zakładek." };
    } catch (e) {
      this.#fail(e);
    }
  }

  openDevTools(tab: number) {
    return this.#call(api.tabDevtools(tab));
  }

  /** Crash notice action: close every restored tab and start with one blank tab. */
  async startFresh() {
    this.notice = null;
    await this.#call(api.sessionStartFresh());
  }

  // ---- workspaces (D-017) ----

  switchWorkspace(id: string) {
    if (id !== this.currentWorkspace) return this.#call(api.workspaceSwitch(id));
  }

  async createWorkspace(name: string, profileId: string, color: string, icon: string): Promise<boolean> {
    try {
      const w = await api.workspaceCreate(name, profileId, color, icon.trim() || null);
      await api.workspaceSwitch(w.id);
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  async updateWorkspace(id: string, patch: { name?: string; color?: string; icon?: string }): Promise<boolean> {
    try {
      await api.workspaceUpdate(id, patch);
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  async deleteWorkspace(id: string): Promise<boolean> {
    try {
      await api.workspaceDelete(id);
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  async moveTabToWorkspace(tab: number, workspace: string) {
    const target = this.workspaces.find((w) => w.id === workspace);
    try {
      const reopened = await api.tabMoveToWorkspace(tab, workspace);
      if (reopened && target) {
        this.notice = {
          kind: "info",
          text: `Strona otwarta ponownie w obszarze „${target.name}” (inny profil: bez jego logowań i ciasteczek).`,
        };
      }
    } catch (e) {
      this.#fail(e);
    }
  }

  async openWorkspaceEditor(edit: WorkspaceEdit) {
    // The profile list may have changed elsewhere (settings panel, another code path): refresh it first.
    this.profiles = await api.profilesList().catch(() => this.profiles);
    this.workspaceEdit = edit;
    await this.openOverlay("workspace");
  }

  // ---- groups ----

  /** New group from one tab, coloured with the first colour not yet used in this workspace. */
  async groupTab(tab: number) {
    const used = new Set(this.currentGroups.map((g) => g.color));
    const color = GROUP_COLORS.find((c) => !used.has(c)) ?? GROUP_COLORS[0]!;
    await this.#call(api.groupCreate([tab], "", color));
  }

  updateGroup(id: string, patch: { name?: string; color?: string; collapsed?: boolean }) {
    return this.#call(api.groupUpdate(id, patch));
  }

  setTabGroup(tab: number, group: string | null) {
    return this.#call(api.tabSetGroup(tab, group));
  }

  ungroup(id: string) {
    return this.#call(api.groupUngroup(id));
  }

  closeGroup(id: string) {
    return this.#call(api.groupClose(id));
  }

  // ---- split view (D-018) ----

  splitWith(tab: number, withTab: number | null) {
    return this.#call(api.splitCreate(tab, withTab));
  }

  endSplit(tab: number) {
    return this.#call(api.splitEnd(tab));
  }

  setSplitRatio(tab: number, ratio: number) {
    return this.#call(api.splitSetRatio(tab, Math.round(ratio)));
  }

  // ---- keyboard ----

  async uiAction(action: "focusAddress" | "bookmark" | "history" | "searchTabs" | "passwords" | "palette" | "downloads" | "reader" | "devtools" | "focusMode") {
    if (action === "focusMode") await this.toggleFocusMode();
    else if (action === "focusAddress") {
      if (this.overlay && this.overlay !== "suggest") await this.closeOverlay();
      this.focusAddressTick++;
    } else if (action === "bookmark") await this.toggleBookmark();
    else if (action === "searchTabs") await this.switchOverlay("tabsearch");
    else if (action === "palette") await this.switchOverlay("palette");
    else if (action === "downloads") await this.switchOverlay("downloads");
    else if (action === "reader") await this.openReader();
    else if (action === "devtools") {
      if (this.activeId !== null) await this.openDevTools(this.activeId);
    }
    else if (action === "passwords") await this.openLogins(null);
    else await this.switchOverlay("history");
  }

  /** " (Ctrl+D)": the current shortcut of a command for tooltips, or "" when it has none (D-028). */
  keyHint(id: KeyId): string {
    const label = this.keyLabel(id);
    return label ? ` (${label})` : "";
  }

  /** "Ctrl+D", or "" when the command has no shortcut. */
  keyLabel(id: KeyId): string {
    const c = chordsOf(this.settings?.keys, id)[0];
    return c ? chordLabel(c) : "";
  }

  /** Window-level keydown while the UI has focus. */
  onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || this.recordingKeys) return; // the shortcut editor is recording: the keys are its own
    const s = shortcutFor(e, this.settings?.keys);
    if (!s) return;
    e.preventDefault();
    if ("tab" in s) void this.tabShortcut(s.tab);
    else if (s.ui === "reload") void this.history("reload");
    else if (s.ui === "back") void this.history("back");
    else if (s.ui === "forward") void this.history("forward");
    else void this.uiAction(s.ui);
  }

  // ---- layout ----

  /** D-035: one placement call at a time. While one runs, only the newest rectangle waits; during an animation the
   * page then follows the latest frame instead of working through a queue of old ones (it lagged and jumped). */
  #rectBusy = false;
  #rectNext: CssRect | null = null;

  setContentRect(rect: CssRect) {
    this.contentRect = rect;
    if (this.overlay) return;
    if (this.#rectBusy) {
      this.#rectNext = rect;
      return;
    }
    this.#rectBusy = true;
    void api
      .contentSetRect(rect)
      .catch((e) => this.#fail(e))
      .finally(() => {
        this.#rectBusy = false;
        const next = this.#rectNext;
        this.#rectNext = null;
        if (next && !this.overlay) this.setContentRect(next);
      });
  }

  async updateSettings(patch: api.SettingsPatch): Promise<void> {
    try {
      this.settings = await api.settingsUpdate(patch);
    } catch (e) {
      this.#fail(e);
    }
  }

  // ---- look (D-027) ----

  /** A look change that can be undone (the Dostosuj drawer and the palette use this). */
  async updateLook(patch: api.SettingsPatch): Promise<void> {
    if (!this.settings) return;
    const before = lookOf(this.settings);
    try {
      this.settings = await api.settingsUpdate(patch);
    } catch (e) {
      this.#fail(e);
      return;
    }
    if (!sameLook(before, lookOf(this.settings))) this.#recordLook(before);
    if (this.wantsBackground && !this.backgroundUrl) void this.loadBackground();
  }

  /** Replaces the whole look (a setup, a file, a reset) as one undoable step. */
  async replaceLook(run: () => Promise<Settings | null>): Promise<boolean> {
    if (!this.settings) return false;
    const before = lookOf(this.settings);
    const next = await run();
    if (!next) return false;
    this.settings = next;
    if (!sameLook(before, lookOf(next))) this.#recordLook(before);
    void this.loadBackground();
    return true;
  }

  #recordLook(before: ReturnType<typeof lookOf>) {
    this.#lookHistory.push(before);
    this.lookSteps = { undo: this.#lookHistory.undo.length, redo: this.#lookHistory.redo.length };
  }

  async #stepLook(dir: "back" | "forward") {
    if (!this.settings) return;
    const target = this.#lookHistory[dir](lookOf(this.settings));
    this.lookSteps = { undo: this.#lookHistory.undo.length, redo: this.#lookHistory.redo.length };
    if (!target) return;
    try {
      this.settings = await api.settingsUpdate(target);
    } catch (e) {
      this.#fail(e);
    }
  }
  undoLook = () => this.#stepLook("back");
  redoLook = () => this.#stepLook("forward");

  async resetLookForGood() {
    this.notice = null;
    await this.replaceLook(() => api.lookReset());
  }

  async toggleFocusMode() {
    await this.updateLook({ arrangement: { focusMode: !this.focusMode } });
  }

  /** Sidebar button: in the auto-collapsed state it expands for now instead of changing the setting. */
  async toggleSidebar() {
    // A hidden sidebar is shown above the page for now (the shortcut works like the window edge).
    if (this.autoHide) {
      this.peek = !this.peek;
      return;
    }
    if (this.autoCollapsed || this.autoExpand) {
      this.autoExpand = !this.autoExpand;
      return;
    }
    await this.updateSettings({ sidebar: { collapsed: !this.collapsed } });
  }

  /** The top bar's sidebar button (D-031): hides the pinned sidebar, or pins the hidden one. */
  async toggleSidebarPinned() {
    if (this.autoHide) return this.pinSidebar();
    this.peek = false;
    await this.updateLook({ sidebar: { autoHide: true } });
  }

  async openAppMenu(anchor: CssRect) {
    this.appMenuAnchor = anchor;
    await this.switchOverlay("appmenu");
  }

  async openBookmarkFolder(id: string, anchor: CssRect) {
    if (this.overlay === "bmfolder" && this.bmFolder?.id === id) return this.closeOverlay();
    this.bmFolder = { id, anchor };
    if (this.overlay) await this.closeOverlay();
    await this.openOverlay("bmfolder");
  }

  /** Hidden sidebar → always shown (the pin in the floating sidebar). */
  async pinSidebar() {
    if (this.overlay === "flyout") await this.closeOverlay();
    this.peek = false;
    await this.updateLook({ sidebar: { autoHide: false, collapsed: false } });
  }

  /** The picked image is used by the window fill or the new tab page (D-035). */
  get wantsBackground(): boolean {
    return this.settings?.appearance.chromeFill === "image" || this.settings?.newTab.background === "image";
  }

  async loadBackground() {
    if (!this.wantsBackground) return;
    try {
      this.backgroundUrl = await api.lookBackgroundGet();
    } catch {
      this.backgroundUrl = null;
    }
  }

  /** Light/dark by time of day (D-027): stored like a manual change so the window backdrop follows. */
  async applySchedule() {
    const a = this.settings?.appearance;
    if (!a?.schedule.enabled || a.preset === "custom") return;
    const want = scheduledMode(a.schedule, new Date());
    if (a.theme !== want) await this.updateSettings({ appearance: { theme: want } });
  }

  /** Live preview while a colour picker or slider moves (no IPC); `updateSettings` stores the final value. */
  previewAppearance(patch: Partial<Appearance>) {
    if (this.settings) this.settings = { ...this.settings, appearance: { ...this.settings.appearance, ...patch } };
  }

  /** Applies an imported theme as the custom theme. */
  async applyImportedTheme(t: ImportedTheme) {
    await this.updateSettings({
      appearance: { preset: "custom", customTheme: t.theme, ...(t.accent ? { accentColor: t.accent } : {}) },
    });
    this.notice = { kind: "info", text: `Zastosowano motyw „${t.theme.name}”.` };
  }

  async createProfile(name: string): Promise<boolean> {
    try {
      this.profiles = [...this.profiles, await api.profileCreate(name)];
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  /** Renames and/or recolours a profile; returns false (and shows the error) when it failed. */
  async editProfile(id: string, name: string, color: string): Promise<boolean> {
    const before = this.profiles.find((p) => p.id === id);
    if (!before) return false;
    try {
      let p = before;
      if (name.trim() !== before.name) p = await api.profileRename(id, name);
      if (color !== before.color) p = await api.profileSetColor(id, color);
      this.profiles = this.profiles.map((x) => (x.id === id ? p : x));
      return true;
    } catch (e) {
      this.#fail(e);
      return false;
    }
  }

  async deleteProfile(id: string): Promise<void> {
    try {
      await api.profileDelete(id);
      this.profiles = this.profiles.filter((p) => p.id !== id);
    } catch (e) {
      this.#fail(e);
    }
  }

  // ---- overlays (D-014) ----

  /**
   * Shows UI above the page: snapshot the page, paint the snapshot where the page is, then hide the native
   * view so HTML can draw on top. Closing reverses the order, so nothing flashes.
   */
  async openOverlay(kind: OverlayKind): Promise<void> {
    if (this.overlay === kind) return;
    if (this.extPopup) await this.closeExtPopup();
    const seq = ++this.#overlaySeq;
    if (!this.overlay) {
      try {
        const caps = await api.contentCapture();
        if (seq !== this.#overlaySeq) return;
        if (caps.length) {
          this.snapshots = caps;
          this.snapshotBase = { ...this.contentRect };
          await painted();
        }
      } catch {
        this.snapshots = []; // no snapshot (page still loading): hide the page anyway
      }
      if (seq !== this.#overlaySeq) return;
      await api.contentSetOverlay(true).catch((e) => this.#fail(e));
    }
    if (seq !== this.#overlaySeq) return;
    this.overlay = kind;
  }

  /** Opens `kind`, replacing another overlay; pressing the shortcut again closes it. */
  async switchOverlay(kind: OverlayKind): Promise<void> {
    if (this.overlay === kind) return this.closeOverlay();
    if (this.overlay === "suggest") await this.dismissSuggestions();
    return this.openOverlay(kind);
  }

  async closeOverlay(): Promise<void> {
    if (!this.overlay) return;
    // Leaving the consent screen without an answer declines the install (its staged files are deleted).
    if (this.overlay === "extconsent" && this.pendingInstall) {
      const token = this.pendingInstall.token;
      this.pendingInstall = null;
      void api.extConfirm(token, false).catch(() => undefined);
    }
    ++this.#overlaySeq;
    if (this.overlay === "bookmarks" || this.overlay === "import") this.bookmarksTick++;
    this.overlay = null;
    this.menu = null;
    this.bmFolder = null;
    this.workspaceEdit = null;
    this.suggestions = [];
    this.suggestIndex = -1;
    if (this.contentRect.width > 0) await api.contentSetRect(this.contentRect).catch(() => undefined);
    await api.contentSetOverlay(false).catch((e) => this.#fail(e));
    await painted();
    this.snapshots = [];
  }

  async openMenu(target: MenuTarget) {
    this.menu = target;
    await this.openOverlay("menu");
  }

  // ---- password vault (D-020) ----

  async refreshVault(): Promise<VaultStatus> {
    try {
      this.vault = await api.vaultStatus();
    } catch (e) {
      this.#fail(e);
    }
    return this.vault;
  }

  /** Opens the vault dialog (create / unlock); `then` runs once it is unlocked. */
  async unlockVault(then: (() => unknown) | null = null) {
    this.afterUnlock = then;
    await this.refreshVault();
    await this.switchOverlay("vault");
  }

  /** Called by the vault dialog when the vault is open. */
  async vaultOpened() {
    await this.refreshVault();
    const next = this.afterUnlock;
    this.afterUnlock = null;
    await this.closeOverlay();
    await next?.();
  }

  /** The key icon / Ctrl+Shift+L: logins for this page. On pages that are not web sites: the passwords panel. */
  async openLogins(anchor: CssRect | null) {
    const url = this.page?.url ?? "";
    if (!/^https?:/i.test(url)) return this.switchOverlay("passwords");
    if (anchor) this.loginsAnchor = anchor;
    await this.refreshVault();
    await this.switchOverlay("logins");
  }

  async saveOffered(id: string) {
    try {
      await api.vaultSaveOffer(id, true);
      this.notice = { kind: "info", text: "Hasło zapisane w sejfie." };
    } catch (e) {
      const err = api.toApiError(e);
      if (err.code === "locked") await this.unlockVault(() => this.saveOffered(id));
      else this.#fail(e);
    }
  }

  async lockVault() {
    await this.#call(api.vaultLock());
    await this.refreshVault();
  }

  // ---- ad blocking (D-021) ----

  /** The shield popover under the address bar (shares the login list's anchor). */
  async openShield(anchor: CssRect) {
    this.loginsAnchor = anchor;
    await this.switchOverlay("shield");
  }

  /** Turns blocking off or on for the active tab's site, then reloads the page so the change applies. */
  async setSiteBlocking(allowed: boolean) {
    try {
      await api.adblockSetSite(allowed);
      await this.closeOverlay();
      await this.history("reload");
    } catch (e) {
      this.#fail(e);
    }
  }


  // ---- reading mode (D-024) ----

  async openReader() {
    const tab = this.page;
    if (!tab?.url || this.readerBusy) return;
    if (this.overlay === "reader") return this.closeOverlay();
    this.readerBusy = true;
    try {
      const doc = await api.tabReader(tab.id);
      this.reader = { tab: tab.id, url: tab.url, doc };
      await this.switchOverlay("reader");
    } catch (e) {
      const err = api.toApiError(e);
      this.notice = { kind: err.code === "validation" ? "info" : "error", text: err.message };
    } finally {
      this.readerBusy = false;
    }
  }

  // ---- downloads (D-024) ----

  async loadDownloads() {
    const profile = this.activeProfile?.id;
    if (!profile) return;
    try {
      const list = await api.downloadsList(profile);
      if (profile !== this.activeProfile?.id) return;
      this.downloads = list;
      this.#dlProfile = profile;
    } catch (e) {
      this.#fail(e);
    }
  }

  #onDownload(c: DownloadChange) {
    if (c.profileId !== this.#dlProfile) {
      if (c.started && c.profileId === this.activeProfile?.id) void this.loadDownloads();
      return;
    }
    const i = this.downloads.findIndex((d) => d.id === c.download.id);
    if (i >= 0) this.downloads[i] = c.download;
    else this.downloads = [c.download, ...this.downloads];
    if (c.started && this.overlay !== "downloads") {
      this.notice = {
        kind: "info",
        text: `Pobieranie: ${fileName(c.download.path)}`,
        action: { label: "Pokaż pobrane", run: () => this.switchOverlay("downloads") },
      };
    }
  }

  // ---- extensions (D-022) ----

  async loadExtensions() {
    const profile = this.activeProfile?.id;
    if (!profile) return;
    const seq = ++this.#extSeq;
    try {
      const list = await api.extList(profile);
      if (seq !== this.#extSeq) return;
      this.extensions = list;
      this.extProfile = profile;
    } catch {
      /* the list is shown again on the next change; the panel reports its own errors */
    }
  }

  pinnedExtensions = $derived(this.extensions.filter((e) => e.pinned && e.enabled && !e.broken));

  /** Opens an extension's popup under `anchor`; a second click on the same button closes it. */
  async openExtPopup(id: string, anchor: CssRect) {
    const profile = this.activeProfile?.id;
    if (!profile) return;
    // The pointerdown that closed this popup is the same click: do not reopen it.
    if (this.#popupId === id && performance.now() - this.#popupClosedAt < 400) return;
    if (this.overlay) await this.closeOverlay();
    this.#popupId = id;
    await this.#call(api.extOpenPopup(profile, id, anchor));
  }

  async closeExtPopup() {
    if (!this.extPopup) return;
    this.extPopup = false;
    this.#popupClosedAt = performance.now();
    await api.extClosePopup().catch(() => undefined);
  }

  async openExtMenu(anchor: CssRect) {
    this.loginsAnchor = anchor;
    await this.loadExtensions();
    await this.switchOverlay("extmenu");
  }

  /** Runs a prepare call and shows the consent screen with its result (null: the user cancelled a picker). */
  async prepareInstall(prepare: (profile: string) => Promise<PendingInstall | null>): Promise<string | null> {
    const profile = this.activeProfile?.id;
    if (!profile) return "Brak profilu.";
    try {
      const p = await prepare(profile);
      if (!p) return null;
      this.pendingInstall = p;
      if (this.overlay) await this.closeOverlay();
      await this.openOverlay("extconsent");
      return null;
    } catch (e) {
      return api.toApiError(e).message;
    }
  }

  /** A store link (the panel's field, the store-page button). */
  prepareStoreLink(link: string) {
    return this.prepareInstall((p) => api.extPrepareStore(p, link));
  }

  /** The consent screen's answer. */
  async confirmInstall(accept: boolean): Promise<string | null> {
    const p = this.pendingInstall;
    if (!p) return null;
    try {
      const v = await api.extConfirm(p.token, accept);
      this.pendingInstall = null;
      await this.closeOverlay();
      if (v) this.notice = { kind: "info", text: `Zainstalowano „${v.name}” ${v.version}.` };
      await this.loadExtensions();
      return null;
    } catch (e) {
      return api.toApiError(e).message;
    }
  }

  async setExtPinned(id: string, pinned: boolean) {
    const profile = this.activeProfile?.id;
    if (profile) await this.#call(api.extSetPinned(profile, id, pinned));
  }

  // ---- address-bar suggestions ----

  #suggestSeq = 0;

  async updateSuggestions(input: string, anchor: CssRect) {
    const seq = ++this.#suggestSeq;
    const profile = this.activeProfile?.id;
    if (!input.trim() || !profile) {
      this.suggestions = [];
      if (this.overlay === "suggest") await this.closeOverlay();
      return;
    }
    // D-035: the list always starts with the typed text, so it stays open while typing instead of closing and
    // reopening (each opening snapshots the page, which made typing stutter). Fast typing asks the database once.
    const typed = { kind: "typed" as const, url: input.trim(), title: input.trim() };
    if (this.overlay === "suggest") this.suggestions = [typed, ...this.suggestions.filter((s) => s.kind !== "typed")];
    await new Promise((r) => setTimeout(r, 40));
    if (seq !== this.#suggestSeq) return;
    let items: Suggestion[] = [];
    try {
      items = await api.suggest(profile, input);
    } catch {
      /* suggestions are optional; typing must keep working */
    }
    if (seq !== this.#suggestSeq) return;
    this.suggestions = [typed, ...items.filter((s) => s.url !== typed.url)];
    this.suggestIndex = -1;
    this.suggestAnchor = anchor;
    if (!this.overlay) await this.openOverlay("suggest");
  }

  async dismissSuggestions() {
    ++this.#suggestSeq;
    if (this.overlay === "suggest") await this.closeOverlay();
    this.suggestions = [];
  }
}

export const shell = new Shell();

// The debug self-test (`--selftest`) drives the real UI through this handle with `WebviewWindow::eval`.
// Only the UI webview can see it: pages run in separate content views with no access to this document.
(window as unknown as { __novaShell: Shell }).__novaShell = shell;
