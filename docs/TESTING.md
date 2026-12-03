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
Runs the real app against a throwaway data folder (`%TEMP%
ova-selftest-<pid>`), drives the engine directly, then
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

## Benchmark methodology (Stage 1 baseline, Stage 12 full)
- Scenarios: 5 / 10 / 20 / 30 tabs from a fixed URL list (mix of static, news, SPA, video page) — list versioned in repo.
- Metrics: RAM (private working set) and CPU, **separated**: `nova.exe` vs all `msedgewebview2.exe` children
  (identified by process tree / WebView2 `GetProcessInfos`); cold & warm startup to first paint; new tab time;
  tab switch time; memory after suspend/discard.
- Each measurement: 5 runs, report median + min/max, machine spec recorded. **No invented numbers.**
- Reference comparison: same URL list in Edge and Chrome on the same machine.

## Extension compatibility matrix (Stage 1 PoC, WebView2 158; re-verify in Stage 9)
| Extension | Version | Install | Content scripts | Popup | Service worker | Notes |
|---|---|---|---|---|---|---|
| uBlock Origin Lite | 2026.x | ✅ | ✅ (DNR blocking + registered scripts) | ✅ | ✅ | permissions granted silently |
| Dark Reader | 4.9.135 | ✅ | ✅ (manifest, ISOLATED + MAIN world) | ✅ | ✅ | |
| Bitwarden | 2026.11.0 | ✅ | not verified (login flow needs account) | ✅ | ✅ | side panel untested |
| React DevTools | current | ✅ | ✅ (chrome.scripting) | ✅ | ✅ | DevTools panel untested |

Source of truth: `poc/results/selftest.json`, `poc/results/selftest-ext-relaunch.json`.
