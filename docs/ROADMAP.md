# NOVA Browser — Roadmap

Every stage ends with: build → tests → regression check → report → **stop for owner approval**.

## Module dependency graph

```
nova-storage ─┬─► nova-data (settings, profiles, history, bookmarks)
              ├─► nova-tabs (tabs, workspaces, sessions)
              └─► nova-vault
nova-security ──► (used by everything)
nova-engine ──► engine_host ──► TabManager reconciliation ──► PerformanceManager
                    │
                    ├─► ExtensionManager
                    ├─► AdBlock (needs request interception)
                    └─► Downloads
UI shell (Stage 3) ──► needs IPC + settings (Stage 2)
Import (Stage 6) ──► needs bookmarks, history, tabs (Stage 4–5) + vault for passwords (Stage 7)*
```
\* Password import is wired at the end of Stage 7, since the vault does not exist in Stage 6.

## Stages

| Stage | Scope | Depends on | Key risk | Exit criterion |
|---|---|---|---|---|
| **0** Analysis | Docs, decisions | — | — | Owner approves architecture & decisions |
| **1** PoC | Minimal Tauri app, 1 UI webview + N content webviews, navigation, 2 WebView2 profiles, install 3–5 MV3 extensions, popup hosting, TrySuspend, request interception timing, baseline RAM | 0 | Extension compatibility; multiwebview stability | Written PoC report with measured numbers; go/no-go on WebView2 (D-001) |
| **2** Foundation | Cargo workspace, crates skeleton, Svelte app, typed IPC, settings, SQLite + migrations, error model, `tracing` logs, CI (fmt, clippy, tests, audit) | 1 | — | All green in CI; IPC round-trip tests |
| **3** UI shell | Window (custom titlebar), sidebar (collapse/resize/animate), top bar, address bar, dark/light, overlay strategy | 2 | Overlays above native webviews | Owner reviews running UI |
| **4** Basic browser | Navigation, tabs, pinned tabs, favicons, history (FTS), bookmarks, shortcuts, lazy loading | 3 | Engine reconciliation bugs | Functional + regression tests |
| **5** Workspaces & sessions | Workspaces, tab groups, session restore, crash recovery, closed tabs, split view, tab search | 4 | Data consistency | Restore after kill -9 test |
| **6** Import | Chrome/Edge/Brave/Firefox (Opera best-effort): bookmarks, history, open tabs | 4–5 | Format changes across versions | Tested on real sample profiles |
| **7** Password manager | Vault, crypto, autolock, generator, autofill, save prompt, backup, CSV import | 2, 4 | Security | Security test suite passes; owner reviews |
| **8** AdBlock | Engine, lists, updates, exceptions, cosmetic, stats panel | 1 (interception), 4 | CPU overhead | Measured overhead + site checks |
| **9** Extensions | Install/remove/enable, permissions, popups, updates, compat matrix | 1, 4 | API gaps | Published list of verified extensions |
| **10** Personalization | Theme engine, accent, opacity, tab styles, animation options, theme import | 3 | — | Options demo |
| **11** Extras | Order: Command Palette → Quick Search → Downloads → Profiles UI → PiP → Reading Mode → PDF (built-in WebView2) → Translation/Notifications | 4–10 | — | Per group review |
| **12** Optimization | Benchmarks 5/10/20/30 tabs, profiling, discard tuning, startup | all | — | Before/after numbers |
| **12b** Customization | Owner request (D-026): look drawer, layout, elements, buttons, new-tab page, look file | 10 | — | Selftest + captures |
| **12c** Customize center | Owner idea list (D-027): sections, search, undo/redo, section reset, sidebar order, bottom bar, focus mode, adaptive collapse, fonts, image/gradient fill, theme schedule, user CSS, setups, safe mode | 12b | — | Selftest + captures |
| **12d** Customize II | Owner idea list, part 2 (D-028): shortcut editor (UI + pages), new tab cards (recent, top, note, tasks, calendar), workspace accent; version 2.0 with a setup installer | 12c | — | Selftest + captures + installer test |
| **15** Polish after 2.0 | Owner feedback (D-029): caption buttons fix, icon, search engines and shortcuts, YouTube ads, browser styles (Zen, Brave, macOS, Windows 11), hidden sidebar, motion, tab sound | 12d | Native pages under HTML effects | Selftest `styles` + adblock YouTube step |
| **16** Zen layout | Owner feedback (D-031, D-032): Zen-like default look (one top bar, full-width address, bookmarks bar, hidden sidebar, "⋯" menu), settings as a page, Zen-style downloads, Wyczyść with undo, tab counter, copy address | 15 | Settings migration | Selftest default-look steps + full gate |
| **13** Final tests | Regression, security, import, extensions, sessions, stability (soak), installer | all | — | All suites green |
| **14** Release | NSIS/MSI installer, icon, versioning, signed auto-updates, user docs | 13 | Code signing cert | Owner approval — **no distribution without consent** |

## Feature triage (Stage 11 candidates)

| Feature | Difficulty | Notes |
|---|---|---|
| Command Palette / Quick Search | Low–Med | Pure UI + existing indexes; high value |
| Download Manager | Med | WebView2 `DownloadStarting` gives progress; resume depends on server + engine *(PoC)* |
| Profiles UI | Med | Engine part done in Stage 1/2 |
| PDF Viewer | Low | Built into WebView2 |
| DevTools | Low | `OpenDevToolsWindow()` |
| Picture-in-Picture | Low–Med | Chromium PiP works in WebView2 *(verify)* |
| Reading Mode | Med | Built in Stage 11 with an own text-only extractor instead of Readability (D-024) |
| Notifications control | Med | Permission + WebView2 `NotificationReceived` |
| Translation | High | Needs external service or local model — privacy decision required |
