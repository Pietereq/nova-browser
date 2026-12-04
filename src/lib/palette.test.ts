import { describe, expect, it } from "vitest";
import { fold, score } from "./palette";

describe("palette", () => {
  it("folds Polish diacritics", () => {
    expect(fold("Zakładki ŻÓŁĆ")).toBe("zakladki zolc");
  });
  it("matches word starts in labels and keywords, label first", () => {
    expect(score("zakl", "Zakładki")).toBeGreaterThan(0);
    expect(score("nowa kar", "Nowa karta")).toBeGreaterThan(score("kar", "Nowa karta"));
    expect(score("bookmarks", "Zakładki", "bookmarks ulubione")).toBeGreaterThan(0);
    expect(score("xyz", "Zakładki")).toBe(0);
    expect(score("ust", "Ustawienia")).toBeGreaterThan(score("ust", "Historia", "ustawienia"));
    expect(score("", "cokolwiek")).toBe(1);
  });
});
