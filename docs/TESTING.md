# NOVA Browser — Testing Strategy

## Per-stage checklist (mandatory)
1. **Build + static checks:** `powershell -File scripts/check.ps1` (fmt, clippy `-D warnings`, cargo test, stale-bindings
   check, svelte-check, vitest, vite build, app build, cargo audit when installed). Add `-SelfTest` to run the app self-test.
2. **Function tests:** unit + integration for the stage's features.
3. **Error tests:** invalid input, missing files, corrupted DB, network failure.
4. **Regression:** full test suite + manual smoke checklist of earlier stages.
5. **Report:** results recorded in CHANGELOG + stage report.

## Test layers
| Layer | Tool | What |
|---|---|---|
| Unit (pure crates) | `cargo test`, `proptest`, `insta` | tab ordering, state machine, vault crypto, URL policy, filter matching, importers (fixtures) |
| DB | `cargo test` with temp SQLite | migrations up from every past version, FTS queries |
| Frontend unit | `vitest` | stores, formatting, keyboard handling |
| IPC integration | Rust tests calling command handlers with a mock app | validation, error mapping |
| E2E | `tauri-driver` (WebDriver) | open tab, navigate, restore session, workspaces |
| Security | dedicated suite (see SECURITY.md §5) | IPC isolation, vault tamper, log scrubbing |
| Benchmarks | own harness in `benches/` | see below |

## App self-test (`nova-browser.exe --selftest`, debug builds only)
Runs the real app against a throwaway data folder (`%TEMP%\nova-selftest-<pid>`), drives the engine directly, then
drives the real Svelte UI (Stage 3) through `window.__novaShell`, and writes
`test-results/stage2-selftest.json` (gitignored). Exit code 0 only if every check passes. It needs network access
(example.com plus the four benchmark URLs below).

| Check | Stage 2 result (3 runs) |
|---|---|
| UI webview loads and completes an IPC round trip | pass |
| Content view created, page loaded, title event | pass |
| No `__TAURI__` / `__TAURI_INTERNALS__` / `isTauri` / `ipc` in pages | pass |
| Page `postMessage` never reaches the app; `hostObjects` throws | pass |
| App refuses `javascript:`; page-initiated `ms-settings:` cancelled | pass |
| `window.open` suppressed and reported | pass |
| Profile isolation (cookie + localStorage) between and within profiles | pass |
| UI + 2 profiles = one browser process | pass |
| set_bounds / hide / show | pass |
| Content host window above the UI webview (page actually visible) | pass (added Stage 3) |

Stage 3 UI checks (the UI is driven, results are read from native window state: content host rect, visibility,
`NovaCaptionHit` rect; tolerance 2 px). Window captures of NOVA only (`PrintWindow`) go to `test-results/stage3-ui/`.

| Check | Stage 3 result (3 runs) |
|---|---|
| Caption buttons registered flush top-right (vertical, above page) | pass (failed in run 1: 8 px inset, fixed) |
| Address bar opens a page exactly in the content slot | pass |
| Switch to top-bar layout without restart: page and caption buttons follow | pass |
| Collapse sidebar to the 52 px rail | pass |
| Caption buttons in the sidebar (user setting) | pass |
| Settings overlay hides the native page behind its snapshot | pass (~41 ms incl. 20 ms polling) |
| Closing the overlay shows the page again in place | pass |
| Light theme + captions back above the page | pass |

Stage 4 tab checks (core state + native window state; captures in `test-results/stage4-ui/`). 32 checks at Stage 4.

| Check | Stage 4 result (3 runs) |
|---|---|
| 6 tabs open, live views capped at 4, one visible host | pass |
| Activating a discarded tab recreates it; exactly one page visible, in the slot | pass (failed once: test used a blocking wait inside async code; fixed in the test) |
| `target=_blank` link opens a tab next to its opener, same profile | pass |
| Pin moves to front; close + reopen closed tab | pass |
| History visits recorded per profile and found by full-text search | pass |
| Ctrl+D path bookmarks the active page | pass |
| Page `prefers-color-scheme` follows the NOVA theme (light, dark) | pass |
| Favicons received for loaded tabs | pass |
| Session saved (blank tabs excluded) | pass |
| Mica backdrop follows the setting: stored value + `DWMWA_SYSTEMBACKDROP_TYPE` (solid → 1, mica → 2) on the main window | pass (added with D-016, 1 run) |

