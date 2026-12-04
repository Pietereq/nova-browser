// Keyboard shortcuts while the UI webview has focus. Inside pages the engine handles the same tab keys
// natively (nova_engine::shortcut_for); this table must stay in sync with it. The user can move or turn off the
// single-chord commands (D-028): `KEY_ACTIONS` lists them with the defaults of `nova_data::keys::DEFAULTS`.
import type { KeyBindings } from "./bindings/KeyBindings";
import type { TabShortcut } from "./bindings/TabShortcut";

export type UiShortcut =
  | { tab: TabShortcut }
  | { ui: "focusAddress" | "bookmark" | "history" | "searchTabs" | "passwords" | "palette" | "downloads" | "reader" | "devtools" | "reload" | "back" | "forward" | "focusMode" };

type Keys = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey"> & {
  getModifierState?: (key: string) => boolean;
};

function defaultShortcut(e: Keys): UiShortcut | null {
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

export type KeyId = keyof KeyBindings;

/** Remappable commands, in the order the settings list shows them. */
export const KEY_ACTIONS: { id: KeyId; label: string; defaults: string[] }[] = [
  { id: "newTab", label: "Nowa karta", defaults: ["Ctrl+KeyT"] },
  { id: "closeTab", label: "Zamknij kartę", defaults: ["Ctrl+KeyW"] },
  { id: "reopenClosedTab", label: "Przywróć zamkniętą kartę", defaults: ["Ctrl+Shift+KeyT"] },
  { id: "nextTab", label: "Następna karta", defaults: ["Ctrl+Tab"] },
  { id: "previousTab", label: "Poprzednia karta", defaults: ["Ctrl+Shift+Tab"] },
  { id: "focusAddress", label: "Przejdź do paska adresu", defaults: ["Ctrl+KeyL", "Alt+KeyD", "F6"] },
  { id: "bookmark", label: "Dodaj zakładkę", defaults: ["Ctrl+KeyD"] },
  { id: "history", label: "Historia", defaults: ["Ctrl+KeyH"] },
  { id: "searchTabs", label: "Szukaj w kartach", defaults: ["Ctrl+Shift+KeyA"] },
  { id: "passwords", label: "Hasła tej strony", defaults: ["Ctrl+Shift+KeyL"] },
  { id: "palette", label: "Paleta poleceń", defaults: ["Ctrl+KeyK"] },
  { id: "downloads", label: "Pobrane", defaults: ["Ctrl+KeyJ"] },
  { id: "reader", label: "Tryb czytania", defaults: ["F9"] },
  { id: "focusMode", label: "Tryb skupienia", defaults: ["Ctrl+Shift+KeyF"] },
];

export const KEY_OFF = "none";

const KEY_CODE = /^(Key[A-Z]|Digit[0-9]|F([1-9]|1[0-2])|Tab)$/;

/** The canonical chord of a key press (`Ctrl+Shift+KeyT`), or null for keys that cannot be a shortcut. */
export function chordOf(e: Keys): string | null {
  if (e.metaKey || !KEY_CODE.test(e.code)) return null;
  return [e.ctrlKey && "Ctrl", e.shiftKey && "Shift", e.altKey && "Alt", e.code].filter(Boolean).join("+");
}

/** How a chord is shown: `Ctrl+Shift+T`. */
export const chordLabel = (chord: string) => chord.replace(/Key([A-Z])/, "$1").replace(/Digit(\d)/, "$1");

/** The chords of each command with the user's changes applied. */
export function chordsOf(keys: KeyBindings | undefined, id: KeyId): string[] {
  const v = keys?.[id] ?? "";
  const action = KEY_ACTIONS.find((a) => a.id === id);
  return v === "" ? (action?.defaults ?? []) : v === KEY_OFF ? [] : [v];
}

const RESERVED = new Set([
  "Ctrl+KeyA", "Ctrl+KeyC", "Ctrl+KeyV", "Ctrl+KeyX", "Ctrl+KeyZ", "Ctrl+KeyY", "Ctrl+Shift+KeyZ", "Ctrl+KeyF",
  "Ctrl+KeyR", "Ctrl+KeyP", "Ctrl+KeyS", "Ctrl+KeyG", "Ctrl+Shift+KeyI", "F5", "F7", "F12", "Alt+F4",
]);

/** Why `chord` cannot be the shortcut of `id` (same rules as `nova_data::keys`), or null when it can. */
export function keyProblem(keys: KeyBindings | undefined, id: KeyId, chord: string): string | null {
  const [mods, code] = [chord.split("+").slice(0, -1), chord.split("+").pop() ?? ""];
  const ctrl = mods.includes("Ctrl");
  const alt = mods.includes("Alt");
  if (ctrl && alt) return "Ctrl+Alt to na wielu klawiaturach AltGr (wpisuje ą, ę, @) — wybierz inny skrót.";
  if (!code.startsWith("F") && !ctrl && !alt) return "Skrót potrzebuje Ctrl albo Alt (same klawisze F1–F12 też działają).";
  if (code.startsWith("Digit") && !mods.includes("Shift")) return "Skrót z cyfrą potrzebuje też Shift (Ctrl+cyfra wybiera karty).";
  if (RESERVED.has(chord)) return "Ten skrót służy do edycji tekstu lub obsługi strony.";
  const other = KEY_ACTIONS.find((a) => a.id !== id && chordsOf(keys, a.id).includes(chord));
  return other ? `Ten skrót ma już: ${other.label}.` : null;
}

/** The shortcut for a key press, with the user's changed shortcuts (`keys`) applied. */
export function shortcutFor(e: Keys, keys?: KeyBindings): UiShortcut | null {
  if (e.metaKey || e.getModifierState?.("AltGraph")) return null;
  const chord = chordOf(e);
  const moved = keys && chord ? KEY_ACTIONS.find((a) => keys[a.id] === chord) : undefined;
  if (moved) return shortcutOf(moved.id);
  const d = defaultShortcut(e);
  if (!d || !keys) return d;
  const id = "tab" in d ? d.tab.kind : d.ui;
  return id in keys && keys[id as KeyId] !== "" ? null : d;
}

const TAB_KINDS = ["newTab", "closeTab", "reopenClosedTab", "nextTab", "previousTab"] as const;

function shortcutOf(id: KeyId): UiShortcut {
  return (TAB_KINDS as readonly string[]).includes(id)
    ? { tab: { kind: id } as TabShortcut }
    : { ui: id as Exclude<KeyId, (typeof TAB_KINDS)[number]> };
}
