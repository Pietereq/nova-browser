// Typed wrappers around the Rust IPC commands. Types come from ts-rs bindings (src/lib/bindings).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { UpdateInfo } from "../bindings/UpdateInfo";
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
import type { WidgetData } from "../bindings/WidgetData";
import type { Suggestion } from "../bindings/Suggestion";
import type { TabShortcut } from "../bindings/TabShortcut";
import type { Workspace } from "../bindings/Workspace";
import type { PageCapture } from "../bindings/PageCapture";
import type { CopyField } from "../bindings/CopyField";
import type { CsvImportReport } from "../bindings/CsvImportReport";
import type { EntryInput } from "../bindings/EntryInput";
import type { EntrySummary } from "../bindings/EntrySummary";
import type { FillResult } from "../bindings/FillResult";
import type { GeneratorOptions } from "../bindings/GeneratorOptions";
import type { SaveOffer } from "../bindings/SaveOffer";
import type { VaultImportStats } from "../bindings/VaultImportStats";
import type { VaultLocked } from "../bindings/VaultLocked";
import type { VaultStatus } from "../bindings/VaultStatus";
import type { AdblockStatus } from "../bindings/AdblockStatus";
import type { PageBlock } from "../bindings/PageBlock";
import type { ExtensionView } from "../bindings/ExtensionView";
import type { PendingInstall } from "../bindings/PendingInstall";
import type { UpdateReport } from "../bindings/UpdateReport";
import type { CustomTheme } from "../bindings/CustomTheme";
import type { ImportedTheme } from "../bindings/ImportedTheme";
import type { Download } from "../bindings/Download";
import type { ReaderDoc } from "../bindings/ReaderDoc";
import type { DownloadChange } from "../bindings/DownloadChange";
import type { DownloadCommand } from "../bindings/DownloadCommand";
import type { Setup } from "../bindings/Setup";
import { toApiError } from "./errors";

export { ApiError, toApiError } from "./errors";

/** Deep-partial merge patch accepted by `settings_update`. */
/** The look sections of the settings (D-027): what undo, setups and look files work with. */
export type LookDoc = Pick<Settings, "appearance" | "toolbar" | "newTab" | "sidebar" | "arrangement" | "advanced">;

export type SettingsPatch = { [K in keyof Settings]?: Settings[K] extends object ? Partial<Settings[K]> : never };

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toApiError(e);
  }
}

export const appInfo = () => call<AppInfo>("app_info");
export const updateStatus = () => call<UpdateInfo>("update_status");
export const updateCheck = () => call<UpdateInfo>("update_check");
/** Downloads and checks the newest setup program, starts it and closes NOVA (D-034). */
export const updateInstall = () => call<void>("update_install");
export const openDataFolder = () => call<void>("app_open_data_folder");
export const onUpdate = (handler: (i: UpdateInfo) => void): Promise<UnlistenFn> =>
  listen<UpdateInfo>("updates://available", (e) => handler(e.payload));
export const uiReady = () => call<void>("ui_ready");
export const settingsGet = () => call<Settings>("settings_get");
export const settingsUpdate = (patch: SettingsPatch) => call<Settings>("settings_update", { patch });
export const profilesList = () => call<Profile[]>("profiles_list");
export const profileCreate = (name: string, color?: string) => call<Profile>("profile_create", { name, color: color ?? null });
export const profileRename = (id: string, name: string) => call<Profile>("profile_rename", { id, name });
export const profileSetColor = (id: string, color: string) => call<Profile>("profile_set_color", { id, color });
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
export const historyTop = (profileId: string, limit: number) => call<HistoryEntry[]>("history_top", { profileId, limit });
export const widgetsGet = () => call<WidgetData>("widgets_get");
export const widgetsSet = (data: WidgetData) => call<void>("widgets_set", { data });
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

export const onWindowActive = (handler: (active: boolean) => void): Promise<UnlistenFn> =>
  listen<boolean>("window://active", (e) => handler(e.payload));
export const onCaption = (handler: (s: CaptionState) => void): Promise<UnlistenFn> =>
  listen<CaptionState>("window://caption", (e) => handler(e.payload));