Stage 5a workspace checks (captures in `test-results/stage5a-ui/`). 40 checks in total.

| Check | Stage 5a result |
|---|---|
| New workspace with its own profile: one blank tab, becomes current | pass |
| Pages in that workspace use its profile | pass |
| Ctrl+Alt+1 (selectWorkspace) switches back; the workspace's active tab is shown, one page visible | pass |
| Tab moved to a workspace of another profile is reopened there (new tab, target profile), not put on the closed stack | pass (failed in run 1: the test looked for the old tab id; the run also exposed that the moved tab was offered by Ctrl+Shift+T, fixed with `TabStrip::reopen_in`) |
| Group from a tab, add another, rename; members contiguous | pass |
| Collapsing moves activation out of the group; closing the group closes its tabs | pass |
| Tabs of every workspace + current workspace saved | pass |
| Deleting a workspace closes its tabs; the last workspace cannot be deleted | pass |

Stage 5b split-view checks (captures 12–16 in `test-results/stage5a-ui/`). 46 checks in total. Host rectangles are
compared with Rust's own `pane_rect` (tolerance 2 px).

| Check | Stage 5b result (1 run) |
|---|---|
| Two pages side by side, each exactly in its half; the added page has the focus | pass |
| Focusing the other page (WebView2 `GotFocus`, programmatic) makes it active; the address bar loads into it only | pass |
| Divider ratio 70/30 resizes both pages | pass |
| An overlay hides both pages; closing it shows both | pass |
| Another tab shows one page; back to the pair shows both | pass |
| Saved in the session with its ratio; ending the split leaves one page | pass |

Stage 6a import checks (sample profiles written by `nova_import::sample`, never the user's browsers; captures in
`test-results/stage6-ui/`). 49 checks in total.

| Check | Stage 6a result (3 runs) |
|---|---|
| Sample Chrome and Firefox profiles detected (debug-only `NOVA_IMPORT_LOCAL/ROAMING` override) | pass |
| Wizard (source → preview → Importuj) imports bookmarks with folders and history into the current profile | pass |
| Importing the same profile again adds nothing | pass |

Run 1 of the full gate had one failure in Stage 5b ("focusing the other page"): the check needs NOVA to be the foreground
window. It passed in the next 3 runs; it is a known environment dependency, not a regression.

