// Keyboard shortcuts while the UI webview has focus. Inside pages the engine handles the same tab keys
// natively (nova_engine::shortcut_for); this table must stay in sync with it.
import type { TabShortcut } from "./bindings/TabShortcut";

export type UiShortcut =
  | { tab: TabShortcut }
  | { ui: "focusAddress" | "bookmark" | "history" | "searchTabs" | "passwords" | "palette" | "downloads" | "reader" | "devtools" | "reload" | "back" | "forward" | "focusMode" };

type Keys = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey"> & {
  getModifierState?: (key: string) => boolean;
};

export function shortcutFor(e: Keys): UiShortcut | null {
  const { ctrlKey: c, shiftKey: s, altKey: a } = e;
  if (e.metaKey) return null;
  // AltGr (Ctrl+Alt on Windows) types characters such as ą or @: never a shortcut.
  if (e.getModifierState?.("AltGraph")) return null;
  const k = e.code; // layout-independent physical key, like the virtual key on the Rust side
  if (c && a && !s) {
    const digit = /^Digit([1-9])$/.exec(k);
    return digit ? { tab: { kind: "selectWorkspace", number: Number(digit[1]) } } : null;
  }
  if (c && !a) {
    if (k === "KeyT") return { tab: s ? { kind: "reopenClosedTab" } : { kind: "newTab" } };
    if (k === "Tab") return { tab: s ? { kind: "previousTab" } : { kind: "nextTab" } };
    if (s) return k === "KeyA" ? { ui: "searchTabs" } : k === "KeyL" ? { ui: "passwords" } : k === "KeyF" ? { ui: "focusMode" } : null;
    if (k === "KeyW") return { tab: { kind: "closeTab" } };
    const digit = /^Digit([1-9])$/.exec(k);
    if (digit) {
      const n = Number(digit[1]);
      return { tab: n === 9 ? { kind: "lastTab" } : { kind: "selectTab", number: n } };
    }
    if (k === "KeyL") return { ui: "focusAddress" };
    if (k === "KeyD") return { ui: "bookmark" };
    if (k === "KeyH") return { ui: "history" };
    if (k === "KeyK") return { ui: "palette" };
    if (k === "KeyJ") return { ui: "downloads" };
    if (k === "KeyR") return { ui: "reload" }; // never reload the UI itself
    return null;
  }
  if (!c && a && !s) {
    if (k === "KeyD") return { ui: "focusAddress" };
    if (k === "ArrowLeft") return { ui: "back" };
    if (k === "ArrowRight") return { ui: "forward" };
    return null;
  }
  if (!c && !a && !s) {
    if (k === "F6") return { ui: "focusAddress" };
    if (k === "F5") return { ui: "reload" };
    if (k === "F12") return { ui: "devtools" };
    if (k === "F9") return { ui: "reader" };
  }
  return null;
}
