// Words and helpers for browser extensions (D-022). Permissions come from Rust grouped; the UI names them.
import type { Permission } from "./bindings/Permission";
import type { Source } from "./bindings/Source";

/** Polish label of a permission group and whether it deserves a warning on the consent screen. */
export const PERMISSIONS: Record<Permission, { label: string; risky: boolean }> = {
  allSites: { label: "Odczyt i zmiana danych na wszystkich stronach", risky: true },
  someSites: { label: "Odczyt i zmiana danych na wybranych stronach", risky: false },
  tabs: { label: "Adresy i tytuły otwartych kart", risky: false },
  history: { label: "Odczyt i zmiana historii przeglądania", risky: true },
  bookmarks: { label: "Odczyt i zmiana zakładek", risky: false },
  downloads: { label: "Zarządzanie pobranymi plikami", risky: false },
  cookies: { label: "Odczyt i zmiana ciasteczek", risky: true },
  requests: { label: "Blokowanie lub zmiana żądań sieciowych", risky: false },
  clipboard: { label: "Dostęp do schowka", risky: false },
  notifications: { label: "Wyświetlanie powiadomień", risky: false },
  storage: { label: "Przechowywanie własnych danych", risky: false },
  scripting: { label: "Uruchamianie skryptów na stronach", risky: false },
  nativeMessaging: { label: "Komunikacja z programami zainstalowanymi na komputerze", risky: true },
  debugger: { label: "Pełny dostęp do stron przez debuger", risky: true },
  management: { label: "Zarządzanie innymi rozszerzeniami", risky: true },
  privacy: { label: "Zmiana ustawień prywatności", risky: true },
  proxy: { label: "Przekierowanie ruchu przez serwer proxy", risky: true },
  geolocation: { label: "Dostęp do położenia", risky: false },
  sidePanel: { label: "Panel boczny", risky: false },
  other: { label: "Inne uprawnienia", risky: false },
};

export const SOURCES: Record<Source, string> = {
  chrome: "Chrome Web Store",
  edge: "Edge Add-ons",
  crx: "Plik .crx",
  folder: "Folder (rozpakowane)",
};

/** Risky permissions first, then in the order Rust sent them. */
export function sortPermissions(list: Permission[]): Permission[] {
  return [...list].sort((a, b) => Number(PERMISSIONS[b].risky) - Number(PERMISSIONS[a].risky));
}

/**
 * The extension id of a Chrome Web Store or Edge Add-ons detail page, or null. Mirrors
 * `nova_extensions::parse_store_link` for the address-bar button; Rust checks the link again.
 */
export function storeExtensionId(url: string): string | null {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (u.protocol !== "https:") return null;
  const host = u.hostname.toLowerCase();
  const path = u.pathname;
  const detail =
    host === "chromewebstore.google.com"
      ? path.startsWith("/detail/")
      : host === "chrome.google.com"
        ? path.startsWith("/webstore/detail/")
        : host === "microsoftedge.microsoft.com" && path.startsWith("/addons/detail/");
  if (!detail) return null;
  return path.split("/").find((s) => /^[a-p]{32}$/.test(s)) ?? null;
}

/**
 * The "Zainstaluj w NOVA" button on store pages (D-022) stays off until the owner has reviewed the stores'
 * terms. Installing from a pasted store link works either way.
 */
export const STORE_PAGE_BUTTON = false;
