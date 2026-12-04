// Colour themes (D-023): built-in presets with a dark and a light variant, a custom theme derived from five base
// colours, any accent with a readable text colour (WCAG contrast). Every colour stays a CSS variable so a full
// per-token editor can be added later.
import type { Appearance } from "./bindings/Appearance";
import type { CustomTheme } from "./bindings/CustomTheme";
import type { ThemePreset } from "./bindings/ThemePreset";

export type Mode = "dark" | "light";

/** The CSS variables a palette sets (names without `--`). */
export type Palette = {
  chrome: string;
  "chrome-2": string;
  surface: string;
  hover: string;
  line: string;
  text: string;
  muted: string;
  accent: string;
  field: string;
  danger: string;
};

type Preset = { label: string; dark: Palette; light: Palette };

const DANGER: Record<Mode, string> = { dark: "#ff8a8a", light: "#b3261e" };

export const PRESETS: Record<Exclude<ThemePreset, "custom">, Preset> = {
  halpha: {
    label: "Hα",
    dark: { chrome: "#18202b", "chrome-2": "#121821", surface: "#232d3b", hover: "#1f2834", line: "#2b3646", text: "#e6eaf0", muted: "#8b97a9", accent: "#ff6b81", field: "#1d2632", danger: DANGER.dark },
    light: { chrome: "#dfe5ec", "chrome-2": "#e9edf2", surface: "#f8fafc", hover: "#d5dce5", line: "#c6cfda", text: "#17202b", muted: "#586477", accent: "#cf3550", field: "#eef2f6", danger: DANGER.light },
  },
  graphite: {
    label: "Grafit",
    dark: { chrome: "#1b1c1f", "chrome-2": "#141517", surface: "#26282c", hover: "#222327", line: "#303236", text: "#e8e8ea", muted: "#95979c", accent: "#e0a43b", field: "#202125", danger: DANGER.dark },
    light: { chrome: "#e6e6e8", "chrome-2": "#efeff1", surface: "#fafafa", hover: "#dadadd", line: "#cbcbcf", text: "#1b1c1f", muted: "#5c5e63", accent: "#9a6100", field: "#f1f1f3", danger: DANGER.light },
  },
  forest: {
    label: "Las",
    dark: { chrome: "#17201b", "chrome-2": "#111814", surface: "#213029", hover: "#1d2a23", line: "#2a3a31", text: "#e3ece6", muted: "#8aa094", accent: "#3fb68b", field: "#1b2620", danger: DANGER.dark },
    light: { chrome: "#dde8e1", "chrome-2": "#e8f0eb", surface: "#f6faf7", hover: "#d0ddd5", line: "#bfd0c5", text: "#14211a", muted: "#52665a", accent: "#1f7a57", field: "#edf4ef", danger: DANGER.light },
  },
  ocean: {
    label: "Ocean",
    dark: { chrome: "#151e2a", "chrome-2": "#0f1620", surface: "#1e2b3c", hover: "#1a2635", line: "#273648", text: "#e3ebf5", muted: "#8799ad", accent: "#4aa3df", field: "#192433", danger: DANGER.dark },
    light: { chrome: "#dbe6f0", "chrome-2": "#e7eef5", surface: "#f6f9fc", hover: "#cddbe8", line: "#bccdde", text: "#122030", muted: "#4f6378", accent: "#1f6fae", field: "#ecf2f8", danger: DANGER.light },
  },
  paper: {
    label: "Papier",
    dark: { chrome: "#221d18", "chrome-2": "#1a1612", surface: "#2d2620", hover: "#29231d", line: "#3a3128", text: "#ece3d6", muted: "#a69683", accent: "#e08a5f", field: "#27211b", danger: DANGER.dark },
    light: { chrome: "#ece4d6", "chrome-2": "#f3ede2", surface: "#fbf8f2", hover: "#e2d8c7", line: "#d3c7b2", text: "#2b2520", muted: "#6f6355", accent: "#a8492a", field: "#f5efe5", danger: DANGER.light },
  },
  contrast: {
    label: "Wysoki kontrast",
    dark: { chrome: "#000000", "chrome-2": "#000000", surface: "#141414", hover: "#262626", line: "#ffffff", text: "#ffffff", muted: "#d9d9d9", accent: "#ffd400", field: "#000000", danger: "#ff7070" },
    light: { chrome: "#ffffff", "chrome-2": "#ffffff", surface: "#ffffff", hover: "#e6e6e6", line: "#000000", text: "#000000", muted: "#262626", accent: "#0038b8", field: "#ffffff", danger: "#a00000" },
  },
};