Real profiles (`nova-browser.exe --selftest-phase=import-real`, owner's consent, D-019) read this computer's Chrome
and Edge profiles into an in-memory database and write counts only to `test-results/stage6-import-real.json`.
Stage 6a: 2 profiles, history read and imported twice (second import added 0 visits); neither profile has a
`Bookmarks` file, so real bookmark files are covered by the sample formats only.

Format unit tests (`crates/nova-import/tests/samples.rs`): Chromium `Local State` / `Bookmarks` / `History`, missing
profile folders, damaged JSON and database (reported, never hidden), Opera old and new layout, Firefox `profiles.ini`
(paths outside the folder rejected) and `places.sqlite` read while its WAL is still open.

Crash recovery (`scripts/crash-test.ps1`, part of `check.ps1 -SelfTest`): phase 1 opens 3 pages in 2 workspaces
with a group and (Stage 5b) a split, and saves the session, the script kills the process (`Stop-Process -Force`), phase 2 checks the crash
flag, the restored tabs/workspaces/group/split, that only the shown pair got views (lazy), and clicks the notice's
"Zacznij od pustej" button in the DOM; phase 3 checks that the clean exit of phase 2 is not reported as a crash.
5/5 pass.

Stage 5a manual tests (not automated): dragging a tab into / out of a group with the mouse (the drop logic is
exercised only through `tab_move`), Ctrl+Alt+digit pressed inside a page, AltGr typing of Polish characters in a
page (unit-tested in the shortcut tables only), keyboard navigation of tab search.

Memory, Stage 5a (single run, 7 tabs, at most 4 live views): 450.9 MB total, app process 15.8 MB.
Stage 5b, same point of the run: 451.9 MB total, app process 15.4 MB (single run).

Stage 5b manual tests (not automated): dragging the divider with the mouse (the self-test sets the ratio through the
same command), a real mouse click into the other page (the test raises the same `GotFocus` through `MoveFocus`),
dragging a pair in the tab list.

Unit tests added in Stage 4: `nova-tabs` 19 (placement, close/activation order, reopen, plan/discard, restore),
`nova-data` history/bookmarks/session (FTS incl. ł/ó folding, visit counts, blank tabs, favicon size cap),
`browser.rs` 11 (effects for close/activate/new window/blocked/shortcuts), `shortcut_table` (engine), vitest
`shortcuts.test.ts`.

Stage 4 manual tests (not automated): keyboard shortcuts pressed inside a page (the table is unit-tested, the
WebView2 accelerator path is not driven by the self-test), session restore after a real restart, drag to reorder,
middle-click close, keyboard navigation of the tab list, OAuth-style popups that use `window.opener` (expected to fail).

Memory, Stage 4 (7 tabs, at most 4 live views): 390.8 / 410.3 / 435.3 MB total, app process 11.2–11.4 MB. Same run,
5 live views (engine section): 561–581 MB. Live sites change between runs; no medians yet.

Known flake: in 1 of 4 Stage 3 runs "UI + 2 profiles = one browser process" saw `browser=2` (two of everything).
Not reproduced in the next three runs; suspected cause is the process-tree sample picking up a still-exiting
engine from the previous run. To be investigated with WebView2 `GetProcessInfos` in the benchmark harness.

Not covered automatically (manual): hover flyout on the collapsed rail, sidebar resize by drag, Snap Layouts
flyout, 150 % DPI (the bounds maths uses the scale factor, but only 100 % was run on this machine).

Memory, private bytes, NOVA process + all `msedgewebview2` children (Windows 11, WebView2 158, debug build of the app):

| Scenario | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| UI only | 191.8 MB | 196.0 MB | 192.5 MB |
| 1 view | 281.4 MB | 283.9 MB | 291.8 MB |
| 5 views, 1 visible | 683.6 MB | 583.3 MB | 591.9 MB |

Stage 3 (same scenario, Hα UI loaded; 2 runs with memory output): UI only 193.6 / 195.7 MB, 1 view 285.3 / 286.7 MB,
5 views 567.9 / 579.4 MB. App process 10.2–11.0 MB.

The app process itself is ~10 MB in all runs. For comparison only (different day, live sites change): Stage 1 PoC 766–779 MB,
Chrome 158 580 MB for the same URLs. Proper 5-run medians come with the benchmark harness (Stage 12).

## Personalization checks (Stage 10, `--selftest-phase=personalization`, also in the full `--selftest`)
- Theme colours are verified on the real window: a pixel of the sidebar is sampled after each preset/mode and must
  equal the palette's chrome colour (8 preset/mode pairs + a custom theme).
- Tab density and styles: the active row's filled height is measured in a pixel column (34 px / 28 px; 0 for outline
  and minimal).
- Backdrops through `DWMWA_SYSTEMBACKDROP_TYPE` (2 Mica, 4 Mica Alt, 3 Acrylic, 1 none); the tint changes the
  painted sidebar.
- Pages' `prefers-color-scheme` follows a light custom theme even when the mode setting says dark.
- A real Chrome Web Store theme (Just Black) is downloaded, signature-checked, imported and painted.
- Unit tests: WCAG contrast of every preset in both modes, accent text ≥ 4.5:1, `.novatheme` round trip and refusals,
  Chrome theme colour reading.