// Split view (D-018)
/** Pairs `tab` with `withTab` (null: a new blank tab). Returns the right tab, which gets the focus. */
export const splitCreate = (tab: number, withTab: number | null) => call<number>("split_create", { tab, with: withTab });
export const splitEnd = (tab: number) => call<void>("split_end", { tab });
/** Width of the left page in per mille (200–800). */
export const splitSetRatio = (tab: number, ratio: number) => call<void>("split_set_ratio", { tab, ratio });

// Password vault (D-020). Passwords reach the UI only for "show" and the generator.
export const vaultStatus = () => call<VaultStatus>("vault_status");
/** Returns the recovery key (shown once). */
export const vaultCreate = (password: string) => call<string>("vault_create", { password });
export const vaultUnlock = (password: string) => call<void>("vault_unlock", { password });
export const vaultRecover = (recoveryKey: string, newPassword: string) => call<void>("vault_recover", { recoveryKey, newPassword });
export const vaultChangePassword = (current: string, newPassword: string) =>
  call<void>("vault_change_password", { current, newPassword });
export const vaultLock = () => call<void>("vault_lock");
export const vaultEntries = () => call<EntrySummary[]>("vault_entries");
export const vaultAdd = (entry: EntryInput) => call<EntrySummary>("vault_add", { entry });
/** An empty password keeps the saved one. */
export const vaultUpdate = (id: string, entry: EntryInput) => call<EntrySummary>("vault_update", { id, entry });
export const vaultDelete = (id: string) => call<void>("vault_delete", { id });
export const vaultReveal = (id: string) => call<string>("vault_reveal", { id });
export const vaultNotes = (id: string) => call<string>("vault_notes", { id });
export const vaultCopy = (id: string, field: CopyField) => call<void>("vault_copy", { id, field });
export const vaultCopyText = (text: string) => call<void>("vault_copy_text", { text });
export const vaultGenerate = (options: GeneratorOptions) => call<string>("vault_generate", { options });
export const vaultImportCsv = () => call<CsvImportReport | null>("vault_import_csv");
export const vaultDeleteCsv = () => call<void>("vault_delete_csv");
export const vaultExportBackup = (password: string) => call<string | null>("vault_export_backup", { password });
export const vaultPickBackup = () => call<string | null>("vault_pick_backup");
export const vaultImportBackup = (password: string) => call<VaultImportStats>("vault_import_backup", { password });
export const vaultMatches = () => call<EntrySummary[]>("vault_matches");
export const vaultFill = (id: string) => call<FillResult>("vault_fill", { id });
export const vaultSaveOffer = (id: string, save: boolean) => call<EntrySummary | null>("vault_save_offer", { id, save });

export const onVaultLocked = (handler: (e: VaultLocked) => void): Promise<UnlistenFn> =>
  listen<VaultLocked>("vault://locked", (e) => handler(e.payload));
export const onSaveOffer = (handler: (e: SaveOffer) => void): Promise<UnlistenFn> =>
  listen<SaveOffer>("vault://save-offer", (e) => handler(e.payload));

// Ad blocking (D-021). Counts only; no visited sites are stored.
export const adblockStatus = () => call<AdblockStatus>("adblock_status");
export const adblockUpdateNow = () => call<void>("adblock_update_now");
export const adblockSetList = (id: string, enabled: boolean) => call<Settings>("adblock_set_list", { id, enabled });
export const adblockPage = () => call<PageBlock>("adblock_page");
/** Turns blocking off (`allowed`) or back on for the active tab's site. Returns the site key. */
export const adblockSetSite = (allowed: boolean) => call<string>("adblock_set_site", { allowed });
export const adblockExceptions = (profileId: string) => call<string[]>("adblock_exceptions", { profileId });
export const adblockRemoveException = (profileId: string, host: string) =>
  call<void>("adblock_remove_exception", { profileId, host });
export const adblockClearStats = () => call<void>("adblock_clear_stats");
/** Blocked requests on the active tab's page: [tab, count]. */
export const onAdblockCount = (handler: (tab: number, n: number) => void): Promise<UnlistenFn> =>
  listen<[number, number]>("adblock://count", (e) => handler(e.payload[0], e.payload[1]));
/** Lists or engine changed (download started/finished, rebuild). */
export const onAdblockStatus = (handler: () => void): Promise<UnlistenFn> => listen<null>("adblock://status", () => handler());

