// UI state of the browser shell. Tabs, history and bookmarks live in Rust; the UI renders snapshots
// (`browser://tabs`) and turns user intents into IPC calls.
import * as api from "./api";
import type { AppInfo } from "./bindings/AppInfo";
import type { BrowserEvent } from "./bindings/BrowserEvent";
import type { BrowserSnapshot } from "./bindings/BrowserSnapshot";
import type { CssRect } from "./bindings/CssRect";
import type { HistoryCommand } from "./bindings/HistoryCommand";
import type { Profile } from "./bindings/Profile";
import type { Settings } from "./bindings/Settings";
import type { Suggestion } from "./bindings/Suggestion";
import type { TabInfo } from "./bindings/TabInfo";
import type { TabShortcut } from "./bindings/TabShortcut";
import { blockMessage } from "./messages";
import { shortcutFor } from "./shortcuts";

export type OverlayKind = "settings" | "flyout" | "history" | "bookmarks" | "menu" | "suggest";

const ZERO: CssRect = { x: 0, y: 0, width: 0, height: 0 };

/** Resolves after Svelte flushed and the browser presented two more frames. */
function painted(): Promise<void> {
  return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
}

class Shell {
  info = $state<AppInfo | null>(null);
  settings = $state<Settings | null>(null);
  profiles = $state<Profile[]>([]);
  /** Profile used for new tabs. */
  profileId = $state<string | null>(null);
  tabs = $state<TabInfo[]>([]);
  activeId = $state<number | null>(null);
  canReopen = $state(false);
  activeBookmarked = $state(false);
  notice = $state<{ kind: "error" | "info"; text: string } | null>(null);
  overlay = $state<OverlayKind | null>(null);
  snapshot = $state<string | null>(null);
  snapshotRect = $state<CssRect>(ZERO);
  systemDark = $state(true);
  /** Incremented to ask the address bar to take focus. */
  focusAddressTick = $state(0);
  /** Tab context menu: which tab and where (CSS px). */
  menu = $state<{ tab: number; x: number; y: number } | null>(null);
  /** Address-bar suggestions and the anchor rectangle of the field. */
  suggestions = $state<Suggestion[]>([]);
  suggestIndex = $state(-1);
  suggestAnchor = $state<CssRect>(ZERO);

  #contentRect: CssRect | null = null;
  #overlaySeq = 0;

  theme = $derived.by(() => {
    const t = this.settings?.appearance.theme ?? "dark";
    return t === "system" ? (this.systemDark ? "dark" : "light") : t;
  });
  layout = $derived(this.settings?.appearance.layout ?? "vertical");
  backdrop = $derived(this.settings?.appearance.backdrop ?? "solid");
  captionPlacement = $derived(this.settings?.appearance.captionPlacement ?? "abovePage");
  collapsed = $derived(this.settings?.sidebar.collapsed ?? false);
  sidebarWidth = $derived(this.settings?.sidebar.width ?? 260);
  /** The active tab (there is always one once loaded). */
  page = $derived(this.tabs.find((t) => t.id === this.activeId) ?? null);
  /** Profile of the active tab: history, bookmarks and suggestions use it. */
  activeProfile = $derived(this.profiles.find((p) => p.id === (this.page?.profileId ?? this.profileId)) ?? null);
  pinned = $derived(this.tabs.filter((t) => t.pinned));
  unpinned = $derived(this.tabs.filter((t) => !t.pinned));

  async init(): Promise<void> {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    this.systemDark = mq.matches;
    mq.addEventListener("change", (e) => (this.systemDark = e.matches));
    await api.onTabs((s) => this.#apply(s));
    await api.onBrowserEvent((e) => this.#onEvent(e));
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
      this.profileId = profiles.find((p) => p.isDefault)?.id ?? null;
      this.#apply(snap);
      if (info.settingsRecovered) {
        this.notice = { kind: "error", text: "Zapisane ustawienia były nieczytelne. Używam domyślnych." };
      }
    } catch (e) {
      this.#fail(e);
    }
    await api.uiReady();
  }

  #apply(s: BrowserSnapshot) {
    this.tabs = s.tabs;
    this.activeId = s.activeId;
    this.canReopen = s.canReopen;
    this.activeBookmarked = s.activeBookmarked;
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
    if (this.activeId === null) await this.#call(api.tabNew(input, this.profileId));
    else await this.#call(api.tabNavigate(this.activeId, input));
  }

