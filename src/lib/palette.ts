// Command palette matching (Stage 11): every query word must start a word of the label or its keywords, case and
// Polish diacritics ignored ("zakl" finds "Zakładki"). Pure, so it is unit-tested.

/** Lower case without diacritics (ł → l as well, which NFD does not split). */
export function fold(s: string): string {
  return s.toLocaleLowerCase("pl").normalize("NFD").replace(/\p{M}/gu, "").replace(/ł/g, "l");
}

/** Score of `query` against `text` (+ `keywords`): 0 = no match, higher = better. */
export function score(query: string, text: string, keywords = ""): number {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return 1;
  const label = fold(text);
  const hay = `${label} ${fold(keywords)}`;
  const starts = hay.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  let total = 0;
  for (const w of words) {
    if (starts.some((s) => s.startsWith(w))) total += label.split(/[^\p{L}\p{N}]+/u).some((s) => s.startsWith(w)) ? 3 : 2;
    else if (hay.includes(w)) total += 1;
    else return 0;
  }
  return total + (label.startsWith(words[0]!) ? 2 : 0);
}