## Extras checks (Stage 11, `--selftest-phase=extras`, also in the full `--selftest`)
- Command palette: opening it hides the native page (overlay), closing shows it again.
- DevTools: a "DevTools" window of NOVA's own WebView2 processes appears, then closes.
- Downloads, from a local HTTP server in the selftest (3 MB, slow, `Range` support) into a test folder: the entry
  appears with its size, progress arrives, pause stops the bytes, resume completes it and every byte is compared,
  the same file again gets a ` (1)` name, cancel leaves no partial file, remove keeps the file, clear empties the list.
  Ran 4× in a row while building the stage (the first server version closed its socket abruptly and made resume flaky;
  the server now closes gracefully).
- Reading mode on a news-like test page: title, author, headings, quote and list are kept; navigation, share bar,
  sidebar, comments and footer are left out; `&lt;img onerror&gt;` in the text stays text. A short page is refused.
  F9 shows the view and closes back to the page.
- PDF: `document.contentType` is `application/pdf` in the tab and no download is created.
- Picture-in-Picture: a trusted click (DevTools protocol `Input.dispatchMouseEvent`, test only) on the page's button
  opens PiP (`requestPictureInPicture` resolves), `exitPictureInPicture` closes it.
- Profiles: rename and colour saved through the UI; deleting a profile that has a database and a WebView2 profile
  folder (`EBWebView/WV2Profile_<name>`) removes NOVA's folder at once and WebView2 accepts the deletion. WebView2
  removes its folder immediately when nothing holds it (seen in the `extras` phase, ~0.3 s), otherwise at
  browser-process exit; the selftest reports that part as INFO when it is deferred.
- Unit tests: download interrupt reasons, unique file names, download list lifecycle, reader parsing (unknown kinds
  dropped, size limits, short pages refused), shortcuts Ctrl+K / Ctrl+J / F9 / F12, palette scoring, download
  formatting.

## Performance checks (Stage 12, `--selftest-phase=performance`, also in the full `--selftest`)
- A background tab is put to sleep (sleep time set to 2 s for the test), then shown again: it is awake and its page
  answers a script.
- Lowering "Załadowane karty" to 2 through `settings_update` unloads tabs at once (4 → ≤2); the setting is restored.
- Unit tests: performance settings limits (2–16 loaded tabs, 0–240 minutes).

## Customization checks (Stage 12b, `--selftest-phase=customize`, also in the full `--selftest`)
- Sidebar on the right: the page rectangle is exactly left of it and the caption buttons are in the top-right corner.
- Interface size "Duża": the caption-button hit area grows ×1.15 with the zoomed sidebar (drawn and clickable areas
  match).
- Classic top-bar layout puts the page below the bar; the new tab shows NOVA's own page (no engine view); the
  "Dostosuj" drawer opens; reset restores the default look and leaves other settings (performance) unchanged.
- Window captures of NOVA's own window: `test-results/stage12b-ui/` (default, right sidebar, large, minimal, classic,
  paper/round/serif, new tab, drawer).
- Unit tests: settings defaults and limits for the new keys (old documents load), `.novalook` round trip, foreign
  files and non-look sections rejected.

## Benchmark methodology (Stage 1 baseline, Stage 12 full: `scripts/bench.ps1`)
- Scenarios: 5 / 10 / 20 / 30 tabs from a fixed URL list (mix of static, news, SPA, video page) — list versioned in repo.
- Metrics: RAM (private working set) and CPU, **separated**: `nova.exe` vs all `msedgewebview2.exe` children
  (identified by process tree / WebView2 `GetProcessInfos`); cold & warm startup to first paint; new tab time;
  tab switch time; memory after suspend/discard.
- Each measurement: 5 runs, report median + min/max, machine spec recorded. **No invented numbers.**
- Reference comparison: same URL list in Edge and Chrome on the same machine.

### Stage 12 results (D-025, 2026-12-04)
AMD Ryzen 7 9800X3D, 31.1 GB RAM, Windows 11, WebView2 158.0.4370.45, release build, `bench/urls.txt` (example.com,
Wikipedia en/pl, MDN, Hacker News, BBC News, a GitHub repo, a YouTube video, onet.pl, Stack Overflow; cycled with
`?nova_bench=i` above 10 tabs). Medians (min–max of total private memory); NOVA = `nova-browser.exe` + every WebView2
child; `scripts/bench.ps1`. Network pages vary between runs: which pages are loaded matters more than their number.

