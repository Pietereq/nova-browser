// User-facing texts for engine block reasons (codes come from nova_security::BlockReason::code).
const BLOCK: Record<string, string> = {
  "javascript-url": "Zablokowano adres javascript: (może uruchomić kod na stronie).",
  "local-file": "Zablokowano otwieranie plików z dysku. Ta funkcja pojawi się później z osobną zgodą.",
  "dangerous-protocol": "Zablokowano niebezpieczny protokół systemowy.",
  "external-protocol": "Strona chciała otworzyć zewnętrzną aplikację. Zablokowano (pytanie o zgodę pojawi się później).",
  malformed: "Nieprawidłowy adres.",
  "new-window": "Strona chciała otworzyć nową kartę z zablokowanym adresem.",
};

export function blockMessage(code: string): string {
  return BLOCK[code] ?? "Zablokowano nawigację.";
}

/** What the address bar shows for a page URL: the full URL, without a trailing slash on bare hosts. */
export function displayUrl(url: string): string {
  try {
    const u = new URL(url);
    if ((u.protocol === "https:" || u.protocol === "http:") && u.pathname === "/" && !u.search && !u.hash) {
      return `${u.protocol}//${u.host}`;
    }
    return url;
  } catch {
    return url;
  }
}

export function isSecure(url: string): boolean {
  return url.startsWith("https://");
}

/** Host for display ("" when the URL has none). */
export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return "";
  }
}
