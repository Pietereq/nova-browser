# Changelog

All notable changes to this project are documented here. Format based on Keep a Changelog; versions follow SemVer.

## [2.3.2] - 2026-12-06

### Changed (D-037)
- The background image is now the new tab page's background, set in Dostosuj → Nowa karta (with dimming, blur and
  visibility). It used to fill only the window frame around the page, where it was hardly visible.

## [2.3.1] - 2026-12-06

### Added (D-036)
- New tab clock: digital or with hands, in the middle or a corner, three sizes, optional seconds and date.

### Fixed (D-036)
- Tabs on top: the page was squeezed into a thin strip at the left edge; tabs were too small.
- The taskbar icon showed as a broken square on some PCs.
- Acrylic/Mica stays while another window (such as the Start menu) is active.
- macOS-style caption buttons: hover symbols centred.
- The workspace badge no longer touches the sidebar edge.
- Choosing a background image now reports success or the reason it failed.

## [2.3.0] - 2026-12-06

### Added (D-035)
- Layout "Karty u góry": tabs in a strip across the top of the window, the address bar under them (style "Karty u góry").
- Background image: blur and visibility; the new tab page can use the image too.
- New tab page: "Dostosuj stronę" button, cards for search, an analog clock and a timer.

### Fixed (D-035)
- Interface size "Duża": the top bar did not fit and the sidebar's close buttons were hidden under the page.
- Typing in the address bar stuttered (the suggestion list closed and reopened on each key).
- YouTube loaded and played slower because of the ad remover's document-wide observer.
- The page lagged behind the sidebar animation.
- The window changed colour while another window was active (Mica/Acrylic).
- Sharper taskbar and Alt+Tab icons.

## [2.2.2] - 2026-12-05

### Added (D-034)
- "Zaktualizuj teraz" in Settings → Inne: NOVA downloads the new version, checks it against the published checksum,
  installs it with a progress window only and starts again with your tabs. Replaces downloading the installer in a tab.

## [2.2.1] - 2026-12-05

### Fixed (D-033)
- Picking a style in "Dostosuj" left the page in its old place, covering the address field.
- The hidden sidebar slid back by itself while the pointer rested on the window edge.
- The Zen style had no address field on screen.

### Changed (D-033)
- The hidden sidebar slides out beside the page and the page moves over and keeps playing; it stays out while the
  pointer is on it or a menu is open.

## [2.2.0] - 2026-12-05

### Changed
- New default look (D-031), laid out like Zen: one top bar with the address field across the whole width, a
  bookmarks bar, the tab sidebar hidden behind the left window edge, a "⋯" menu with the panels and settings.
  Existing settings that still had the old default look move to it; the old look is the style "Klasyczny".
- Settings open as a page over the content area, with sections on the left and a search on top.

### Added
- Bookmarks bar (folders open as a menu, overflow under "»"), switchable in Dostosuj.
- Sidebar button at the start of the top bar: hide or pin the tab sidebar.
- D-032: the newest downloads at the bottom of the sidebar (as in Zen) and a downloads button in the top bar that
  stays for the session; "Wyczyść" closes the unpinned tabs with "Cofnij" in the notice; tab count on the sidebar
  button while the sidebar is hidden; a copy-address button; "Przywróć zamkniętą kartę" in the "⋯" menu.

### Changed (D-032)
- An empty bookmarks bar takes no room.

## [2.1.0] - 2026-12-05

### Added
- Stage 15 (D-029). Browser styles in "Dostosuj": NOVA, Zen, Brave, macOS, Windows 11, each with a small preview;
  every part stays adjustable on its own. Hidden sidebar that slides out above the page when the pointer reaches the
  window edge. macOS-style caption buttons (three coloured dots on the left). Space around the page (0–24 px) and
  rounded page corners. Smooth or springy motion: controls react to presses, tabs slide in and fold away.
- Search engine choice: Google, Bing, DuckDuckGo, Brave Search, Startpage, Ecosia, Qwant, Yahoo or your own.
  Search shortcuts in the address bar (`yt koty`, `w Kraków`, `gh nova`), eight built in and editable.
- YouTube ad removal: video ads are taken out of the player data before the player reads them, ads that still start
  are skipped, ad slots in the feed are hidden.
- A speaker on tabs that play sound, click to mute. Tab menu and Ctrl+K: mute, copy address, duplicate tab, styles.
- App icon (window, taskbar, installer) and the logo in Settings → O aplikacji.
- Update check (D-030): once a day NOVA asks GitHub for the newest release and shows a notice when there is a newer
  version, with a button that downloads its setup program. It can be turned off; nothing installs on its own.
