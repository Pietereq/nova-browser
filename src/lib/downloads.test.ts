import { describe, expect, it } from "vitest";
import { fileName, formatBytes, formatEta, reasonText } from "./downloads";

describe("downloads helpers", () => {
  it("takes the file name of a path", () => {
    expect(fileName("C:\\Users\\a\\Downloads\\plik (1).zip")).toBe("plik (1).zip");
    expect(fileName("/tmp/x.pdf")).toBe("x.pdf");
    expect(fileName("x")).toBe("x");
  });
  it("formats sizes", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1,5 KB");
    expect(formatBytes(20 * 1024 * 1024)).toBe("20 MB");
  });
  it("formats remaining time", () => {
    expect(formatEta(1000, 100)).toBe("10 s");
    expect(formatEta(600_000, 1000)).toBe("10 min");
    expect(formatEta(3_900_000, 1000)).toBe("1 godz. 5 min");
    expect(formatEta(10, 0)).toBeNull();
  });
  it("names failure reasons", () => {
    expect(reasonText("network")).toBe("Błąd sieci");
    expect(reasonText("weird")).toBe("Nieudane");
  });
});
