import { describe, expect, it } from "vitest";
import type { Appearance } from "./bindings/Appearance";
import { PRESETS, contrast, cssVars, derive, inkFor, isLight, mix, resolve } from "./themes";

const base: Appearance = {
  theme: "dark", accentColor: "#ff6b81", animations: true, layout: "vertical", captionPlacement: "abovePage",
  backdrop: "mica", preset: "halpha", customAccent: false, tint: 45, tabDensity: "comfortable", tabStyle: "filled",
  animationSpeed: "normal", sidebarSide: "left", corners: "normal", font: "system", textSize: "normal", closeButton: "hover",
  fontFamily: "", bold: false, shadows: true, chromeFill: "theme", imageDim: 55, imageBlur: 0, imageOpacity: 100,
  schedule: { enabled: false, lightFrom: "07:00", darkFrom: "19:00" },
  workspaceAccent: false, captionStyle: "windows", motion: "smooth", pageGap: 8,
  customTheme: { name: "M", background: "#18202b", surface: "#232d3b", line: "#2b3646", text: "#e6eaf0", muted: "#8b97a9" },
};

describe("themes", () => {
  it("computes WCAG contrast and readable accent text", () => {
    expect(contrast("#ffffff", "#000000")).toBeCloseTo(21, 5);
    expect(contrast("#777777", "#777777")).toBeCloseTo(1, 5);
    for (const a of ["#ff6b81", "#ffd400", "#0038b8", "#3fb68b", "#ffffff", "#000000", "#7c6cff"]) {
      expect(contrast(a, inkFor(a))).toBeGreaterThanOrEqual(4.5);
    }
    expect(mix("#000000", "#ffffff", 0.5)).toBe("#808080");
  });

  it("presets keep body text readable (WCAG AA) in both modes", () => {
    for (const [name, p] of Object.entries(PRESETS)) {
      for (const mode of ["dark", "light"] as const) {
        const pal = p[mode];
        expect(contrast(pal.text, pal.chrome), `${name} ${mode} text`).toBeGreaterThanOrEqual(7);
        expect(contrast(pal.muted, pal.chrome), `${name} ${mode} muted`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(pal.accent, pal.chrome), `${name} ${mode} accent`).toBeGreaterThanOrEqual(3);
      }
    }
  });

  it("resolves presets, system mode, custom accent and custom themes", () => {
    expect(resolve(base, true).palette.chrome).toBe(PRESETS.halpha.dark.chrome);
    expect(resolve({ ...base, theme: "system" }, false).mode).toBe("light");
    expect(resolve({ ...base, preset: "ocean", customAccent: true, accentColor: "#123456" }, true).palette.accent).toBe("#123456");
    const paper = { ...base.customTheme, background: "#f4efe6", text: "#2b2520" };
    expect(isLight(paper)).toBe(true);
    const r = resolve({ ...base, preset: "custom", customTheme: paper, theme: "dark" }, true);
    expect(r.mode).toBe("light");
    expect(r.palette.accent).toBe("#ff6b81");
    expect(derive(paper, "#000000")["chrome-2"]).not.toBe(paper.background);
    expect(cssVars("dark", r.palette)["--accent-ink"]).toMatch(/^#/);
  });
});
