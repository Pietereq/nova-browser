// UI state of the browser shell. Browser data lives in Rust; this mirrors it and turns user intents
// into IPC calls. Stage 3 has a single page view; tabs arrive in Stage 4.
import * as api from "./api";
import type { AppInfo } from "./bindings/AppInfo";
import type { CssRect } from "./bindings/CssRect";
import type { HistoryCommand } from "./bindings/HistoryCommand";
import type { Profile } from "./bindings/Profile";
import type { Settings } from "./bindings/Settings";
import type { ViewEvent } from "./bindings/ViewEvent";
import { blockMessage } from "./messages";

export type Page = {
  view: number;
  profileId: string | null;
  url: string;
  title: string;
  loading: boolean;
  canGoBack: boolean;
  canGoForward: boolean;
  crashed: boolean;
};

export type OverlayKind = "settings" | "flyout";

const ZERO: CssRect = { x: 0, y: 0, width: 0, height: 0 };

/** Resolves after Svelte flushed and the browser presented two more frames. */
function painted(): Promise<void> {
  return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
}

class Shell {
  info = $state<AppInfo | null>(null);
  settings = $state<Settings | null>(null);
  profiles = $state<Profile[]>([]);
  /** Profile used for the next page that is opened. */
  profileId = $state<string | null>(null);
  page = $state<Page | null>(null);
  notice = $state<{ kind: "error" | "info"; text: string } | null>(null);
  overlay = $state<OverlayKind | null>(null);
  snapshot = $state<string | null>(null);
  snapshotRect = $state<CssRect>(ZERO);
  systemDark = $state(true);

  #contentRect: CssRect = ZERO;
  #overlaySeq = 0;

  theme = $derived.by(() => {
    const t = this.settings?.appearance.theme ?? "dark";
    return t === "system" ? (this.systemDark ? "dark" : "light") : t;
  });
  layout = $derived(this.settings?.appearance.layout ?? "vertical");
  captionPlacement = $derived(this.settings?.appearance.captionPlacement ?? "abovePage");
  collapsed = $derived(this.settings?.sidebar.collapsed ?? false);
  sidebarWidth = $derived(this.settings?.sidebar.width ?? 264);
  activeProfile = $derived(this.profiles.find((p) => p.id === (this.page?.profileId ?? this.profileId)) ?? null);

  async init(): Promise<void> {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    this.systemDark = mq.matches;
    mq.addEventListener("change", (e) => (this.systemDark = e.matches));
    await api.onViewEvent((e) => this.#onViewEvent(e));
    try {
      [this.info, this.settings, this.profiles] = await Promise.all([api.appInfo(), api.settingsGet(), api.profilesList()]);
      this.profileId = this.profiles.find((p) => p.isDefault)?.id ?? null;
      if (this.info.settingsRecovered) {
        this.notice = { kind: "error", text: "Zapisane ustawienia były nieczytelne. Używam domyślnych." };
      }
    } catch (e) {
      this.#fail(e);
    }
    await api.uiReady();
  }

  #fail(e: unknown) {
    const err = api.toApiError(e);
    this.notice = { kind: "error", text: err.message };
  }

  #onViewEvent(e: ViewEvent) {
    const p = this.page;
    if (!p || e.view !== p.view) return;
    switch (e.kind) {
      case "loading":
        p.loading = true;
        p.crashed = false;
        break;
      case "loaded":
        p.loading = false;
        break;
      case "urlChanged":
        p.url = e.url;
        break;
      case "titleChanged":
        p.title = e.title;
        break;
      case "history":
        p.canGoBack = e.canGoBack;
        p.canGoForward = e.canGoForward;
        break;
      case "blocked":
        this.notice = { kind: "info", text: blockMessage(e.reason) };
        break;
      case "newWindowRequested":
        this.notice = { kind: "info", text: "Strona chciała otworzyć nowe okno. Otwieranie w nowej karcie pojawi się w Etapie 4." };
        break;
      case "crashed":
        p.loading = false;
        p.crashed = true;
        break;
      case "createFailed":
        this.page = null;
        this.notice = { kind: "error", text: "Nie udało się utworzyć widoku strony." };
        break;
    }
  }

  /** Address bar submit: open the page (first time) or navigate the current one. */
  async go(input: string): Promise<void> {
    if (!input.trim()) return;
    this.notice = null;
    try {
      if (this.page) {
        await api.viewNavigate(this.page.view, input);
      } else {
        const view = await api.viewCreate(input, this.profileId, this.#contentRect);
        this.page = {
          view,
          profileId: this.profileId,
          url: input,
          title: "",
          loading: true,
          canGoBack: false,
          canGoForward: false,
          crashed: false,
        };
      }
    } catch (e) {
      this.#fail(e);
    }
  }

  async history(action: HistoryCommand): Promise<void> {
    if (!this.page) return;
    try {
      await api.viewHistory(this.page.view, action);
    } catch (e) {
      this.#fail(e);
    }
  }

  async closePage(): Promise<void> {
    if (!this.page) return;
    try {
      await api.viewClose(this.page.view);
      this.page = null;
    } catch (e) {
      this.#fail(e);
    }
  }

  setContentRect(rect: CssRect) {
    this.#contentRect = rect;
    if (this.page && !this.overlay) void api.viewSetBounds(this.page.view, rect).catch((e) => this.#fail(e));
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

  /**
   * Shows UI above the page (D-014): snapshot the page, paint the snapshot where the page is, then hide the
   * native view so HTML can draw on top. Closing reverses the order, so nothing flashes.
   */
  async openOverlay(kind: OverlayKind): Promise<void> {
    if (this.overlay === kind) return;
    const seq = ++this.#overlaySeq;
    const page = this.page;
    if (page && !this.overlay) {
      try {
        const url = await api.viewCapture(page.view);
        if (seq !== this.#overlaySeq) return;
        this.snapshotRect = this.#contentRect;
        this.snapshot = url;
        await painted();
        await api.viewSetVisible(page.view, false);
      } catch {
        // No snapshot (e.g. view still loading): hide the page anyway, the overlay must stay usable.
        this.snapshot = null;
        await api.viewSetVisible(page.view, false).catch(() => undefined);
      }
    }
    if (seq !== this.#overlaySeq) return;
    this.overlay = kind;
  }

  async closeOverlay(): Promise<void> {
    if (!this.overlay) return;
    ++this.#overlaySeq;
    this.overlay = null;
    if (this.page) {
      await api.viewSetBounds(this.page.view, this.#contentRect).catch(() => undefined);
      await api.viewSetVisible(this.page.view, true).catch((e) => this.#fail(e));
    }
    await painted();
    this.snapshot = null;
  }
}

export const shell = new Shell();

// The debug self-test (`--selftest`) drives the real UI through this handle with `WebviewWindow::eval`.
// Only the UI webview can see it: pages run in separate content views with no access to this document.
(window as unknown as { __novaShell: Shell }).__novaShell = shell;