// ---- extensions (D-022) ----
export const extList = (profileId: string) => call<ExtensionView[]>("ext_list", { profileId });
export const extPrepareStore = (profileId: string, link: string) => call<PendingInstall>("ext_prepare_store", { profileId, link });
export const extPrepareFile = (profileId: string) => call<PendingInstall | null>("ext_prepare_file", { profileId });
export const extPrepareFolder = (profileId: string) => call<PendingInstall | null>("ext_prepare_folder", { profileId });
export const extConfirm = (token: string, accept: boolean) => call<ExtensionView | null>("ext_confirm", { token, accept });
export const extSetEnabled = (profileId: string, id: string, enabled: boolean) =>
  call<void>("ext_set_enabled", { profileId, id, enabled });
export const extSetPinned = (profileId: string, id: string, pinned: boolean) =>
  call<void>("ext_set_pinned", { profileId, id, pinned });
export const extRemove = (profileId: string, id: string) => call<void>("ext_remove", { profileId, id });
export const extOpenPopup = (profileId: string, id: string, anchor: CssRect) =>
  call<void>("ext_open_popup", { profileId, id, anchor });
export const extClosePopup = () => call<void>("ext_close_popup");
export const extUpdateNow = () => call<UpdateReport>("ext_update_now");
export const extAcceptUpdate = (profileId: string, id: string) => call<ExtensionView>("ext_accept_update", { profileId, id });
export const onExtensionsChanged = (handler: () => void): Promise<UnlistenFn> =>
  listen<null>("extensions://changed", () => handler());
export const onExtensionPopup = (handler: (open: boolean) => void): Promise<UnlistenFn> =>
  listen<boolean>("extensions://popup", (e) => handler(e.payload));

// ---- themes (D-023) ----
export const themeImportFile = () => call<ImportedTheme | null>("theme_import_file");
export const themeExportFile = (theme: CustomTheme, accent: string) => call<boolean>("theme_export_file", { theme, accent });
export const lookExportFile = () => call<boolean>("look_export_file");
export const lookImportFile = () => call<Settings | null>("look_import_file");
export const lookReset = () => call<Settings>("look_reset");
export const lookDefaults = () => call<LookDoc>("look_defaults");
export const setupsList = () => call<Setup[]>("setups_list");
export const setupSave = (name: string) => call<Setup>("setup_save", { name });
export const setupApply = (id: string) => call<Settings>("setup_apply", { id });
export const setupRename = (id: string, name: string) => call<Setup>("setup_rename", { id, name });
export const setupDuplicate = (id: string) => call<Setup>("setup_duplicate", { id });
export const setupDelete = (id: string) => call<void>("setup_delete", { id });
export const lookBackgroundPick = () => call<Settings | null>("look_background_pick");
export const lookBackgroundGet = () => call<string | null>("look_background_get");
export const lookBackgroundClear = () => call<Settings>("look_background_clear");
export const themeImportChrome = (link: string) => call<ImportedTheme>("theme_import_chrome", { link });
export const themeImportCrx = () => call<ImportedTheme | null>("theme_import_crx");
export const tabDevtools = (tab: number) => call<void>("tab_devtools", { tab });
export const tabSetMuted = (tab: number, muted: boolean) => call<void>("tab_set_muted", { tab, muted });

// ---- downloads (D-024) ----
export const downloadsList = (profileId: string) => call<Download[]>("downloads_list", { profileId });
export const downloadControl = (profileId: string, id: number, command: DownloadCommand) =>
  call<void>("download_control", { profileId, id, command });
export const downloadOpen = (profileId: string, id: number) => call<void>("download_open", { profileId, id });
export const downloadShow = (profileId: string, id: number) => call<void>("download_show", { profileId, id });
export const downloadRemove = (profileId: string, id: number) => call<void>("download_remove", { profileId, id });
export const downloadsClear = (profileId: string) => call<number>("downloads_clear", { profileId });
export const onDownload = (handler: (c: DownloadChange) => void): Promise<UnlistenFn> =>
  listen<DownloadChange>("downloads://changed", (e) => handler(e.payload));

// ---- reading mode (D-024) ----
export const tabReader = (tab: number) => call<ReaderDoc>("tab_reader", { tab });
