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
import type { ViewEvent } from "../bindings/ViewEvent";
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
export const viewCreate = (input: string, profileId: string | null, rect: CssRect) =>
  call<number>("view_create", { input, profileId, rect });
export const viewNavigate = (view: number, input: string) => call<void>("view_navigate", { view, input });
export const viewClose = (view: number) => call<void>("view_close", { view });
export const viewSetBounds = (view: number, rect: CssRect) => call<void>("view_set_bounds", { view, rect });
export const viewSetVisible = (view: number, visible: boolean) => call<void>("view_set_visible", { view, visible });

/** Sends a UI-side message to the app log. Never throws. */
export async function logToApp(level: UiLogLevel, message: string): Promise<void> {
  try {
    await invoke("log_from_ui", { level, message });
  } catch {
    /* logging must never break the UI */
  }
}

export const onViewEvent = (handler: (e: ViewEvent) => void): Promise<UnlistenFn> =>
  listen<ViewEvent>("view://event", (e) => handler(e.payload));

/** Where the caption buttons are drawn, so Windows can treat them as real ones (Snap Layouts). */
export const windowSetCaptionButtons = (rects: CaptionRects | null) => call<void>("window_set_caption_buttons", { rects });

export const onCaption = (handler: (s: CaptionState) => void): Promise<UnlistenFn> =>
  listen<CaptionState>("window://caption", (e) => handler(e.payload));

export const viewHistory = (view: number, action: HistoryCommand) => call<void>("view_history", { view, action });
/** JPEG snapshot of the page as a data URL, drawn under overlays while the native view is hidden (D-014). */
export const viewCapture = (view: number) => call<string>("view_capture", { view });
