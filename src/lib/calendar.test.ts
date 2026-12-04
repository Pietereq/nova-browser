import { describe, expect, it } from "vitest";
import { monthGrid } from "./calendar";

describe("monthGrid", () => {
  it("covers the month in whole Monday-first weeks", () => {
    // December 2026 starts on a Tuesday and ends on a Thursday.
    const g = monthGrid(new Date(2026, 11, 4));
    expect(g.length % 7).toBe(0);
    expect(g[0]).toEqual({ date: 30, inMonth: false, today: false });
    expect(g[1]).toEqual({ date: 1, inMonth: true, today: false });
    expect(g.filter((d) => d.inMonth).length).toBe(31);
    expect(g.filter((d) => d.today)).toEqual([{ date: 4, inMonth: true, today: true }]);
    expect(g[g.length - 1]).toEqual({ date: 3, inMonth: false, today: false });
  });

  it("starts on the 1st when the month begins on Monday", () => {
    const g = monthGrid(new Date(2026, 5, 10)); // June 2026 starts on a Monday
    expect(g[0]).toEqual({ date: 1, inMonth: true, today: false });
    expect(g.length).toBe(35);
  });
});