| Tabs | NOVA default (4 loaded) | + sleep after 5 s (test) | 2 loaded | Chrome 158, all loaded |
|---|---|---|---|---|
| 5 | 490 MB (484–515) | 489 MB | 364 MB | 553 MB (550–564) |
| 10 | 1214 MB (1200–1242) | 1166 MB | 819 MB | 1247 MB (1229–1268) |
| 20 | 1256 MB (1120–1262) | 1087 MB | 795 MB | 1897 MB (1885–1916) |
| 30 | 1556 MB (1130–1585) | 1157 MB | 834 MB | 2531 MB* |

| Tabs | Idle CPU engine %: default / sleep / Chrome | Load (median per tab) | Switch to loaded / unloaded tab | New tab |
|---|---|---|---|---|
| 5 | 0.9 / 2.3 / 0.3 | 362 ms | 5.6 ms / 99 ms | 10 ms |
| 10 | 2.0 / 1.1 / 1.9 | 329 ms | 5.8 ms / 98 ms | 15 ms |
| 20 | 2.8 / 0.5 / 2.0 | 355 ms | 5.6 ms / 99 ms | 14 ms |
| 30 | 6.9 / 0.9 / 3.9 | 245 ms | 5.5 ms / 118 ms | 13 ms |

- Default runs: 5; sleep and 2-loaded variants: 3 runs; Chrome: 5 runs, measured 3 s per tab after opening all at once.
  \*One of five Chrome 30-tab readings failed (0 MB) and is in the median, which understates Chrome.
- The NOVA app process stays at 24–29 MB; the rest is WebView2. Switching measures until the page window is shown;
  an unloaded tab measures until its page has loaded again.
- Startup (5 cold + 5 warm): baseline cold 471 ms (450–490) to UI ready, 709 ms to the first page; warm 452 ms.
  Later sessions: 477–597 ms. Log breakdown: NOVA's own setup ~22 ms, UI ready ~47 ms after the window, WebView2
  creating the UI controller 337–443 ms; the spread is WebView2's. Startup code was not changed.
- Baseline (before the stage, valid runs 1, 2, 3, 5) matched the default rows within noise: 499 / 1257 / 1202 /
  1356 MB. Run 4 was excluded (process-id reuse, fixed in `diag.rs`).
- Small negative CPU values (−0.3 %) happen when an engine process exits between the two readings.

## Extension compatibility matrix (Stage 9, WebView2 158, installed through NOVA)
Installed from Chrome Web Store links (CRX3 verified with two signatures, store id kept), selftest phase
`--selftest-phase=extensions` (also part of the full `--selftest`).

| Extension | Version | Install (ms) | Content scripts | Popup | Popup tab actions | Notes |
|---|---|---|---|---|---|---|
| uBlock Origin Lite | 2026.1127.1828 | ✅ ~3000–5500 | ✅ | ✅ 65 elements | ⚠️ | consent shows the ad-blocker note |
| Dark Reader | 4.9.135 | ✅ ~500 | ✅ (styles iana.org) | ✅ 336 elements | ⚠️ site toggle shows "about:" | skips pages that are already dark |
| Bitwarden | 2026.11.0 | ✅ ~3000–14000 | not verified (needs account) | ✅ 127 elements | ⚠️ fill from popup | side panel unsupported |
| React DevTools | 8.0.0 | ✅ ~450 | ✅ | ✅ 10 elements | – | DevTools panel unsupported |
| Local test extension | 1.0 → 2.0 | ✅ 12–22 | ✅ | ✅ + chrome.storage | – | in-place update keeps data |

**Known limitation (WebView2):** each WebView is its own window for the extension APIs. In a popup
`chrome.tabs.query({active: true, currentWindow: true})` returns the popup itself (measured: 4 NOVA tabs + popup +
helpers = 6 windows). Popup actions that target "the current page" therefore do not reach it. Content scripts,
service workers and storage work normally. Install times depend on the store download.
