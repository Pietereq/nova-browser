// Customization engine helpers (D-027): one look document (the look sections of the settings) is what undo/redo,
// section resets, saved setups and look files all work with. Pure functions, so they are unit-tested.
import type { LookDoc } from "./api";
import type { Settings } from "./bindings/Settings";
import type { SidebarBlock } from "./bindings/SidebarBlock";
import type { ThemeSchedule } from "./bindings/ThemeSchedule";
import type { WidgetKind } from "./bindings/WidgetKind";

export const LOOK_KEYS = ["appearance", "toolbar", "newTab", "sidebar", "arrangement", "advanced"] as const;

/** A deep copy of the look sections (JSON, because Svelte state proxies cannot be structured-cloned). */
export function lookOf(s: Settings): LookDoc {
  return JSON.parse(JSON.stringify(Object.fromEntries(LOOK_KEYS.map((k) => [k, s[k]])))) as LookDoc;
}

const copy = <T>(v: T): T => (v === undefined ? v : (JSON.parse(JSON.stringify(v)) as T));

export const sameLook = (a: LookDoc, b: LookDoc) => JSON.stringify(a) === JSON.stringify(b);

/** Undo/redo stacks of look documents. */
export class LookHistory {
  undo: LookDoc[] = [];
  redo: LookDoc[] = [];
  constructor(private limit = 50) {}

  /** Records the look before a change. */
  push(before: LookDoc) {
    const last = this.undo[this.undo.length - 1];
    if (last && sameLook(last, before)) return;
    this.undo.push(before);
    if (this.undo.length > this.limit) this.undo.shift();
    this.redo = [];
  }

  /** The look to go back to, given the current one; null when there is none. */
  back(current: LookDoc): LookDoc | null {
    const prev = this.undo.pop();
    if (!prev) return null;
    this.redo.push(current);
    return prev;
  }

  forward(current: LookDoc): LookDoc | null {
    const next = this.redo.pop();
    if (!next) return null;
    this.undo.push(current);
    return next;
  }
}

/** A browser style (D-029): one click sets the layout, captions, sidebar, corners and motion together. */
export interface BrowserStyle {
  id: string;
  label: string;
  hint: string;
  patch: {
    appearance: Partial<import("./bindings/Appearance").Appearance>;
    sidebar: Partial<import("./bindings/SidebarSettings").SidebarSettings>;
    arrangement: Partial<import("./bindings/Arrangement").Arrangement>;
  };
}

const style = (
  id: string,
  label: string,
  hint: string,
  appearance: BrowserStyle["patch"]["appearance"],
  sidebar: BrowserStyle["patch"]["sidebar"],
): BrowserStyle => ({ id, label, hint, patch: { appearance, sidebar, arrangement: { barPosition: "top", focusMode: false } } });

// Every style sets the same fields, so switching between them always lands on the same look.
export const BROWSER_STYLES: BrowserStyle[] = [
  // The default (D-031): one top bar with the address across the width, bookmarks bar, sidebar shown from the edge.
  style("nova", "NOVA", "Górny pasek z adresem na całą szerokość, karty wysuwane z krawędzi",
    { layout: "topBar", captionPlacement: "abovePage", captionStyle: "windows", sidebarSide: "left", corners: "normal", tabStyle: "filled", tabDensity: "comfortable", backdrop: "mica", motion: "smooth", pageGap: 8, shadows: true },
    { autoHide: true, collapsed: false }),
  style("classic", "Klasyczny", "Pionowe karty, przyciski okna nad stroną (dawny domyślny)",
    { layout: "vertical", captionPlacement: "abovePage", captionStyle: "windows", sidebarSide: "left", corners: "normal", tabStyle: "filled", tabDensity: "comfortable", backdrop: "mica", motion: "smooth", pageGap: 8, shadows: true },
    { autoHide: false, collapsed: false }),
  // Tabs on top (D-035): the layout of most browsers.
  style("tabs", "Karty u góry", "Karty w pasku u góry okna, pod nimi adres — jak w większości przeglądarek",
    { layout: "tabs", captionPlacement: "abovePage", captionStyle: "windows", sidebarSide: "left", corners: "normal", tabStyle: "filled", tabDensity: "comfortable", backdrop: "mica", motion: "smooth", pageGap: 0, shadows: true },
    { autoHide: false, collapsed: false }),
  style("zen", "Zen", "Pasek chowa się i wysuwa po najechaniu na krawędź",
    { layout: "vertical", captionPlacement: "sidebar", captionStyle: "windows", sidebarSide: "left", corners: "round", tabStyle: "minimal", tabDensity: "comfortable", backdrop: "mica", motion: "spring", pageGap: 10, shadows: true },
    { autoHide: true, collapsed: false }),
  style("brave", "Brave", "Pasek adresu u góry, karty z boku, strona do krawędzi",
    { layout: "topBar", captionPlacement: "abovePage", captionStyle: "windows", sidebarSide: "left", corners: "normal", tabStyle: "filled", tabDensity: "compact", backdrop: "solid", motion: "smooth", pageGap: 0, shadows: false },
    { autoHide: false, collapsed: false }),
  style("mac", "macOS", "Kolorowe kropki po lewej, akryl, zaokrąglenia",
    { layout: "vertical", captionPlacement: "sidebar", captionStyle: "mac", sidebarSide: "left", corners: "round", tabStyle: "filled", tabDensity: "comfortable", backdrop: "acrylic", motion: "spring", pageGap: 10, shadows: true },
    { autoHide: false, collapsed: false }),
  style("win11", "Windows 11", "Górny pasek, Mica Alt, obrys aktywnej karty",
    { layout: "topBar", captionPlacement: "abovePage", captionStyle: "windows", sidebarSide: "left", corners: "normal", tabStyle: "outline", tabDensity: "comfortable", backdrop: "micaAlt", motion: "smooth", pageGap: 6, shadows: true },
    { autoHide: false, collapsed: false }),
];