- Settings are split into tabs: Ogólne, Prywatność, Wydajność i skróty, Inne. Searching looks through all of them.
  The new "Inne" tab holds updates, the data folder and information about the app.
- Selftest phase `styles`; the adblock phase checks a real YouTube page.

### Fixed
- The minimize, maximize and close buttons did not respond to the mouse (the native layer above them let clicks
  through to WebView2). Keyboard activation worked, which hid the problem from the earlier tests.

## [2.0.0] - 2026-12-04

Released as a setup program (`NOVA-Browser-2.0.0-setup.exe`) instead of a zip.

### Added
- Stage 12d (D-028). Shortcut editor in Settings: give any of 14 commands another key or turn it off, with search,
  conflict checks and reset; works in the interface and inside pages. New tab cards: recently and most visited pages,
  a note, a task list, a calendar, in your order and 1–3 columns. The accent can follow the active workspace's colour.
  Selftest phase `keys-widgets`.
- Installer: per-user install without administrator rights, Start menu entries "NOVA Browser" and "NOVA (tryb
  awaryjny)", uninstaller in Windows settings. Data from 1.0 is kept.
- Stage 12c: customize center (D-027). Sections, option search, undo/redo and per-section reset in "Dostosuj";
  sidebar block order (drag and drop), top bar at the bottom, focus mode (Ctrl+Shift+F), adaptive sidebar collapse;
  any installed font, bold text, shadows, slow animations; gradient or image behind the bars; light/dark schedule;
  user CSS for NOVA's interface with `[data-nova]` hooks; saved setups (save, apply, rename, duplicate, delete);
  `--safe-mode`; styles "Programista" and "Adres na dole". Selftest phase `customize-center`.

### Fixed
- Look file export, import and reset in "Dostosuj" failed with "Command not found" (missing IPC permissions).

## [1.0.0] - 2026-12-04

First public release: everything from stages 1-12b below.

### Added
- Stage 12b: customization (D-026). "Dostosuj" drawer with ready-made styles; sidebar on the left or right; corners,
  interface font and size, close-button visibility; show or hide every toolbar button and sidebar section; new-tab
  page with greeting, clock, bookmark tiles and background; `.novalook` export/import and reset of the whole look;
  search in Settings. Selftest phase `customize`.
- Stage 12: optimization (D-025). Settings section "Wydajność": number of loaded tabs (2–16, default 4) and background
  sleep of hidden tabs (WebView2 suspend, default after 5 minutes, never for tabs playing sound). Benchmark mode
  (`bench` feature, `scripts/bench.ps1`) with Chrome comparison; selftest phase `performance`.
- Stage 11: extras (D-024). Command palette (Ctrl+K); DevTools (F12); downloads manager (Ctrl+J) replacing
  WebView2's flyout, per profile, with pause/resume/cancel, open, show in folder and a progress ring on the sidebar
  button (profile migration 0005); reading mode (F9, book icon in the address bar) from an own text-only extractor;
  profile rename and colour; deleting a profile now deletes its data (NOVA files and WebView2 profile). PDF viewer and
  Picture-in-Picture verified. Selftest phase `extras`.
- Stage 10: personalization (D-023). Six themes in dark and light (Hα, Grafit, Las, Ocean, Papier, Wysoki kontrast),
  any accent colour with automatic readable text, a custom theme from five base colours with contrast warnings,
  `.novatheme` export/import, colours of Chrome Web Store themes (link or `.crx`), tab density and active-tab styles,
  Mica Alt and Acrylic backdrops with a tint slider, animation speed. Selftest phase `personalization`.
- Stage 9: browser extensions per profile (D-022). Install from a Chrome Web Store / Edge Add-ons link, a `.crx`
  file or an unpacked folder; CRX3 signatures checked with Windows CNG (new crate `nova-extensions`, new dependency
  `zip`); consent screen with permissions in Polish; puzzle menu and pinned icons; extensions panel (turn on/off,
  pin, remove, permissions, check for updates); popups sized to their page, closing on focus loss; daily automatic
  updates that keep extension data, updates asking for more permissions wait for consent. Profile migration 0004.
  The "Zainstaluj w NOVA" button on store pages is built but off until the owner reviews the store terms.
- Stage 6b: import of open tabs (Chromium `Sessions/` SNSS, best-effort; Firefox `sessionstore*.jsonlz4` via
  `lz4_flex`). Web pages only, at most 500, into a new workspace "Z <browser>", loaded lazily; pinned state kept.
