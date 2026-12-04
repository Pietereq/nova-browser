// Typed wrappers around the Rust IPC commands. Types come from ts-rs bindings (src/lib/bindings).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AppInfo } from "../bindings/AppInfo";
import type { CaptionRects } from "../bindings/CaptionRects";
import type { CaptionState } from "../bindings/CaptionState";
import type { CssRect } from "../bindings/CssRect";
import type { HistoryCommand } from "../bindings/HistoryCommand";
import type { Profile } from "../bindings/Profile";
import type { Settings } from "../bindings/Settings";
import type { UiLogLevel } from "../bindings/UiLogLevel";
import type { Bookmark } from "../bindings/Bookmark";
import type { BookmarkFolder } from "../bindings/BookmarkFolder";
import type { BookmarkTree } from "../bindings/BookmarkTree";
import type { ImportPreview } from "../bindings/ImportPreview";
import type { ImportReport } from "../bindings/ImportReport";
import type { SourceProfile } from "../bindings/SourceProfile";
import type { BrowserEvent } from "../bindings/BrowserEvent";
import type { BrowserSnapshot } from "../bindings/BrowserSnapshot";
import type { HistoryEntry } from "../bindings/HistoryEntry";
import type { Suggestion } from "../bindings/Suggestion";
import type { TabShortcut } from "../bindings/TabShortcut";
import type { Workspace } from "../bindings/Workspace";
import type { PageCapture } from "../bindings/PageCapture";
import { toApiError } from "./errors";

export { ApiError, toApiError } from "./errors";

/** Deep-partial merge patch accepted by `settings_update`. */
export type SettingsPatch = { [K in keyof Settings]?: Settings[K] extends object ? Partial<Settings[K]> : never };

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toApiError(e);
  }
}

export const appInfo = () => call<AppInfo>("app_info");
export const uiReady = () => call<void>("ui_ready");
export const settingsGet = () => call<Settings>("settings_get");
export const settingsUpdate = (patch: SettingsPatch) => call<Settings>("settings_update", { patch });
export const profilesList = () => call<Profile[]>("profiles_list");
export const profileCreate = (name: string, color?: string) => call<Profile>("profile_create", { name, color: color ?? null });
export const profileRename = (id: string, name: string) => call<Profile>("profile_rename", { id, name });
export const profileDelete = (id: string) => call<Profile>("profile_delete", { id });

// Tabs (state lives in Rust; the UI renders `browser://tabs` snapshots).
export const browserState = () => call<BrowserSnapshot>("browser_state");
export const contentSetRect = (rect: CssRect) => call<void>("content_set_rect", { rect });
/** Hides the page while UI is drawn over it (D-014). */
export const contentSetOverlay = (open: boolean) => call<void>("content_set_overlay", { open });
/** JPEG snapshots of the shown pages (two in a split view) with where to paint them; empty when none is shown. */
export const contentCapture = () => call<PageCapture[]>("content_capture");
/** New tab in the current workspace (it uses the workspace's profile). */
export const tabNew = (input: string | null, background = false) => call<number>("tab_new", { input, background });
export const tabNavigate = (tab: number, input: string) => call<void>("tab_navigate", { tab, input });
export const tabActivate = (tab: number) => call<void>("tab_activate", { tab });
export const tabClose = (tab: number) => call<void>("tab_close", { tab });
export const tabMove = (tab: number, index: number, group: string | null) => call<void>("tab_move", { tab, index, group });
export const tabSetPinned = (tab: number, pinned: boolean) => call<void>("tab_set_pinned", { tab, pinned });
export const tabHistory = (tab: number, action: HistoryCommand) => call<void>("tab_history", { tab, action });
export const tabShortcut = (shortcut: TabShortcut) => call<void>("tab_shortcut", { shortcut });

// History and bookmarks (per profile).
export const historySearch = (profileId: string, query: string) => call<HistoryEntry[]>("history_search", { profileId, query });
export const historyList = (profileId: string, before: number | null) => call<HistoryEntry[]>("history_list", { profileId, before });
export const historyDelete = (profileId: string, id: number) => call<void>("history_delete", { profileId, id });
export const historyClear = (profileId: string) => call<void>("history_clear", { profileId });
export const bookmarksList = (profileId: string) => call<BookmarkTree>("bookmarks_list", { profileId });
export const bookmarkToggleActive = () => call<boolean>("bookmark_toggle_active");
export const bookmarkRemove = (profileId: string, id: string) => call<void>("bookmark_remove", { profileId, id });
export const bookmarkRename = (profileId: string, id: string, title: string) =>
  call<Bookmark>("bookmark_rename", { profileId, id, title });
