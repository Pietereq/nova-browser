import { describe, expect, it } from "vitest";
import { blockMessage, displayUrl, isSecure } from "./messages";

describe("messages", () => {
  it("maps known block codes and falls back for unknown ones", () => {
    expect(blockMessage("javascript-url")).toContain("javascript:");
    expect(blockMessage("external-protocol")).toContain("zewnętrzną aplikację");
    expect(blockMessage("something-new")).toBe("Zablokowano nawigację.");
  });

  it("trims only a bare trailing slash", () => {
    expect(displayUrl("https://example.com/")).toBe("https://example.com");
    expect(displayUrl("https://example.com/a/")).toBe("https://example.com/a/");
    expect(displayUrl("https://example.com/?q=1")).toBe("https://example.com/?q=1");
    expect(displayUrl("not a url")).toBe("not a url");
  });

  it("treats only https as secure", () => {
    expect(isSecure("https://a.b")).toBe(true);
    expect(isSecure("http://a.b")).toBe(false);
  });
});