- Stage 6a: import from other browsers (D-019). New crate `nova-import` finds Chrome, Edge, Brave, Opera/Opera GX
  and Firefox profiles and reads their bookmarks (with folders) and history from temporary copies. Import wizard
  (bookmarks panel "Importuj", Settings → Import danych): source, preview with counts, choice of data and NOVA
  profile, report. Repeated imports add no duplicates. Bookmark folders: tree in the bookmarks panel, new folder,
  rename, move (drag or "Przenieś do"), delete with confirmation. Profile migration 0002.
- Stage 5b: split view (D-018). Two tabs side by side as one pair in the tab list ("Podziel z…" / "Zakończ podział"
  in the tab menu), draggable divider (also with the arrow keys), focus ring on the focused page, clicking into a page
  focuses it, the address bar and shortcuts act on the focused page, overlays cover both pages, the pair is saved with
  its ratio and restored (also after a crash). `app.db` migration 0004. Engine event `Focused`.
- Stage 5a: workspaces (one profile each, switcher icons at the bottom of the sidebar, Ctrl+Alt+1..9, create/edit/
  delete dialog), tab groups (name, colour, collapse, drag into and out of groups, group menu), moving tabs between
  workspaces (another profile reopens the page, with a notice), closed tabs persisted per workspace, tab search across
  all workspaces (Ctrl+Shift+A), crash recovery with the notice "NOVA nie została poprawnie zamknięta. Przywrócono
  karty." and "Zacznij od pustej". `app.db` migration 0003. `scripts/crash-test.ps1` (kill + restore) runs in
  `check.ps1 -SelfTest`.
- Stage 4 (basic browser): tabs owned by Rust (`nova-tabs`: order, pinned first, opener-aware placement and close,
  reopen closed tabs, at most 4 live views with least-recently-used discard), session restore with lazy loading
  (`app.db` migration 0002), per-profile `nova.db` with history (FTS5 search, Polish diacritics folded) and flat
  bookmarks, address-bar suggestions from bookmarks and history, favicons, links with `target=_blank` and
  `window.open` open as tabs next to their opener, keyboard shortcuts in the UI and inside pages
  (Ctrl+T/W/Shift+T/Tab/1-9/L/D/H, Alt+D, F6), tab context menu, drag to reorder, history and bookmarks panels,
  pages follow the NOVA theme through `prefers-color-scheme`. Info notices clear themselves after 4 s.
  Mica window backdrop (Windows 11), setting `appearance.backdrop` (Mica / solid), follows the theme live (D-016).
- Stage 3 (UI shell): Hα design (dark/light/system), frameless window with own caption buttons and Windows 11
  Snap Layouts, vertical and top-bar layouts switchable live, caption buttons above the page or in the sidebar,
  address bar with back/forward/reload/stop, collapsible + resizable sidebar, settings panel (appearance, profiles)
  shown above the page through a page snapshot (D-014). Self-test extended to 22 checks including 8 UI checks.

### Changed
- Stage 5b: `content_capture` returns a list of page snapshots with their rectangles (two in a split view).
- Stage 5a: `tab_set_profile` removed and the "profile for new tabs" setting dropped: new tabs use the current
  workspace's profile (D-017). `tab_new` no longer takes a profile; `tab_move` takes a target group.
- Shortcuts are ignored while AltGr is held (Polish characters typed with AltGr no longer trigger shortcuts).
- `view_*` IPC commands replaced by `tab_*`, `content_*`, `history_*`, `bookmark*` and `suggest` (32 commands).

### Fixed
- Process memory diagnostics could count unrelated processes after process-id reuse (D-025).
- Content views were covered by the UI webview (Stage 2): each view now has its own raised host window.

### Added (earlier stages)
- Stage 2 (foundation): Cargo workspace with `nova-security` (navigation/URL policy, `Secret<T>`), `nova-storage`
  (SQLite WAL, versioned migrations), `nova-data` (typed settings with merge-patch and recovery, profiles) and
  `nova-engine` (own WebView2 controllers in one shared environment, profiles, navigation events). Tauri app with
  14 capability-restricted IPC commands, structured `AppError`, rolling logs, ts-rs bindings, a Svelte test shell,
  `scripts/check.ps1` and a debug `--selftest` (13/13). See `docs/TESTING.md`.
- Stage 1: throwaway proof of concept in `poc/` (Tauri 2 multiwebview + direct WebView2 COM): tabs, navigation, profiles, IPC isolation, TrySuspend, request interception, MV3 extensions, CRX3 store download/verification, memory/CPU sampling, automated self-test (27/27 + 12/12 pass). Report: `docs/POC-REPORT.md`.
- Stage 0: architecture, decision log, security model, roadmap and testing strategy (`docs/`). No code yet.