// ---- colour maths ----

function rgb(hex: string): [number, number, number] {
  const h = hex.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) || 0) as [number, number, number];
}

function toHex([r, g, b]: number[]): string {
  return "#" + [r, g, b].map((v) => Math.round(Math.min(255, Math.max(0, v!))).toString(16).padStart(2, "0")).join("");
}

/** `a` moved towards `b` by `t` (0..1). */
export function mix(a: string, b: string, t: number): string {
  const x = rgb(a);
  const y = rgb(b);
  return toHex(x.map((v, i) => v + (y[i]! - v) * t));
}

/** WCAG relative luminance. */
export function luminance(hex: string): number {
  const ch = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const [r, g, b] = rgb(hex);
  return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b);
}

/** WCAG contrast ratio (1..21). */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** Text colour on an accent background: white or a near-black tinted with the accent, whichever reads better. */
export function inkFor(accent: string): string {
  const dark = mix(accent, "#000000", 0.88);
  return contrast(accent, "#ffffff") >= contrast(accent, dark) ? "#ffffff" : dark;
}

export const isHex = (s: string) => /^#[0-9a-fA-F]{6}$/.test(s);

/** Light or dark custom theme (mirrors `CustomTheme::is_light` in Rust). */
export const isLight = (t: CustomTheme) => luminance(t.background) > 0.4;

/** The full palette of a custom theme. */
export function derive(t: CustomTheme, accent: string): Palette {
  const light = isLight(t);
  return {
    chrome: t.background,
    "chrome-2": mix(t.background, light ? "#ffffff" : "#000000", light ? 0.35 : 0.25),
    surface: t.surface,
    hover: mix(t.background, t.text, 0.05),
    line: t.line,
    text: t.text,
    muted: t.muted,
    accent,
    field: mix(t.background, t.surface, 0.45),
    danger: DANGER[light ? "light" : "dark"],
  };
}

/** Palette and mode for the current appearance; `systemDark` resolves the "system" theme. */
export function resolve(a: Appearance, systemDark: boolean): { mode: Mode; palette: Palette } {
  if (a.preset === "custom") {
    const mode: Mode = isLight(a.customTheme) ? "light" : "dark";
    return { mode, palette: derive(a.customTheme, a.accentColor) };
  }
  const mode: Mode = a.theme === "system" ? (systemDark ? "dark" : "light") : a.theme;
  const base = (PRESETS[a.preset] ?? PRESETS.halpha)[mode];
  return { mode, palette: a.customAccent ? { ...base, accent: a.accentColor } : base };
}

/** CSS variables to set on `:root`, including the derived ones. */
export function cssVars(mode: Mode, p: Palette): Record<string, string> {
  return {
    ...Object.fromEntries(Object.entries(p).map(([k, v]) => [`--${k}`, v])),
    "--accent-ink": inkFor(p.accent),
    "--scrim": mode === "dark" ? `color-mix(in srgb, ${p["chrome-2"]} 60%, transparent)` : `color-mix(in srgb, ${p.text} 32%, transparent)`,
    "--shadow": mode === "dark" ? "0 20px 50px rgb(0 0 0 / 0.45)" : `0 20px 50px color-mix(in srgb, ${p.text} 22%, transparent)`,
  };
}

/** The current palette as an editable custom theme (the editor starts from what is shown). */
export function asCustom(p: Palette, name: string): CustomTheme {
  return { name, background: p.chrome, surface: p.surface, line: p.line, text: p.text, muted: p.muted };
}

/** Accent swatches offered in the picker (the custom colour field takes any colour). */
export const ACCENTS = ["#ff6b81", "#e0a43b", "#3fb68b", "#4aa3df", "#7c6cff", "#b36ad9", "#e8664a", "#8b97a9"];