/** The style whose every field matches the settings, if any. */
export function currentStyle(s: { appearance: object; sidebar: object; arrangement: object }): string | null {
  const same = (part: object, want: object) => Object.entries(want).every(([k, v]) => (part as Record<string, unknown>)[k] === v);
  const hit = BROWSER_STYLES.find((b) => same(s.appearance, b.patch.appearance) && same(s.sidebar, b.patch.sidebar) && same(s.arrangement, b.patch.arrangement));
  return hit?.id ?? null;
}

/** Parts of the look that can be reset one at a time, and the fields each one covers. */
export const RESET_GROUPS = {
  colors: { appearance: ["theme", "preset", "customAccent", "accentColor", "backdrop", "tint", "chromeFill", "imageDim", "schedule", "customTheme", "workspaceAccent"] },
  layout: { appearance: ["layout", "sidebarSide", "captionPlacement", "captionStyle", "pageGap"], sidebar: "all", arrangement: "all" },
  elements: { appearance: ["corners", "font", "fontFamily", "bold", "textSize", "tabDensity", "tabStyle", "closeButton", "animations", "animationSpeed", "motion", "shadows"] },
  buttons: { toolbar: "all" },
  newTab: { newTab: "all" },
  advanced: { advanced: "all" },
} as const satisfies Record<string, Partial<Record<keyof LookDoc, readonly string[] | "all">>>;

export type ResetGroup = keyof typeof RESET_GROUPS;

/** The settings patch that resets one part of the look to `defaults`. */
export function resetPatch(group: ResetGroup, defaults: LookDoc): Partial<LookDoc> {
  const out: Record<string, unknown> = {};
  for (const [section, fields] of Object.entries(RESET_GROUPS[group])) {
    const d = defaults[section as keyof LookDoc] as Record<string, unknown>;
    out[section] = fields === "all" ? copy(d) : Object.fromEntries((fields as readonly string[]).map((f) => [f, copy(d[f])]));
  }
  return out as Partial<LookDoc>;
}

const minutes = (hhmm: string) => Number(hhmm.slice(0, 2)) * 60 + Number(hhmm.slice(3, 5));

/** Light or dark at `now` according to the schedule. */
export function scheduledMode(s: ThemeSchedule, now: Date): "light" | "dark" {
  const t = now.getHours() * 60 + now.getMinutes();
  const light = minutes(s.lightFrom);
  const dark = minutes(s.darkFrom);
  const inLight = light < dark ? t >= light && t < dark : t >= light || t < dark;
  return inLight ? "light" : "dark";
}

/** `order` with the item at `from` moved to `to` (both clamped). */
export function moveBlock<T>(order: T[], from: number, to: number): T[] {
  const next = order.slice();
  const t = Math.max(0, Math.min(next.length - 1, to));
  const [b] = next.splice(from, 1);
  if (b === undefined) return order;
  next.splice(t, 0, b);
  return next;
}

export const WIDGET_LABELS: Record<WidgetKind, string> = {
  recent: "Ostatnio odwiedzane",
  top: "Najczęściej odwiedzane",
  notes: "Notatka",
  todo: "Zadania",
  calendar: "Kalendarz",
  search: "Wyszukiwarka",
  clock: "Zegar analogowy",
  timer: "Minutnik",
};

/** All cards: the chosen ones in their order, then the others. */
export const widgetRows = (chosen: WidgetKind[]): { kind: WidgetKind; on: boolean }[] => [
  ...chosen.map((kind) => ({ kind, on: true })),
  ...(Object.keys(WIDGET_LABELS) as WidgetKind[]).filter((k) => !chosen.includes(k)).map((kind) => ({ kind, on: false })),
];

export const BLOCK_LABELS: Record<SidebarBlock, string> = {
  navigation: "Nawigacja",
  address: "Pasek adresu",
  tabs: "Karty",
  workspaces: "Obszary robocze",
  footer: "Przyciski na dole",
};

/** Stable selectors user CSS can rely on (`[data-nova="…"]`). */
export const CSS_HOOKS: [string, string][] = [
  ["sidebar", "pasek boczny"],
  ["topbar", "górny pasek"],
  ["address", "pasek adresu"],
  ["tabs", "lista kart"],
  ["tab", "jedna karta (aktywna: [data-active])"],
  ["workspaces", "obszary robocze"],
  ["footer", "przyciski na dole paska"],
  ["content", "obszar strony"],
  ["newtab", "strona nowej karty"],
  ["drawer", "panel Dostosuj"],
];

/** A short error for CSS the browser cannot parse, or null when it is fine. */
export function cssProblem(css: string): string | null {
  // Unbalanced braces or an unterminated comment are what silently swallow the rest of a stylesheet.
  const noComments = css.replace(/\/\*[\s\S]*?\*\//g, "");
  if (/\/\*/.test(noComments)) return "Niezamknięty komentarz /* … */.";
  let depth = 0;
  let line = 1;
  for (const ch of noComments.replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/g, '""')) {
    if (ch === "\n") line++;
    else if (ch === "{") depth++;
    else if (ch === "}" && --depth < 0) return `Nadmiarowy nawias } w wierszu ${line}.`;
  }
  if (depth > 0) return "Brakuje zamykającego nawiasu }.";
  return null;
}
