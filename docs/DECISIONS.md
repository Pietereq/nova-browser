# NOVA Browser — Decision Log

Format: each decision has an ID, status (`Proposed` / `Accepted` / `Rejected` / `Superseded`), context, options, choice, consequences.
Nothing becomes `Accepted` without the project owner's approval.

---

## D-001 — Browser engine: WebView2 vs CEF (Chrome runtime)

**Status:** Accepted (2026-12-03) — *WebView2 first, gated by a Stage 1 PoC with an explicit exit criterion.*

### Comparison

| Criterion | WebView2 (Evergreen) via Tauri 2 | CEF with Chrome style/runtime |
|---|---|---|
| **Extension compatibility** | Partial. `AddBrowserExtension` installs **unpacked** extensions per profile (Tauri: `browser_extensions_enabled` + `extensions_path`). MV3 service workers, content scripts and declarativeNetRequest are expected to work. **Missing/limited:** no toolbar/action UI (we must host popups ourselves by opening `chrome-extension://<id>/popup.html` in our own webview), no Chrome Web Store install flow, `chrome.tabs`/`chrome.windows` only see what the engine knows about — each of our tabs is an independent WebView, so tab-aware extensions may misbehave. *(all PoC)* | Much better. Chrome style uses Chrome's own extension system: Web Store install, action popups, `chrome.tabs` aware of Chrome-style browsers. Still not 100% (some UI pieces depend on Chrome's browser frame and Views). |
| **RAM (app overhead)** | Low app overhead; engine processes shared with system runtime binaries (not memory — each app has its own processes). Comparable to Edge per tab. | Similar per-tab cost (same Chromium); slightly more baseline because no OS sharing of binaries/pages. |
| **Installer size** | ~5–15 MB (runtime preinstalled on Windows 11) | ~120–200 MB installer, ~300+ MB on disk (Chromium bundled) |
| **Engine control** | Only via WebView2 API surface. No command-line switches beyond allowed `AdditionalBrowserArguments`, no source patches. | Full: build flags, switches, can patch Chromium. |
| **Updating Chromium** | **Automatic by Microsoft** (security fixes without our release). | **Our responsibility** — every Chromium security release (≈ every 1–2 weeks) requires rebuilding/shipping. Missing one = shipping known exploitable bugs. |
| **Stability** | Mature, used by Office/Teams/Outlook. Runtime updates can occasionally change behaviour under us. | Mature (Spotify, Steam). Rust bindings (`cef-rs`) and Tauri CEF backend are young. |
| **Rust/Tauri integration** | First-class (Tauri's default on Windows). Multi-webview API is `unstable` feature. | Tauri CEF backend is experimental; otherwise hand-written integration via `cef` crate — large effort. |
| **Maintenance cost** | Low | High (update cadence, binary size, build infra, signing ~300 MB) |

### PoC outcome (2026-12-03)
Exit criterion met — uBO Lite, Dark Reader and Bitwarden (popup) work. See `docs/POC-REPORT.md`. Stage 1 accepted by owner (2026-12-03) — WebView2 confirmed.

### Recommendation
Start with **WebView2**. It fits every requirement except possibly *full* extension compatibility, and its
automatic engine security updates are a major advantage for a single-developer project.

**Exit criterion (proposed):** if the Stage 1 PoC shows that **uBlock Origin Lite** (or equivalent MV3 blocker),
**Bitwarden**, and **one popup-centric extension** (e.g. Dark Reader) cannot be made to work acceptably, we stop
and re-evaluate CEF before Stage 2. Because modules 3–7 and 9, 11, 13–15 are engine-agnostic crates, a later engine
switch would mostly replace `nova-engine` + `engine_host`, not the whole app.

---

## D-002 — Extension strategy

**Status:** Proposed — store install path (point 2) approved for evaluation in the Stage 1 PoC (2026-12-03). PoC: CRX3 download + signature/ID verification + install works; store pages' own install button does not; publisher key must be written to `manifest.json` to keep store IDs; WebView2 grants all permissions silently → our own consent screen is mandatory. Owner (2026-12-03): plan our own "Install in NOVA" button for Stage 9, with a review of Chrome Web Store / Edge Add-ons terms before release.

1. Support **unpacked** and **.crx** installs (we unpack CRX ourselves, after verifying the CRX3 signature).
2. "Install from store": Chrome Web Store / Edge Add-ons pages can be opened, and we intercept the download of
   the CRX (`clients2.google.com/service/update2/crx` / Edge equivalent) → verify → unpack → `AddBrowserExtension`.
   *(PoC — must verify it is technically and legally acceptable; no fake store.)*
3. Toolbar: we render extension icons from `manifest.json` (`action.default_icon`) and open the popup page in a
   small borderless webview anchored to the icon. *(PoC: whether `chrome.action` popup scripts behave when opened this way.)*
4. Enable/disable/remove via `ICoreWebView2BrowserExtension::Enable/Remove`. Permissions are shown from the manifest
   before install; host permission review UI.
5. Updates: periodic check against `update_url` from manifest (Omaha protocol), re-verify signature.
6. Compatibility matrix published in TESTING.md — only "verified working" extensions are claimed.

**Honest limits to expect:** `chrome.tabs.*` semantics, `chrome.windows`, side panel API, extension-driven new tab
page override, `chrome.identity`. We document per extension.

---

## D-003 — Hosting multiple webviews: Tauri multiwebview (`unstable`) vs raw wry/tao vs direct WebView2

**Status:** Accepted (2026-12-03) — *Tauri `Window::add_child` for UI + content; drop to `webview2-com` for advanced APIs.*

| Option | Pros | Cons |
|---|---|---|
| A. Tauri 2 `unstable` multiwebview | IPC, capabilities, bundler, updater for free | API marked unstable; known deadlock if created from sync commands (use async); some WebView2 APIs not exposed |
| B. wry + tao directly | Full control, still Rust-friendly | Lose Tauri IPC/capabilities/bundler — rebuild them |
| C. webview2-com directly for content, Tauri only for UI | Max control over content webviews (profiles, suspend, interception) | More unsafe/COM code to own |

Proposal: **A, with C for specific features** — access the underlying `ICoreWebView2Controller` via
`Webview::with_webview` for TrySuspend, MemoryUsageTargetLevel, profile APIs, WebResourceRequested.
PoC validates that this escape hatch is enough.

---

## D-004 — Frontend: Svelte 5 + TypeScript + Vite

**Status:** Proposed (per brief). Svelte 5 runes, no SvelteKit routing needed (SPA, static adapter optional).

## D-005 — Storage: SQLite via rusqlite, one DB per profile, vault in separate file

**Status:** Proposed. See ARCHITECTURE §6. Rationale: embedded, sync is fine on dedicated threads, FTS5 for history.

## D-006 — Password import: CSV only (no decrypting other browsers' stores)

**Status:** Proposed. See SECURITY §4. Chrome ≥127 uses App-Bound Encryption explicitly designed to stop
other apps from reading passwords; decrypting it would mean bypassing a security control. Firefox `logins.json`
is protected by NSS/primary password. Both browsers offer official CSV export → we use that with a safety flow.

## D-007 — AdBlock: `adblock` crate (Brave) + network interception + cosmetic CSS

**Status:** Proposed.
- Network: WebView2 `WebResourceRequested` with filters → match in Rust (`adblock::Engine`, µs per request) → block.
  *(PoC: measure interception overhead — it is a cross-process callback on the UI thread; must be fast.)*
- Cosmetic: inject generic+site-specific hide CSS via `AddScriptToExecuteOnDocumentCreated` (CSS only, no DOM rewriting).
- Lists: EasyList, EasyPrivacy, (optional) uBO filters, Peter Lowe's; compiled engine serialized to disk; update every 24 h (configurable).
- Fallback if interception is too slow: lean on an MV3 blocker extension — decision after PoC.

## D-008 — Package manager for frontend

**Status:** Accepted (2026-12-03) — **pnpm**.

## D-008a — Dependency freshness

**Status:** Accepted (2026-12-03, Stage 2). pnpm's minimum-release-age gate stays on. Packages published less than a
day ago are not excluded from it; we pin the previous release instead (Svelte 5.59.2, vite-plugin-svelte 7.3.2).
TypeScript is 6.0.3 because svelte-check 4.7.9 does not support TypeScript 7 yet.

## D-009 — Licence and repository hosting

**Status:** Partially decided — local git repository created (2026-12-03), no remote; licence still open; owner decides (private repo? open-source licence? Note: `adblock` crate is MPL-2.0, compatible with most choices).

## D-010 — Rust toolchain: MSVC

**Status:** Accepted (2026-12-03). PoC built with `x86_64-pc-windows-gnu` and the linker reported
`.rsrc merge failure: multiple non-default manifests`. Switch to `x86_64-pc-windows-msvc` (Visual Studio Build Tools), which Tauri and Microsoft target.
Done 2026-12-03: VS Build Tools 2026 (18.12) installed, repo pinned via `rust-toolchain.toml` (global default untouched). PoC rebuilt without the manifest warning; self-test 27/27 on MSVC.

## D-011 — Multiple browser profiles: patch Tauri to expose WebView2 profile names

**Status:** Superseded by D-012 (2026-12-03). wry already supports `ControllerOptions.ProfileName`; Tauri 2.13 does not expose it.
We carry a minimal patch (`[patch.crates-io]`, forked crate) exposing it, and offer it upstream as a PR (only with owner's consent — publishing).
Goal: one shared WebView2 environment (one browser process set) for the UI and all profiles, instead of a data folder per profile.

## D-012 — Content webviews are our own WebView2 controllers (not Tauri webviews)

**Status:** Accepted (2026-12-03), supersedes D-011 and the content part of D-003.

**Context:** Tauri 2.13 unconditionally injects `isTauri`, `__TAURI_INTERNALS__` (incl. the webview label) and its IPC
bootstrap into every webview it creates (`manager/webview.rs::prepare_pending_webview`). Web pages could detect NOVA and
reach the IPC layer (commands were still denied by the ACL). Tauri also does not expose WebView2 profile names.

**Decision:** Tauri hosts only the browser UI (one stable `WebviewWindow`, no `unstable` feature). Every tab is an
`ICoreWebView2Controller` created by `nova-engine` directly as a child of the same window, from **one shared
`ICoreWebView2Environment`** (also passed to the UI webview via `with_environment`). Profiles = WebView2 `ProfileName`.
Content controllers run with `IsWebMessageEnabled=false` and `AreHostObjectsAllowed=false`: no channel from pages to the app.

**Consequences:** + no Tauri code in pages; + one engine process set; + full WebView2 API; − we own controller lifecycle
code (creation, bounds, focus, DPI, events) and must keep it on the UI thread.

**Verified in Stage 2** (`nova-browser --selftest`, 3 runs, 13/13 each): no Tauri globals in pages; page `postMessage`
never reaches the app (tripwire handler silent); `hostObjects` access throws `E_ACCESSDENIED`; UI + 2 profiles share one
browser process; cookies and localStorage isolated between ProfileNames and shared within one. Open point: WebView2
keeps an inert `window.chrome.webview` object in pages, which sites can use to detect WebView2 (fingerprinting, not a
channel). Hiding it would need a document-created script; deferred to a later privacy decision.


## D-013 — Stage 3 UI shell direction

**Status:** Accepted (2026-12-03).

- **Layout:** both layouts, switchable in settings without restart: (1) vertical sidebar holding navigation, address
  bar and tabs; (2) vertical tab sidebar plus a slim top bar with navigation and a wide address bar.
- **Title bar:** frameless window with Mica and our own caption buttons; `WM_NCHITTEST` handling so the maximize button
  reports `HTMAXBUTTON` and Windows 11 Snap Layouts work. If that proves unreliable, stop and present alternatives.
- **Overlays above web content:** spike B (transparent top-level UI webview) vs C (CapturePreview snapshot + hide the
  native view); owner chooses after measurements.
- **Process:** static HTML mockup with 2–3 visual directions first (`design/stage3-mockup/`), owner picks, then build.
- **Visual direction: 1. Hα** (night-sky slate, hydrogen-alpha accent `#ff6b81` dark / `#cf3550` light, Segoe UI Variable
  Display, glowing active-tab marker).
- **Caption buttons in the vertical layout:** user setting, "above the page" (32 px strip, default) or "in the sidebar".

## D-014 — Overlays above web content: snapshot (variant C)

**Status:** Accepted (2026-12-03), after the spike in `docs/SPIKE-OVERLAYS.md`.

Modal UI that must cover the page (command palette, menus, dialogs, the collapsed-sidebar flyout) is drawn in the main
UI webview over a `CapturePreview` snapshot of the page; the native view is hidden while the overlay is open and shown
again before the snapshot is removed. Measured: overlay on screen after ~40 ms, no extra process.

**Consequences:** + one window, no second webview, no window-sync code; − the page is frozen and not interactive under an
overlay; − protected (DRM) video likely captures black (to verify). The transparent-window variant (B) stays documented
as the fallback if a live page under a non-modal overlay is ever required.

## D-015 — Stage 4 scope and behaviour

**Status:** Accepted (2026-12-03).

- **One stage, one report:** tabs, pinned tabs, favicons, shortcuts, lazy loading, session restore, history (SQLite
  FTS5) and bookmarks are delivered together (owner chose this over a 4a/4b split).
- **Session restore:** on start, tabs come back with title and favicon but no live view; the page loads when the tab is
  first activated (lazy). Only the active tab and recently used tabs keep live views.
- **Tab state lives in Rust** (order, pinned, active, per-window); the UI renders it from events.
- **Shortcuts work while a page has focus** via WebView2 `AcceleratorKeyPressed` on content controllers (no script
  injection into pages).
- **Page colour scheme follows the NOVA theme** (`ICoreWebView2Profile::PreferredColorScheme`; "system" → Auto).
- **History and bookmarks are per profile** (Stage 2 isolation).
- **Mica:** trial of a translucent window backdrop with captures; kept only if the owner accepts it.
- **cargo-audit** installed with owner consent and added to `scripts/check.ps1` (already wired when present).

## D-016 — Mica backdrop kept (2026-12-04)
**Decision (owner):** keep the Mica trial from D-015 as a setting, `appearance.backdrop` = `mica` (default) | `solid`.
- The main window is always created transparent. With `mica` the UI paints a 45 % tint of the chrome colour over the
  DWM backdrop; with `solid` it paints the opaque theme colour. Pages, panels and menus are always opaque.
- The Mica variant follows the NOVA theme (dark → MicaDark, light → MicaLight, system → Windows decides) and
  switches live, without restart, when the theme or the setting changes.
- Window captures (`PrintWindow`) do not contain the DWM backdrop, so the self-test verifies it through
  `DwmGetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` on the main window instead of an image.
- Consequence: a transparent top-level window; on Windows 10 (no Mica) the setting has no visible effect beyond the tint.

## D-017 — Stage 5 scope and workspace model (2026-12-04)
**Decisions (owner):**
- **Split in two:** 5a = workspaces, tab groups, crash recovery, persisted closed tabs, tab search (own report);
  5b = split view (own report).
- **One profile per workspace.** New tabs inherit the workspace's profile. Moving a tab to a workspace of another
  profile reopens the page there (cookies and logins do not travel) after a warning. Existing Stage 4 sessions that
  mix profiles migrate to one workspace per profile; the default profile's workspace is "Osobisty".
- **Switcher:** a row of workspace icons at the bottom of the sidebar, above the profile button; Ctrl+Alt+1..9.
- **After a crash:** restore tabs lazily as on a normal start and show a notice "NOVA nie została poprawnie
  zamknięta. Przywrócono karty." with "Zacznij od pustej".

## D-018 — Stage 5b split view (2026-12-04)
**Decisions (owner):**
- **Two pages, side by side** (left/right) with a draggable divider; the ratio is saved. No vertical layout, no grid.
- **A split is a pair of tabs.** The two tabs form one row in the tab list; activating either shows both and gives
  that one the focus. Switching to another tab hides the pair; coming back shows it again. A workspace may hold several
  pairs. Closing, pinning or moving either tab to another workspace ends the split.
- **Created from the tab menu:** "Podziel z…" (another tab of the workspace or a new tab) and "Zakończ podział".
  No shortcut and no drag-onto-page (that would need a snapshot overlay during every tab drag).
- **Focus:** the active tab is the focused half; the address bar, back/forward, bookmarks and shortcuts act on it.
  Clicking into the other page moves the focus there.

## D-019 — Stage 6 import scope (2026-12-04)
**Decisions (owner):**
- **Bookmark folders.** Bookmarks become a tree (profile migration 0002: `bookmark_folders`, `bookmarks.folder_id`).
  One bookmark per URL stays. Inside a folder, subfolders are listed before bookmarks. At most 16 levels; deeper
  imported folders are flattened into level 16. Deleting a folder deletes its contents after a confirmation.
- **Import targets.** The wizard picks the NOVA profile (default: the current one). Bookmarks go into a top-level
  folder "Z <browser> (<profile>)"; folders are merged by name and URLs already bookmarked are skipped, so importing
  again adds nothing. History is merged: new visits are added, visits already known (same page, same time) are not.
- **Split in two:** 6a = folders, bookmarks, history, wizard (own report); 6b = open tabs (Chromium SNSS best-effort,
  Firefox `jsonlz4` with the new `lz4_flex` crate, approved), opened in a new workspace named after the source.
- **Sources:** Chrome, Edge, Brave (`%LOCALAPPDATA%`), Opera and Opera GX (`%APPDATA%`, best-effort), Firefox
  (`profiles.ini`). The UI chooses a source by id; paths never come from the UI.
- **Safety:** source files are only read; SQLite files (with `-wal`/`-journal`) are copied to a private temp folder
  and only the copy is opened, then deleted. Only `http`/`https` pages are imported. Passwords stay CSV-only (D-006).
- **Testing on real profiles:** the owner allowed reading this computer's real Chrome and Edge profiles in tests
  (`--selftest-phase=import-real`), into an in-memory database, reporting counts and timings only.

## D-020 — Stage 7 password manager (2026-12-04)
**Decisions (owner):**
- **Crypto model of SECURITY.md §3 accepted:** Argon2id → KEK wraps a random vault key; every entry (including
  username and site) encrypted with AES-256-GCM; no recovery without the recovery key.
- **One vault for the whole app**, one master password, entries offered in every profile. File `vault.db` next to
  `app.db`, separate from profile data.
- **Recovery key:** shown once when the vault is created (to print or write down); it wraps the vault key too.
  **No Windows Hello / DPAPI unlock** in this stage.
- **Autofill on request only:** key icon in the address bar (and Ctrl+Shift+L) lists logins for the page; nothing
  fills without a click. Origin check in Rust (exact host, `www.` equivalent, never `https` entry on `http`,
  top frame only).
- New dependencies approved: `aes-gcm`, `argon2`, `rand`, `zeroize`, `secrecy`, `csv`.
- One stage (no a/b split, owner's workflow choice); the owner reviews security at the end.

**Implementation choices (Stage 7, for the owner's review):**
- `rand` was not needed: random bytes come from `getrandom` 0.4 (the same crate `aes-gcm` uses).
- **Web messaging is now enabled on content views, only for the save prompt (amends D-008).** A script added with
  `AddScriptToExecuteOnDocumentCreated` runs before page scripts, keeps `chrome.webview.postMessage` in a closure and
  deletes `chrome.webview` from the page; only the top frame reports. Page scripts therefore see no channel (verified:
  `typeof chrome.webview` is `undefined`, which also removes the old WebView2 fingerprinting object). Rust accepts
  exactly one message format (`nova-login&u=…&p=…`, size-limited), takes the page address from WebView2 (never from the
  message) and only offers a prompt for that site; the password stays in Rust. WebView2's own password autosave is
  explicitly off.
- Fill runs a fixed script (values JSON-quoted) in the active tab only after `fills(entry, tab URL)`; the script
  re-checks `location.origin` before writing, so a navigation in between writes nothing.
- Clipboard: copied passwords are marked `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory=0`,
  `CanUploadToCloudClipboard=0` and cleared after 30 s if the clipboard still holds them.
- Autolock: 15 min default (1–240, setting `vault.autolockMinutes`) without keyboard/mouse input (`GetLastInputInfo`),
  on Windows lock (`WM_WTSSESSION_CHANGE`), on sleep (`PBT_APMSUSPEND`) and on exit. Locking forgets waiting prompts.
- CSV import and backups use the native Windows open/save dialogs; Rust holds the chosen path, the UI never sends one.
  After a CSV import the UI offers to delete the CSV file permanently.
- Not built in this stage: plain CSV export (SECURITY.md §3.4), "never for this site" in the save prompt, save prompt
  for logins inside iframes.


## D-021 — Stage 8 ad blocking (2026-12-04)
**Decisions (owner):** D-007 accepted with these choices:
- **Default lists:** EasyList, EasyPrivacy and the Polish filter list; other lists can be switched on in settings.
  Lists are downloaded from their authors' servers (they see the IP address, once a day, nothing else).
- **Cosmetic filtering: CSS only.** Hide rules (generic and per site) are injected as CSS; no scriptlets, no list
  JavaScript in pages.
- **Statistics:** only a daily total of blocked requests is stored; the per-page counter lives in memory and
  disappears with the tab. No list of sites is written.
- **Dependencies:** `adblock` (Brave, MPL-2.0); lists downloaded with Windows WinHTTP through the `windows` crate, no
  new HTTP library.

**Implementation (details decided during the stage):**
- **Request filter:** WebView2 `WebResourceRequested` for all contexts and request sources (`ICoreWebView2_22`),
  handled on the UI thread. A blocked request gets an empty `403 Blocked by NOVA` response. The page's own top-level
  document (also after redirects) is never blocked; its navigation start is passed to the filter as
  `ResourceKind::Document` so the per-page counter resets in order, before the page's first request (reloads too).
- **Engine:** compiled from the enabled lists, kept behind an `RwLock`, serialized to `AdBlock/engine.bin` with
  `meta.json` naming the lists it was built from; on start the cache is used when the list set matches.
  Before the first download nothing is blocked. Matching dependencies are built optimized in debug builds too.
- **Updates:** about 5 s after start, then checked hourly; a list older than 24 h is downloaded again; "Aktualizuj
  teraz" forces it. Downloads go through WinHTTP (system proxy, HTTPS only, no cookies, status 200, max 20 MB) and
  must be UTF-8 text with a list header and not HTML; a failed download keeps the previous list and is shown in
  settings.
- **Cosmetic CSS:** at `DOMContentLoaded` the site's hide rules and generic rules without class/id are injected as
  one `<style>`; then the page's class names and ids (max 4000) are read and matching generic rules are injected as a
  second style. Selectors containing `{ } ; < \ @` are dropped. Top frame only; elements added after
  `DOMContentLoaded` are hidden only by rules already injected (a short flash is possible).
- **Exceptions:** per profile (profile database table `adblock_exceptions`, site key without `www.`), covering
  subdomains; set from the shield popover (the page reloads) and removed in settings.
- **Statistics:** `app.db` table `adblock_daily(day, blocked)`, written about every 10 s and on exit.
- **UI:** shield in the address bar with the page count (pushed every 700 ms when it changes), popover with the
  per-site switch, settings section with lists, update, last error, 7-day chart and exceptions.
- Peter Lowe's list and uBlock filters are optional (off by default).

**Measured (debug build, `--selftest-phase=adblock`, 2026-12-04):** lists downloaded and engine built in about
1 s (EasyList 80 376 rules, EasyPrivacy 56 945, Polish 5 987); `engine.bin` 6.2 MB, loads from cache in about 3 ms;
app private memory +7.4 MB with the engine. Matching: 2.08 µs per request in a release build (6 URLs × 5000),
about 42 µs in the debug app. Whole request handler on the UI thread in the debug app: 150–330 µs average,
4–20 ms per page load. Page loads (warm cache, medians of 3, ±50 ms polling): no measurable difference between
blocking off and on on onet.pl, wp.pl, theguardian.com and cnn.com.

---

## D-022 — Stage 9 extensions (2026-12-04)
**Decisions (owner):** D-002 accepted with these choices:
- **Install sources:** an "Install in NOVA" button on Chrome Web Store / Edge Add-ons pages, a pasted store link, a
  `.crx` file and an unpacked folder. The store button is enabled only after the owner reviews the stores' terms.
- **Toolbar:** one extensions ("puzzle") button by the address bar opens the list of all extensions; chosen ones can
  be pinned next to the address bar. Nothing is pinned by default (the sidebar is narrow).
- **Updates:** automatic, checked once a day through each extension's `update_url`; every update is verified like a
  new install. An update that asks for more permissions is not installed until the user accepts it.
- **Dependencies:** CRX3 signatures (RSA, SHA-256) are checked with Windows CNG through the `windows` crate; the only
  new crate is `zip` (deflate) for unpacking. No `rsa` crate (RUSTSEC-2023-0071).

**Details decided during the stage:** extensions belong to a profile (WebView2 installs them per profile, each with its
own data). If an ad blocker extension is installed, NOVA says it has its own blocking but changes nothing by itself.

## D-023 — Stage 10 personalization (2026-12-04)
**Decisions (owner):**
- **Themes:** six built-in themes, each with a dark and a light variant: Hα (D-013), Grafit, Las, Ocean, Papier,
  Wysoki kontrast. Any accent colour, with its text colour chosen automatically (white or a dark tint, whichever
  has the higher WCAG contrast). A custom theme from five base colours (background, panels, lines, text, secondary
  text); the rest of the palette is derived. A custom theme is light or dark according to its background.
- **Theme import:** a NOVA `.novatheme` file (JSON, colours only, validated) for export and import, plus the colours of
  Chrome Web Store themes from a store link or a `.crx` file (signature checked as in D-022). Images are not used.
- **Tabs:** density comfortable 34 px / compact 28 px; active tab filled (with the glowing marker), outline or minimal.
- **Window:** a tint slider (0–90 %, default 45 %) for see-through backdrops, plus Mica Alt and Acrylic next to Mica
  and solid. Pages and panels stay opaque.
- **Later (owner):** everything in NOVA should become customizable (every colour and more). The owner wants to do that
  at the end, after seeing the finished product. All colours therefore stay CSS variables.

**Details decided during the stage:** animations normal / fast / off (Windows "reduce animations" still wins); the
light/dark mode follows the effective theme everywhere (pages' `prefers-color-scheme`, Mica variant); an import
replaces the custom theme slot; the presets are tested for WCAG contrast (text ≥ 7:1, secondary text ≥ 4.5:1,
accent ≥ 3:1 against the sidebar); the settings warn when a chosen accent or custom text colour falls below that.

## D-024 — Stage 11 extras (2026-12-04)
The owner asked to continue without approval gates ("kontynuuj bez mojej zgody"); details below were decided during
the stage. Translation and notification control are **not** in this stage: translation needs an external service or
a local model, which is a privacy decision for the owner.

- **Command palette (Ctrl+K):** commands, open tabs, bookmarks and history (the existing suggestion index) and a web
  search, ranked by a small fuzzy scorer (`palette.ts`). Also the place for less common actions (DevTools, split view,
  theme mode).
- **DevTools (F12):** `OpenDevToolsWindow` for the active page (F12 inside a page already worked natively).
- **Downloads (Ctrl+J):** WebView2's flyout is replaced (`DownloadStarting` → `Handled`) by NOVA's own list per
  profile (`profile_0005_downloads`): progress, pause/resume (when the server allows it) and cancel, open, show in
  folder, remove from list (never deletes the file), clear finished. Files go to the user's Downloads folder, where
  Windows applies Mark-of-the-Web and SmartScreen as for any browser. Entries still running at exit are marked
  "przerwane przy zamknięciu" at the next start. The engine can be pointed at another folder (used by the selftest;
  a user setting can reuse it later).
- **Reading mode (F9):** an own heuristic extractor instead of Mozilla Readability (no new dependency). It runs in the
  page and returns **plain text blocks only** (headings, paragraphs, list items, quotes, code, captions), which the
  UI renders as text; page HTML never reaches the privileged UI. Images are left out for that reason. Options:
  serif/sans, size, width, sepia (kept in the UI's localStorage).
- **PDF and Picture-in-Picture:** WebView2's built-in features, verified by the selftest (PDF opens inline, not as a
  download; PiP opens on a user click).
- **Profiles:** rename and colour from Settings. Deleting a profile (after a confirmation that lists what is lost)
  now also deletes its data: NOVA's folders (`Profiles/<id>`, `Extensions/<id>`) and the WebView2 profile
  (`ICoreWebView2Profile8::Delete`: cookies, site storage, cache). Leftover folders of deleted profiles are removed
  at the next start; an empty or unreadable profile registry never triggers that cleanup.

## D-025 — Stage 12 optimization (2026-12-04)
Decided during the stage (owner: continue without approval gates).

- **Benchmarks:** `bench` cargo feature (debug builds, or release with `--features bench`; never in a shipped build)
  adds `--bench=startup|tabs` to the binary; `scripts/bench.ps1` builds release, runs 5 cold + 5 warm starts and
  5 runs of 5/10/20/30 tabs from `bench/urls.txt`, reports medians with min–max, and can measure Chrome with a
  throwaway `--user-data-dir` on the same list (`-Chrome`). Edge is not installed on the test machine (only the
  WebView2 runtime), so the comparison is Chrome only. Results stay in `test-results/stage12-bench/` (not committed).
- **Performance settings** (`performance` in settings, new section "Wydajność"): `liveTabs` 2–16 (default 4, was the
  constant `MAX_LIVE_VIEWS`) and `sleepAfterMinutes` 0–240 (default 5, 0 = never). Lowering `liveTabs` unloads the
  least recently used tabs at once.
- **Background sleep:** loaded tabs hidden longer than `sleepAfterMinutes` are suspended with
  `ICoreWebView2_3::TrySuspend` (checked every 15 s). WebView2 refuses pages that play audio. A sleeping view wakes
  when shown, and NOVA resumes it before navigating, scripting or capturing it. Measured effect at 20–30 tabs: idle
  engine CPU from 2.8–6.9 % to 0.5–0.9 % and about 170–400 MB less (median). Five minutes is the default because
  sleeping pages stop their timers (chat, notifications); the user can shorten it or turn it off.
- **Startup:** measured, not changed. Of ~410 ms from the first log line to "UI ready", ~340 ms is WebView2 creating
  the UI's controller (starting its browser process); NOVA's own work (database, migrations, settings) is ~20 ms.
- **Measurement fix:** Windows reuses process ids and keeps stale parent ids, so walking "children of NOVA's pid" can
  pick up foreign processes (one baseline run counted ~80, ~7.5 GB). A child now must be created after its parent
  (`diag.rs`, and the same rule in the Chrome measurement). That baseline run is excluded.

## D-026 — Stage 12b customization (2026-12-04)
The owner asked for full customization right after Stage 12 ("kolory, układy, wszystko na wyciągnięcie ręki"), done
without approval gates. Everything is a normal setting (validated JSON merge patch), so it is saved, exported and
reset the same way.

- **"Dostosuj" drawer** (brush button in the sidebar, Ctrl+K "Dostosuj wygląd", button in Settings): ready-made styles
  (Domyślny, Minimalny, Wygodny, Klasyczny), colour themes, mode, accent, window backdrop, layout, sidebar side,
  caption buttons, collapsed sidebar, sidebar width, corners, interface font, interface size, tab density, active-tab
  style, close buttons, animations, which buttons and sections are shown, the new-tab page, the look file. It is a
  side drawer, not a modal, so the window around it previews every change at once. Deep editors (custom theme
  colours, theme files, Chrome themes) stay in Settings → Wygląd.
- **Layout:** sidebar left or right. On the right, the caption buttons always sit in the sidebar (the window's
  top-right corner, as Windows users expect); the page column comes first.
- **Elements:** corners (sharp / normal / round, scaling every radius token), interface font from fonts that ship with
  Windows 11 (Segoe UI Variable, Bahnschrift, Georgia, Cascadia Mono), interface size 90 / 100 / 115 % (CSS `zoom` of
  the sidebar and top bar only; pages are untouched; the caption-button hit area follows the zoom, checked by the
  selftest), close button on hover / always / never.
- **Buttons and sections** (`toolbar`): forward, reload, reader, ad shield, logins, bookmark star, extensions, the
  "Karty" label, workspaces, history, downloads (shown anyway while a download runs), bookmarks, passwords,
  settings. Hiding a button never hides a feature: everything stays in Ctrl+K and the shortcuts; the profile button
  and the "Dostosuj" button always stay.
- **New-tab page** (`newTab`): NOVA's own page (nothing is loaded from the network): greeting (up to 60 characters,
  empty = none), clock with date, tiles of the first 8 top-level bookmarks, background from the theme, an accent
  gradient or a chosen colour.
- **Look file** `.novalook`: JSON with `kind: "nova-look"` and only the look sections (appearance, toolbar, newTab,
  sidebar). Import applies it as a settings patch, so validation rejects anything unknown; privacy, vault,
  ad-blocking and performance settings are never read from such a file. "Przywróć domyślny" resets only the look.
- **Settings search:** a field at the top of Settings hides sections without the phrase.
- Keyboard shortcut remapping is **not** in this stage (engine accelerators and UI shortcuts would both need a
  conflict-checked keymap); it is noted for later.

## D-027 — Stage 12c customize center (2026-12-04)
The owner sent a long list of customization ideas ("extreme customization") and asked to take the ideas, skip what
already exists and rebuild what works differently. Everything still runs through the one settings document (validated
JSON merge patch), so saving, undo, setups, look files, reset and safe mode share one engine.

- **Customize center:** the "Dostosuj" drawer now has sections (Kolory, Układ, Elementy, Przyciski, Nowa karta,
  Zestawy, CSS), a search field across all options, **undo/redo** (buttons, Ctrl+Z / Ctrl+Y in the drawer, "Cofnij
  zmianę wyglądu" in Ctrl+K; 50 steps of whole-look snapshots, kept for the session) and **"Przywróć sekcję"** per
  section (defaults come from Rust, `look_defaults`).
- **Layout (`arrangement`):** user order of the vertical sidebar's five blocks (drag and drop or arrow buttons; every
  block always stays, so no order can hide a basic function), the top bar at the top or the bottom of the window
  (the caption buttons then stay in a strip above the page), **adaptive** collapse of the sidebar below 900 / 1100 /
  1300 px of window width (the sidebar button expands it for the moment), **focus mode** (page fills the window under
  a caption strip; Ctrl+Shift+F, Ctrl+K, or the strip's button; Ctrl+F stays the page's find).
- **Appearance:** any installed font by name (letters, digits, spaces, `- _ .` only), bold text, shadows on/off,
  slow animations, the window fill behind the bars: theme colour, accent gradient or **an image** (PNG/JPEG/WebP up to
  8 MB, checked by content, copied to `ui-background` in the data folder and passed to the UI as a data URL because
  the UI's CSP only allows `self` and `data:` images; dimming slider). **Light/dark schedule** by time of day,
  stored like a manual change so the native backdrop follows.
- **User CSS (`advanced`):** applied to NOVA's own interface only, never to pages. The UI's CSP blocks network loads,
  so CSS cannot send anything out. Basic checks (braces, comments) before saving; stable hooks `[data-nova="…"]` for
  sidebar, top bar, address, tabs, tab (`[data-active]`), workspaces, footer, content, new tab, drawer.
- **Setups (`setups` row):** named snapshots of all look sections (up to 40): save current, apply (missing sections
  fall back to defaults so applying is repeatable), overwrite, rename (unique names), duplicate, delete. The look
  file (`.novalook`) now also carries `arrangement` and `advanced`; the background image is not in it.
  Ready-made styles gained "Programista" and "Adres na dole". These cover the brief's profiles, layout snapshots, UI
  presets and setup sharing.
- **Safe mode:** `--safe-mode` shows the default look with user CSS off, in memory only; the stored look returns on a
  normal start, and "Zachowaj domyślny wygląd" in the notice makes the reset permanent.
- **Fixed:** the Stage 12b look-file commands (export, import, reset) were registered but never allowed in the IPC
  capabilities, so those three drawer buttons failed in 1.0 with "Command not found" (the 12b selftest called them from
  Rust). A unit test now checks that every registered command is declared and allowed.
- **Not built, and why:** a JavaScript API for user code (a privileged UI cannot safely run third-party scripts
  without a separate sandboxed webview and a permission model; CSS covers the look), mouse gestures (they need a
  script in every page), interaction sounds (low value), weather and RSS widgets (they need network services the
  owner has not chosen), AI customization (no model is connected; any future assistant only has to produce a look
  patch, which the existing validation and undo already handle; nothing pretends to work today). Shortcut editing,
  the widget dashboard and per-workspace looks follow in Stage 12d (D-028).

## D-028 — Stage 12d shortcuts, new tab cards, workspace accent; 2.0 with an installer (2026-12-04)
The rest of the owner's customization list, and the owner's request to ship 2.0 as a setup program instead of a zip.

- **Shortcut editor (`keys`):** the 14 single-chord commands (new/close/reopen tab, next/previous tab, address bar,
  bookmark, history, tab search, passwords, palette, downloads, reading mode, focus mode) can get another chord or be
  turned off; "Domyślny" per command and "Przywróć wszystkie domyślne". Settings → Skróty klawiszowe has a search and
  records the chord from the keyboard (Esc cancels; while recording no key runs a shortcut). One canonical spelling,
  e.g. `Ctrl+Shift+KeyT` (physical key codes, so layouts do not matter). Rules in Rust (`nova_data::keys`), mirrored
  in `shortcuts.ts` for friendly Polish messages: no conflicts with another command's chords, Ctrl or Alt needed
  (except F1–F12), no Ctrl+Alt (it is AltGr on Polish keyboards and types ą, ę, @), digits only with Shift (Ctrl+1..9
  select tabs), and editing/page keys stay reserved (Ctrl+A/C/V/X/Z/Y/F/R/P/S/G, Ctrl+Shift+I, F5, F7, F12, Alt+F4).
  The engine takes the same keymap inside pages: `nova_engine::set_keymap` holds the overrides and
  `active_shortcut` resolves a key press (an overridden command no longer fires on any of its default chords). A
  unit test checks that `keys::DEFAULTS` matches the engine's `shortcut_for`. Tooltips and menus show the current
  chord. Numbered shortcuts (tabs, workspaces) stay fixed.
- **New tab cards (`newTab.widgets`, `newTab.columns`):** recent pages, most visited pages (new `history::top`), a
  note, a task list and this month's calendar (Monday first), in the user's order, 1–3 columns, chosen in Dostosuj →
  Nowa karta. Notes and tasks are one local JSON row (`widgets`, ≤ 20 000 characters, ≤ 100 tasks); nothing is fetched
  from the network.
- **Workspace accent (`appearance.workspaceAccent`):** the accent takes the colour of the active workspace, so each
  workspace is recognisable at a glance. A full look per workspace was not built: the look is one document with
  undo, setups and safe mode around it, and switching whole looks on every workspace change would make those
  confusing; the accent gives the recognisability without that cost.
- **2.0 installer:** releases now ship `NOVA-Browser-<version>-setup.exe` (Tauri's NSIS bundle, built only in CI)
  instead of the zip. Per-user install to `%LOCALAPPDATA%` (no administrator rights), Start menu entries "NOVA
  Browser" and "NOVA (tryb awaryjny)" (`--safe-mode`, promised by the Dostosuj drawer since 12c), an uninstaller in
  Windows settings. Data stays in `%LOCALAPPDATA%\dev.novabrowser.app`, so 1.0 users keep everything. Still not
  code-signed.

## D-029 — Stage 15 polish: caption buttons, icon, search, YouTube ads, browser styles, motion (2026-12-05)
The owner's feedback after trying 2.0: the window buttons did nothing, YouTube still showed ads, the sidebar looked
plain next to Zen, there was no app icon, no choice of search engine, too few look options, and a wish for smooth
animations and macOS-like styling. Then a critical pass as a user who has tried hundreds of browsers.

- **Caption buttons fixed:** the layered overlay `NovaCaptionHit` sat above the HTML buttons and returned
  `HTTRANSPARENT`, so real clicks fell into WebView2's own windows and never reached our top window. The overlay now
  answers `HTCLOSE` / `HTMAXBUTTON` / `HTMINBUTTON` itself and handles the non-client mouse messages (shared
  `caption_message`). Earlier tests only compared rectangles; a selftest step now sends `WM_NCHITTEST` to the
  overlay and expects the button codes.
- **App icon:** drawn by `scripts/make-icon.py` (a four-pointed star in the Hα accent on a dark rounded square), in
  every size Windows asks for (16–256 px) plus `public/logo.png` for Settings → O aplikacji.
- **Search engine choice:** Google, Bing, DuckDuckGo, Brave Search, Startpage, Ecosia, Qwant, Yahoo or a custom
  https template with `{query}`; DuckDuckGo stays the default. **Search shortcuts** (`search.keywords`): `yt koty`,
  `!w Kraków` search a site directly (Firefox keywords / DuckDuckGo bangs, the most missed habit); eight built in,
  editable, ≤ 40, validated in Rust; the address bar shows a chip with the site Enter will search.
- **YouTube ads:** YouTube serves ads from the video servers, so request blocking cannot remove them. An own
  document-start script (`nova-adblock/src/youtube.js`, no filter-list scriptlets copied) takes the ad schedule out of
  the player data (`ytInitialPlayerResponse`, JSON.parse and Response.json of player responses), jumps over an ad
  that still starts and presses its skip button, and hides feed and sidebar ad slots. The engine gained per-profile
  document scripts (`EngineHost::set_document_script`), so the script follows the shield switch and the profile's
  allowed sites (a site allowed in the shield gets no script). Checked on a real YouTube page in the adblock selftest.
- **Browser styles:** one click in Dostosuj sets layout, caption placement and look, sidebar mode, corners, active-tab
  style, backdrop, motion and page gap together: **NOVA**, **Zen** (sidebar hidden, shown above the page when the
  pointer reaches the window edge, spring motion, round corners), **Brave** (top bar, tabs at the side, page to the
  edge), **macOS** (three coloured dots on the left, acrylic, round corners), **Windows 11** (top bar, Mica Alt). Every
  style sets the same fields, so switching never leaves part of the previous one; the drawer marks the style the
  settings match, with a tiny window drawn from each style's own values. All parts stay editable on their own:
  `sidebar.autoHide`, `appearance.captionStyle` (windows / mac; the native overlay maps clicks by the rectangles the
  UI reports, so the reordered dots work with the real mouse — tested), `appearance.pageGap` (0–24 px),
  `appearance.motion` (smooth / spring).
- **Hidden sidebar:** pages are native windows above the interface, so a sidebar cannot slide over a live page. The
  hidden sidebar keeps a strip of window edge beside the page (at least 6 px) and opens the whole sidebar in the
  snapshot overlay (D-014), the same mechanism the collapsed rail already used; the caption strip above the page stays
  as the window's handle. The flyout now shows the full sidebar (navigation, address, tabs, workspaces, footer) with a
  pin button.
- **Rounded pages:** CSS cannot round a native page, so the page's host window gets a rounded window region
  (`SetWindowRgn`), radius from the corner setting (0 / 8 / 14 px × display scale); snapshots use the same radius.
- **Motion:** controls fade their colours and answer a press with a small squeeze; tabs slide in, fold away when the
  user closes them (not on a workspace switch) and the active marker grows into place; the flyout springs in. All of
  it follows the animation switch, the speed setting and Windows' reduced-motion preference.
- **Power-user pass — added:** a speaker on tabs that play sound with one-click mute (WebView2 `IsMuted` and
  playing-audio events), copy address and duplicate tab in the tab menu and Ctrl+K, search shortcuts, style commands
  in Ctrl+K. **Not added, with reasons:** Ctrl+Shift+C for copy address (Chromium uses it for inspect element inside
  pages); live tab previews on hover (a page capture on every hover is costly with native views and shows nothing
  for tabs that are asleep).

## D-030 — Update check and the "Inne" settings tab (2026-12-05)

- **Check, not auto-update:** NOVA asks `api.github.com/repos/Pietereq/nova-browser/releases/latest` 60 s after
  start and then once a day (setting `updates.check`, on by default). The request carries no identifier beyond the
  normal HTTPS client headers. A newer version shows a notice and fills Settings → Inne; the user downloads the
  setup program in a tab and runs it. The installer updates in place and keeps the data folder.
- **Why not the Tauri updater:** it needs a signing key pair, signed artifacts in CI and a key the owner must keep
  safe; a lost key strands every installed copy. The installer is not code-signed either, so silent installs would
  also trip SmartScreen. The check gives most of the value without that risk; the updater stays possible later.
- **Trust:** only URLs under `https://github.com/Pietereq/nova-browser/releases/` are accepted from the API answer,
  so a tampered response cannot point the button elsewhere. Versions compare numerically (`2.10.0` > `2.9.0`).
- **Settings tabs:** the panel had grown to ten sections. It is now split into Ogólne (look, profiles, search),
  Prywatność (blocking, passwords, import), Wydajność i skróty (performance, keys, extensions) and Inne (updates,
  data folder, about). A search shows matches from every tab. The startup and privacy switches that exist in the
  settings file are not shown because nothing reads them yet.

## D-031 — Zen-like default look and the settings page (2026-12-05)

- **Owner's request:** the default look laid out like Zen Browser (owner's screenshots): one top bar with the sidebar
  button, back/forward/reload, an address field across the whole width, extensions, a "⋯" menu and the caption
  buttons; a bookmarks bar under it; the page below with a small frame; the tab sidebar hidden and shown above the
  page from the left window edge. Settings as a separate page instead of a dialog.
- **Default:** layout `topBar`, `sidebar.autoHide = true`, new `toolbar.bookmarksBar = true`. The style "NOVA" in
  Dostosuj is this look; the previous default stays as the style "Klasyczny". The address field no longer stops at
  760 px and the extension buttons moved from inside it to the bar.
- **Migration (settings schema 2):** a stored version-1 document that still had the old default look (vertical,
  captions above the page, sidebar neither collapsed nor hidden) moves to the new default; any look the user chose
  is kept, with the old defaults written out so new defaults never fill the gaps.
- **Bookmarks bar:** top-level folders and bookmarks of the active profile, oldest first; folders open as a menu
  above the page (subfolders in place), overflow under "»". Icons come only from tabs already open, so the bar
  makes no requests of its own.
- **"⋯" menu:** with the sidebar hidden its footer buttons are out of reach, so the menu holds new tab, the
  sidebar switch, the panels, tab search, the palette, focus mode, Dostosuj and Settings.
- **Settings page:** drawn over the content area (the page is hidden behind its snapshot as with every overlay,
  D-014), sections on the left (Ogólne, Wygląd, Wyszukiwanie, Prywatność i bezpieczeństwo, Hasła, Wydajność,
  Skróty klawiszowe, Rozszerzenia, Import danych, O programie NOVA), each section a card in a centred column,
  search on top, the address field shows `nova://ustawienia`. Switching tabs or loading a page closes it. It is not
  a real tab: a real internal page would need a custom scheme served into WebView2, which is more risk than gain.

## D-032 — A demanding user's review, and what came of it (2026-12-05)

The owner asked for a critical pass as someone who has tried hundreds of browsers. What such a user praises and
curses elsewhere, and what NOVA does about it:

| Elsewhere | Praise / complaint | NOVA |
| --- | --- | --- |
| Zen, Arc | Hidden sidebar gives the page the whole width, but you lose track of how many tabs are open | Tab count on the top bar's sidebar button while the sidebar is hidden |
| Zen, Arc | "Clear" sweeps away the day's tabs; one wrong click loses them | "Wyczyść" closes the unpinned tabs of the workspace, the notice offers "Cofnij" |
| Zen | Recent downloads at the bottom of the sidebar, the library one click away | The newest downloads (today, at most two) above the sidebar footer: file, size, site, progress; click opens the file |
| Chrome, Edge | A downloads button appears in the toolbar and stays for the session | Same in the top bar, with a progress ring; the sidebar keeps its own button |
| Chrome, Firefox | An empty bookmarks bar is a wasted row | The bar takes no room until it has something to show |
| Zen, Arc | Copying the address takes several clicks | A copy button in the address field (Ctrl+Shift+C stays the page's inspector, D-029) |
| Every browser | Reopening a closed tab is a shortcut people forget | "Przywróć zamkniętą kartę" in the "⋯" menu when there is one |
| Zen | Settings scattered over dialogs | One settings page with a search (D-031) |

Already covered before this pass and therefore not repeated: essentials (pinned tabs as an icon grid), workspaces
with profiles, split view, tab search, command palette, sleeping tabs, reader mode, built-in blocking, vault,
themes and full customization.

**Considered and left for later, with reasons:** a link preview window (Zen's Glance, Arc's Peek) needs a second
floating native page view with its own focus and close rules; auto-archiving old tabs (Arc) closes things behind
the user's back and needs a per-tab last-used time in the session store; per-site permissions and zoom need a new
settings store; mouse gestures conflict with text selection inside native pages. `startup.restoreSession` is still
not read (noted in 2.1.0).

## D-033 — Sidebar slides out beside the page; snapshots follow the layout (2026-12-05)

Owner's report on 2.2.0: switching styles in Dostosuj left the page in its old place, covering the address field; in
the Zen style there was no address field at all; the hidden sidebar covered the page instead of moving it, and it
slid back by itself while the pointer rested on the window edge.

- **Snapshots follow the layout:** while an overlay is open the page is a snapshot (D-014). The snapshot now maps
  from the content area it was taken in to the current one, so a style picked in the drawer moves it too.
- **Sidebar beside the page, not above it:** Zen's compact mode floats the sidebar over the page because Firefox
  paints pages in its own window. NOVA's pages are native windows; covering one means swapping it for a frozen
  snapshot (the cause of the "broken" look). The hidden sidebar now opens its own grid column: the page moves over
  and keeps running. Taken from Zen (`ZenCompactMode.mjs`, `zen-compact-mode.css`): no delay on the way out, a short
  spring when it slides out (0.25 s) and a quicker plain ease back (0.15 s), and it stays out while the pointer is
  on it, while a menu or panel is open, and for 1.5 s when the pointer left through the window edge. Otherwise it
  slides back 300 ms after the pointer leaves.
- **The hide bug:** the hide timer also started when the sidebar came out, so a pointer resting on the edge saw it
  come and go. The timer now starts only when the pointer leaves or when a menu closes.
- **Address field in the vertical hidden style:** it sat in the hidden sidebar; it now sits in the strip above the
  page, next to back/forward/reload.

## D-034 — Update from inside NOVA (2026-12-05)

Owner's report on 2.2.0: Settings offered 2.2.1, the installer was downloaded in a tab twice, yet NOVA still showed
2.2.0 and kept offering the update. On the machine: both `NOVA-Browser-2.2.1-setup.exe` files in Downloads were the
right 2.2.1 build (file version 2.2.1, the published size), but the installed `nova-browser.exe` and the uninstall
entry stayed 2.2.0; the second download was still marked running when NOVA was closed. So the installer never
finished: it has to close a running NOVA first (it asks, and can be cancelled), and next to it the Downloads folder
held setup programs for 2.0.0, 2.1.0 and 2.2.0 that are easy to start by mistake.

- **"Zaktualizuj teraz"** in Settings → Inne (reached from the update notice too) replaces "Pobierz instalator".
  NOVA downloads the setup program named in the newest release (only from `github.com/Pietereq/nova-browser/releases/`,
  WinHTTP, no cookies) and the `.sha256` file published next to it, into the `updates` folder of its data folder,
  never into Downloads.
- **Checks before running:** the file must be a Windows program and its SHA-256 (Windows CNG, as for extensions)
  must equal the published one; otherwise nothing runs and the error is shown.
- **Install:** NOVA starts the installer with `/P /R /UPDATE` (Tauri's NSIS options: a progress window and no
  questions; restart NOVA when done; keep the shortcuts and add no desktop one), then exits cleanly (session saved,
  vault locked), so the installer finds nothing to close. The session comes back on restart. The folder is removed
  a minute after the next start.
- The checksum guards against a broken or swapped download, not against a compromised repository; the installer is
  still unsigned. Nothing installs in the background: the update runs only when the user presses the button.

## D-035 — Tabs on top, background image options, new tab cards, smoother and faster (2026-12-06)

Owner's report on 2.2.2 (ten points). Decided here:

- **Large interface size:** the sidebar and the top bar are zoomed as a whole (`--ui-zoom`), but the header row and
  the hidden sidebar's width were fixed pixels, so the zoomed bar did not fit its row and the sidebar's right edge
  (the tab close buttons) went under the page. The header row now grows with the zoom and the sidebar's width is
  divided by it. "Duża" is 110 % instead of 115 %.
- **Tabs on top** (`layout: "tabs"`): a tab strip across the top of the window (with the caption buttons), the top
  bar under it, no sidebar; workspaces sit next to the tabs when there is more than one. Tabs shrink to their icon,
  the wheel scrolls the strip, drag reorders, middle click closes, right click opens the tab menu. A new style
  "Karty u góry" in "Dostosuj" uses it; the Zen-like styles stay.
- **Background image:** blur (0–40 px) and visibility (10–100 %) next to the dimming; the image is its own layer, so
  it can be blurred. The new tab page can use the same image ("Tło nowej karty → Obraz").
- **New tab page:** a "Dostosuj stronę" button on the page opens "Dostosuj → Nowa karta". New cards: search field,
  analog clock, countdown timer. Everything stays local.
- **Address bar:** the suggestion list always starts with the typed text (open or search), so it no longer closes
  and reopens while typing; each reopening took a page snapshot (D-014), which made typing stutter. Fast typing asks
  the database once (40 ms).
- **YouTube:** the ad remover watched every change of the whole document with a MutationObserver; YouTube changes
  tens of thousands of nodes while loading and playing. It now checks the player four times a second while the tab
  is visible.
- **Animations:** placing the page during an animation sent one call per frame without waiting, so calls queued and
  the page lagged and jumped. One call runs at a time and only the newest rectangle waits.
- **Inactive window:** Windows paints Mica and Acrylic as a flat colour while another window is active; mixed with the
  theme tint the window changed colour. NOVA listens to `WM_ACTIVATE` and paints the theme colour fully while
  inactive.
- **Taskbar icon:** the big and small window icons are loaded from the program's icon resource at the sizes Windows
  asks for (`WM_SETICON`), instead of one scaled bitmap.
- **Task Manager:** the "WebView2" entries are NOVA's page processes (as Chrome's processes are). Unchanged: pages
  already sleep after 5 minutes in the background and at most 4 stay loaded (Settings → Wydajność).

## D-036 — Fixes after 2.3.0: tabs on top, icon, inactive window, clock layout (2026-12-06)

Owner's report on 2.3.0, tested on another PC. Decided here:

- **Tabs on top, page squeezed to the left:** the window grid kept a 0 px sidebar column; with no sidebar element the
  page column was placed into it, so the page and the new tab page were drawn in a strip a few pixels wide at the left
  edge. Tabs mode now has one column. Tabs measured themselves at their minimum width (size containment hides their
  content from the strip's sizing), so they also get an explicit width of 240 px. The strip is taller (42 px).
- **Taskbar icon:** the `.ico` stored its large sizes as PNG; the 48 px entry that Windows uses for the taskbar decoded
  as noise on some systems. All sizes are now stored as BMP (`scripts/make-icon.py`).
- **Inactive window:** the 2.3.0 fix (theme colour while inactive) was not what the owner wanted: Acrylic/Mica should
  stay while another window (the Start menu) is in front. NOVA now answers `WM_NCACTIVATE` "inactive" by letting
  Windows draw the frame as active, so DWM keeps the material. Not verified on the owner's PC yet.
- **macOS caption buttons:** the symbols shown on hover are centred in the dots.
- **Workspace badge:** more room in the sidebar footer so the active ring is not cut off.
- **Background image upload:** NOVA now says whether the image was set or why not (too large, unreadable).
- **New tab clock:** style (digital or with hands), place (middle or a corner), size, seconds and date.
- **YouTube speed and memory:** measured with a new diagnostic phase (`--selftest-phase=youtube`, not in the gate):
  time to playback was 1.0–1.5 s with ad blocking on and off alike, so the blocker is not the cause. With one YouTube
  tab the engine used about 1 GB (the page process about 510 MB, the GPU process about 255 MB). That is the
  Chromium engine's normal use for YouTube; no browser arguments are added to cut it (the engine keeps Chromium's
  defaults). Hidden tabs already lower their memory target and sleep. Task Manager lists WebView2 processes in their own
  group; an app cannot change that.

## D-037 — The background image belongs to the new tab page (2026-12-06)

Owner on 2.3.1: the picked image "does nothing" and does not show on an ordinary tab; move it to the new tab page.
The image was a window fill ("Kolory → Wypełnienie → Obraz"): it showed only around the page, which is a thin frame or
nothing at all with tabs on top. A web page always covers the content area, so no browser can put an image behind it.

- Picking an image now sets the new tab page's background ("Dostosuj → Nowa karta → Tło nowej karty → Obraz"); the
  change, remove, dimming, blur and visibility controls moved there.
- "Wypełnienie" offers colour and gradient; "Obraz" is listed there only while an older setup still uses it.
- Removing the image returns both the window fill and the new tab page to the theme.
- Checked with a 4032×3024 JPEG in the `shots` phase (`NOVA_TEST_PHOTO=<file>`).

