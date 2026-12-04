import { describe, expect, it } from "vitest";
import { ENGINES, presetOf, templateProblem } from "./search";

describe("search engines", () => {
  it("offers valid https templates and recognises them", () => {
    for (const e of ENGINES) {
      expect(templateProblem(e.url)).toBeNull();
      expect(presetOf(e.url)).toBe(e.id);
    }
    expect(presetOf("https://example.com/?s={query}")).toBe("custom");
  });

  it("explains a bad custom template", () => {
    expect(templateProblem("https://example.com/")).toMatch(/\{query\}/);
    expect(templateProblem("http://example.com/?q={query}")).toMatch(/https/);
    expect(templateProblem("nonsense {query}")).toMatch(/poprawny/);
  });
});
