import { describe, expect, it } from "vitest";
import { shortcutFor } from "./shortcuts";

const k = (code: string, mods: { c?: boolean; s?: boolean; a?: boolean; m?: boolean } = {}) => ({
  key: "",
  code,
  ctrlKey: !!mods.c,
  shiftKey: !!mods.s,
  altKey: !!mods.a,
  metaKey: !!mods.m,
});

describe("shortcutFor", () => {
  it("maps tab shortcuts like the engine table", () => {
    expect(shortcutFor(k("KeyT", { c: true }))).toEqual({ tab: { kind: "newTab" } });
    expect(shortcutFor(k("KeyT", { c: true, s: true }))).toEqual({ tab: { kind: "reopenClosedTab" } });
    expect(shortcutFor(k("KeyW", { c: true }))).toEqual({ tab: { kind: "closeTab" } });
    expect(shortcutFor(k("Tab", { c: true }))).toEqual({ tab: { kind: "nextTab" } });
    expect(shortcutFor(k("Tab", { c: true, s: true }))).toEqual({ tab: { kind: "previousTab" } });
    expect(shortcutFor(k("Digit3", { c: true }))).toEqual({ tab: { kind: "selectTab", number: 3 } });
    expect(shortcutFor(k("Digit9", { c: true }))).toEqual({ tab: { kind: "lastTab" } });
  });
  it("maps UI shortcuts", () => {
    expect(shortcutFor(k("KeyL", { c: true }))).toEqual({ ui: "focusAddress" });
    expect(shortcutFor(k("KeyD", { a: true }))).toEqual({ ui: "focusAddress" });
    expect(shortcutFor(k("F6"))).toEqual({ ui: "focusAddress" });
    expect(shortcutFor(k("KeyD", { c: true }))).toEqual({ ui: "bookmark" });
    expect(shortcutFor(k("KeyH", { c: true }))).toEqual({ ui: "history" });
    expect(shortcutFor(k("F5"))).toEqual({ ui: "reload" });
    expect(shortcutFor(k("KeyR", { c: true }))).toEqual({ ui: "reload" });
    expect(shortcutFor(k("ArrowLeft", { a: true }))).toEqual({ ui: "back" });
    expect(shortcutFor(k("KeyK", { c: true }))).toEqual({ ui: "palette" });
    expect(shortcutFor(k("KeyJ", { c: true }))).toEqual({ ui: "downloads" });
    expect(shortcutFor(k("F12"))).toEqual({ ui: "devtools" });
    expect(shortcutFor(k("F9"))).toEqual({ ui: "reader" });
  });
  it("maps workspace and tab-search shortcuts", () => {
    expect(shortcutFor(k("Digit1", { c: true, a: true }))).toEqual({ tab: { kind: "selectWorkspace", number: 1 } });
    expect(shortcutFor(k("Digit9", { c: true, a: true }))).toEqual({ tab: { kind: "selectWorkspace", number: 9 } });
    expect(shortcutFor(k("Digit0", { c: true, a: true }))).toBeNull();
    expect(shortcutFor(k("KeyA", { c: true, s: true }))).toEqual({ ui: "searchTabs" });
    expect(shortcutFor(k("KeyL", { c: true, s: true }))).toEqual({ ui: "passwords" });
    // AltGr reports Ctrl+Alt plus the AltGraph modifier: it types characters, never switches workspaces.
    const altGr = { ...k("Digit2", { c: true, a: true }), getModifierState: (m: string) => m === "AltGraph" };
    expect(shortcutFor(altGr)).toBeNull();
  });
  it("ignores everything else", () => {
    expect(shortcutFor(k("KeyT"))).toBeNull();
    expect(shortcutFor(k("KeyW", { c: true, a: true }))).toBeNull(); // AltGr+W on Polish layouts
    expect(shortcutFor(k("KeyC", { c: true }))).toBeNull(); // copy stays native
    expect(shortcutFor(k("KeyT", { m: true }))).toBeNull();
    expect(shortcutFor(k("Digit0", { c: true }))).toBeNull();
  });
});
