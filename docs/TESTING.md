# NOVA Browser — Testing Strategy

## Per-stage checklist (mandatory)
1. **Build:** `cargo build`, `cargo clippy -- -D warnings`, `cargo fmt --check`, `npm run check` (svelte-check), `npm run build`.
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
