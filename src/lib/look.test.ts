import { describe, expect, it } from "vitest";
import type { LookDoc } from "./api";
import type { Settings } from "./bindings/Settings";
import { cssProblem, lookOf, LookHistory, moveBlock, resetPatch, scheduledMode } from "./look";

const doc = (corners: string) => ({ appearance: { corners } }) as unknown as LookDoc;

describe("look history", () => {
  it("undoes and redoes, and a new change clears redo", () => {
    const h = new LookHistory(3);
    h.push(doc("a"));
    h.push(doc("a")); // same look twice is one step
    h.push(doc("b"));
    expect(h.undo.length).toBe(2);
    expect(h.back(doc("c"))).toEqual(doc("b"));
    expect(h.forward(doc("b"))).toEqual(doc("c"));
    h.back(doc("c"));
    h.push(doc("x"));
    expect(h.redo).toEqual([]);
    h.push(doc("y"));
    h.push(doc("z"));
    expect(h.undo.length).toBe(3); // limit
    expect(new LookHistory().back(doc("q"))).toBeNull();
  });
});

describe("helpers", () => {
  it("copies the look of reactive (proxied) settings", () => {
    const raw = { appearance: { corners: "round" }, toolbar: {}, newTab: {}, sidebar: {}, arrangement: {}, advanced: {}, privacy: {} };
    const look = lookOf(new Proxy(raw, {}) as unknown as Settings);
    expect(look.appearance).toEqual({ corners: "round" });
    expect("privacy" in look).toBe(false);
  });

  it("builds a section reset from the defaults", () => {
    const defaults = { appearance: { corners: "normal", font: "system", preset: "halpha" }, toolbar: { history: true } } as unknown as LookDoc;
    expect(resetPatch("buttons", defaults)).toEqual({ toolbar: { history: true } });
    const p = resetPatch("elements", defaults) as { appearance: Record<string, unknown> };
    expect(p.appearance.corners).toBe("normal");
    expect("preset" in p.appearance).toBe(false);
  });

  it("follows the theme schedule, also across midnight", () => {
    const at = (h: number, m = 0) => new Date(2026, 0, 1, h, m);
    const day = { enabled: true, lightFrom: "07:00", darkFrom: "19:00" };
    expect(scheduledMode(day, at(6, 59))).toBe("dark");
    expect(scheduledMode(day, at(7))).toBe("light");
    expect(scheduledMode(day, at(19))).toBe("dark");
    const night = { enabled: true, lightFrom: "22:00", darkFrom: "02:00" };
    expect(scheduledMode(night, at(23))).toBe("light");
    expect(scheduledMode(night, at(1))).toBe("light");
    expect(scheduledMode(night, at(12))).toBe("dark");
  });

  it("moves sidebar blocks", () => {
    expect(moveBlock(["navigation", "address", "tabs", "workspaces", "footer"], 1, 4)).toEqual(["navigation", "tabs", "workspaces", "footer", "address"]);
    expect(moveBlock(["navigation", "address"], 0, -5)).toEqual(["navigation", "address"]);
  });

  it("finds broken CSS", () => {
    expect(cssProblem(".a { color: red }")).toBeNull();
    expect(cssProblem('.a::after { content: "}" }')).toBeNull();
    expect(cssProblem(".a { color: red")).toMatch(/Brakuje/);
    expect(cssProblem(".a { }\n}")).toMatch(/wierszu 2/);
    expect(cssProblem("/* x")).toMatch(/komentarz/);
  });
});
