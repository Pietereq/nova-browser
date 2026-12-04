// Search engines offered in Settings (D-029). The setting itself stays a name plus an https URL template with
// {query}, validated in Rust, so any engine works; these are only the ready-made choices.

export type EnginePreset = { id: string; name: string; url: string };

export const ENGINES: EnginePreset[] = [
  { id: "google", name: "Google", url: "https://www.google.com/search?q={query}" },
  { id: "bing", name: "Bing", url: "https://www.bing.com/search?q={query}" },
  { id: "duckduckgo", name: "DuckDuckGo", url: "https://duckduckgo.com/?q={query}" },
  { id: "brave", name: "Brave Search", url: "https://search.brave.com/search?q={query}" },
  { id: "startpage", name: "Startpage", url: "https://www.startpage.com/do/search?q={query}" },
  { id: "ecosia", name: "Ecosia", url: "https://www.ecosia.org/search?q={query}" },
  { id: "qwant", name: "Qwant", url: "https://www.qwant.com/?q={query}" },
  { id: "yahoo", name: "Yahoo", url: "https://search.yahoo.com/search?p={query}" },
];

/** The preset matching a stored engine, or "custom". */
export function presetOf(urlTemplate: string): string {
  return ENGINES.find((e) => e.url === urlTemplate)?.id ?? "custom";
}

/** Checks a custom template the same way Rust does; a Polish reason, or null when it is fine. */
export function templateProblem(url: string): string | null {
  if (!url.includes("{query}")) return "Adres musi zawierać {query} w miejscu wyszukiwanej frazy.";
  try {
    if (new URL(url.replace("{query}", "test")).protocol !== "https:") return "Adres musi zaczynać się od https://.";
  } catch {
    return "To nie jest poprawny adres.";
  }
  return null;
}
