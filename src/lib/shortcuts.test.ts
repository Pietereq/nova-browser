import { describe, expect, it } from "vitest";
import type { KeyBindings } from "./bindings/KeyBindings";
import { chordLabel, chordOf, KEY_ACTIONS, keyProblem, shortcutFor } from "./shortcuts";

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

const none = Object.fromEntries(KEY_ACTIONS.map((a) => [a.id, ""])) as KeyBindings;

describe("user keymap", () => {
  it("moves and turns off shortcuts, leaving the rest", () => {
    const keys = { ...none, focusAddress: "Ctrl+KeyE", reader: "none", newTab: "Ctrl+Shift+KeyN" };
    expect(shortcutFor(k("KeyE", { c: true }), keys)).toEqual({ ui: "focusAddress" });
    expect(shortcutFor(k("KeyL", { c: true }), keys)).toBeNull();
    expect(shortcutFor(k("F6"), keys)).toBeNull();
    expect(shortcutFor(k("F9"), keys)).toBeNull();
    expect(shortcutFor(k("KeyN", { c: true, s: true }), keys)).toEqual({ tab: { kind: "newTab" } });
    expect(shortcutFor(k("KeyT", { c: true }), keys)).toBeNull();
    expect(shortcutFor(k("KeyD", { c: true }), keys)).toEqual({ ui: "bookmark" });
    expect(shortcutFor(k("Digit2", { c: true }), keys)).toEqual({ tab: { kind: "selectTab", number: 2 } });
  });

  it("reads chords and explains why one cannot be used", () => {
    expect(chordOf(k("KeyT", { c: true, s: true }))).toBe("Ctrl+Shift+KeyT");
    expect(chordOf(k("Space", { c: true }))).toBeNull();
    expect(chordLabel("Ctrl+Shift+KeyT")).toBe("Ctrl+Shift+T");
    expect(keyProblem(none, "palette", "Ctrl+KeyT")).toMatch(/Nowa karta/);
    expect(keyProblem({ ...none, newTab: "Ctrl+KeyN" }, "palette", "Ctrl+KeyT")).toBeNull();
    expect(keyProblem(none, "palette", "Ctrl+Alt+KeyK")).toMatch(/AltGr/);
    expect(keyProblem(none, "palette", "Ctrl+KeyC")).toMatch(/edycji/);
    expect(keyProblem(none, "palette", "Shift+KeyK")).toMatch(/Ctrl albo Alt/);
    expect(keyProblem(none, "palette", "F2")).toBeNull();
    expect(keyProblem(none, "palette", "Ctrl+KeyK")).toBeNull(); // its own chord
  });
});