  /** Opens `input` in a new tab of the current tab's profile (middle click on bookmarks, history). */
  openInNewTab(input: string, background = false) {
    return this.#call(api.tabNew(input, this.page?.profileId ?? this.profileId, background));
  }

  newTab() {
    return this.#call(api.tabNew(null, this.profileId));
  }

  activate(id: number) {
    if (id !== this.activeId) return this.#call(api.tabActivate(id));
  }

  close(id: number) {
    return this.#call(api.tabClose(id));
  }

  move(id: number, index: number) {
    return this.#call(api.tabMove(id, index));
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

  /** Profile for new tabs; a blank active tab switches too. */
  async chooseProfile(id: string) {
    this.profileId = id;
    const p = this.page;
    if (p && !p.url && p.profileId !== id) await this.#call(api.tabSetProfile(p.id, id));
  }

  async toggleBookmark() {
    if (!this.page?.url) return;
    try {
      const now = await api.bookmarkToggleActive();
      this.notice = { kind: "info", text: now ? "Dodano do zakładek." : "Usunięto z zakładek." };
    } catch (e) {
      this.#fail(e);
    }
  }

  async uiAction(action: "focusAddress" | "bookmark" | "history") {
    if (action === "focusAddress") {
      if (this.overlay && this.overlay !== "suggest") await this.closeOverlay();
      this.focusAddressTick++;
    } else if (action === "bookmark") await this.toggleBookmark();
    else await this.openOverlay("history");
  }

  /** Window-level keydown while the UI has focus. */
  onKeydown(e: KeyboardEvent) {
    const s = shortcutFor(e);
    if (!s) return;
    e.preventDefault();
    if ("tab" in s) void this.tabShortcut(s.tab);
    else if (s.ui === "reload") void this.history("reload");
    else if (s.ui === "back") void this.history("back");
    else if (s.ui === "forward") void this.history("forward");
    else void this.uiAction(s.ui);
  }

  // ---- layout ----

  setContentRect(rect: CssRect) {
    this.#contentRect = rect;
    if (!this.overlay) void api.contentSetRect(rect).catch((e) => this.#fail(e));
  }

  async updateSettings(patch: api.SettingsPatch): Promise<void> {
    try {
      this.settings = await api.settingsUpdate(patch);
    } catch (e) {
      this.#fail(e);
    }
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

  async deleteProfile(id: string): Promise<void> {
    try {
      await api.profileDelete(id);
      this.profiles = this.profiles.filter((p) => p.id !== id);
      if (this.profileId === id) this.profileId = this.profiles.find((p) => p.isDefault)?.id ?? null;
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
    const seq = ++this.#overlaySeq;
    if (!this.overlay) {
      try {
        const url = await api.contentCapture();
        if (seq !== this.#overlaySeq) return;
        if (url && this.#contentRect) {
          this.snapshotRect = this.#contentRect;
          this.snapshot = url;
          await painted();
        }
      } catch {
        this.snapshot = null; // no snapshot (page still loading): hide the page anyway
      }
      if (seq !== this.#overlaySeq) return;
      await api.contentSetOverlay(true).catch((e) => this.#fail(e));
    }
    if (seq !== this.#overlaySeq) return;
    this.overlay = kind;
  }

  async closeOverlay(): Promise<void> {
    if (!this.overlay) return;
    ++this.#overlaySeq;
    this.overlay = null;
    this.menu = null;
    this.suggestions = [];
    this.suggestIndex = -1;
    if (this.#contentRect) await api.contentSetRect(this.#contentRect).catch(() => undefined);
    await api.contentSetOverlay(false).catch((e) => this.#fail(e));
    await painted();
    this.snapshot = null;
  }

  async openMenu(tab: number, x: number, y: number) {
    this.menu = { tab, x, y };
    await this.openOverlay("menu");
  }

  // ---- address-bar suggestions ----

  #suggestSeq = 0;

  async updateSuggestions(input: string, anchor: CssRect) {
    const seq = ++this.#suggestSeq;
    const profile = this.page?.profileId ?? this.profileId;
    if (!input.trim() || !profile) {
      this.suggestions = [];
      if (this.overlay === "suggest") await this.closeOverlay();
      return;
    }
    try {
      const items = await api.suggest(profile, input);
      if (seq !== this.#suggestSeq) return;
      this.suggestions = items;
      this.suggestIndex = -1;
      this.suggestAnchor = anchor;
      if (items.length && !this.overlay) await this.openOverlay("suggest");
      else if (!items.length && this.overlay === "suggest") await this.closeOverlay();
    } catch {
      /* suggestions are optional; typing must keep working */
    }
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
