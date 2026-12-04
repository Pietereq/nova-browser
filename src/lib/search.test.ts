import { describe, expect, it } from "vitest";
import { ENGINES, keywordOf, keywordProblem, presetOf, templateProblem } from "./search";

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

describe("search shortcuts", () => {
  const kws = [
    { keyword: "yt", name: "YouTube", urlTemplate: "https://www.youtube.com/results?search_query={query}" },
    { keyword: "w", name: "Wikipedia", urlTemplate: "https://pl.wikipedia.org/w/index.php?search={query}" },
  ];
  it("matches the first word, like the address bar in Rust", () => {
    expect(keywordOf("yt  koty ", kws)).toEqual({ keyword: kws[0], query: "koty" });
    expect(keywordOf("!W Łódź", kws)?.keyword.name).toBe("Wikipedia");
    expect(keywordOf("yt", kws)).toBeNull();
    expect(keywordOf("youtube koty", kws)).toBeNull();
  });
  it("explains a bad shortcut", () => {
    expect(keywordProblem({ ...kws[0]!, keyword: "Y T" }, kws, 0)).toMatch(/małych liter/);
    expect(keywordProblem({ ...kws[1]!, keyword: "yt" }, kws, 1)).toMatch(/już jest/);
    expect(keywordProblem({ keyword: "x", name: "X", urlTemplate: "http://x/?q={query}" }, kws, -1)).toMatch(/https/);
    expect(keywordProblem({ keyword: "ż", name: "Ż", urlTemplate: "https://x.pl/?q={query}" }, kws, -1)).toBeNull();
  });
});