export const bookmarkMove = (profileId: string, id: string, folder: string | null) =>
  call<Bookmark>("bookmark_move", { profileId, id, folder });
// Bookmark folders (D-019)
export const folderCreate = (profileId: string, parent: string | null, title: string) =>
  call<BookmarkFolder>("folder_create", { profileId, parent, title });
export const folderRename = (profileId: string, id: string, title: string) =>
  call<BookmarkFolder>("folder_rename", { profileId, id, title });
export const folderMove = (profileId: string, id: string, parent: string | null) =>
  call<BookmarkFolder>("folder_move", { profileId, id, parent });
/** Returns how many bookmarks were deleted with the folder. */
export const folderDelete = (profileId: string, id: string) => call<number>("folder_delete", { profileId, id });
// Import from other browsers (Stage 6)
export const importSources = () => call<SourceProfile[]>("import_sources");
export const importPreview = (sourceId: string) => call<ImportPreview>("import_preview", { sourceId });
export const importRun = (sourceId: string, profileId: string, bookmarks: boolean, history: boolean, tabs: boolean) =>
  call<ImportReport>("import_run", { sourceId, profileId, bookmarks, history, tabs });
// Workspaces and tab groups (D-017)
export const workspaceCreate = (name: string, profileId: string, color: string | null, icon: string | null) =>
  call<Workspace>("workspace_create", { name, profileId, color, icon });
export const workspaceUpdate = (id: string, patch: { name?: string; color?: string; icon?: string }) =>
  call<Workspace>("workspace_update", { id, name: patch.name ?? null, color: patch.color ?? null, icon: patch.icon ?? null });
export const workspaceDelete = (id: string) => call<void>("workspace_delete", { id });
export const workspaceSwitch = (id: string) => call<void>("workspace_switch", { id });
/** Resolves to true when the page had to be reopened (workspace of another profile). */
export const tabMoveToWorkspace = (tab: number, workspace: string) => call<boolean>("tab_move_to_workspace", { tab, workspace });
export const groupCreate = (tabs: number[], name: string, color: string) => call<string>("group_create", { tabs, name, color });
export const groupUpdate = (id: string, patch: { name?: string; color?: string; collapsed?: boolean }) =>
  call<void>("group_update", { id, name: patch.name ?? null, color: patch.color ?? null, collapsed: patch.collapsed ?? null });
export const tabSetGroup = (tab: number, group: string | null) => call<void>("tab_set_group", { tab, group });
export const groupUngroup = (id: string) => call<void>("group_ungroup", { id });
export const groupClose = (id: string) => call<void>("group_close", { id });
export const sessionStartFresh = () => call<void>("session_start_fresh");

export const suggest = (profileId: string, input: string) => call<Suggestion[]>("suggest", { profileId, input });

/** Sends a UI-side message to the app log. Never throws. */
export async function logToApp(level: UiLogLevel, message: string): Promise<void> {
  try {
    await invoke("log_from_ui", { level, message });
  } catch {
    /* logging must never break the UI */
  }
}

export const onTabs = (handler: (s: BrowserSnapshot) => void): Promise<UnlistenFn> =>
  listen<BrowserSnapshot>("browser://tabs", (e) => handler(e.payload));

export const onBrowserEvent = (handler: (e: BrowserEvent) => void): Promise<UnlistenFn> =>
  listen<BrowserEvent>("browser://event", (e) => handler(e.payload));

/** Where the caption buttons are drawn, so Windows can treat them as real ones (Snap Layouts). */
export const windowSetCaptionButtons = (rects: CaptionRects | null) => call<void>("window_set_caption_buttons", { rects });

export const onCaption = (handler: (s: CaptionState) => void): Promise<UnlistenFn> =>
  listen<CaptionState>("window://caption", (e) => handler(e.payload));

// Split view (D-018)
/** Pairs `tab` with `withTab` (null: a new blank tab). Returns the right tab, which gets the focus. */
export const splitCreate = (tab: number, withTab: number | null) => call<number>("split_create", { tab, with: withTab });
export const splitEnd = (tab: number) => call<void>("split_end", { tab });
/** Width of the left page in per mille (200–800). */
export const splitSetRatio = (tab: number, ratio: number) => call<void>("split_set_ratio", { tab, ratio });
