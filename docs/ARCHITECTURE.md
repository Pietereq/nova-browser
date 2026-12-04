# NOVA Browser — Architecture

> Status: **Stage 2 (foundation) implemented.** Sections 0 and 2 describe what exists; sections 4–7 are still the
> design for later stages. Where the original Stage 0 design was changed, section 0 says so and why.

## 0. As built after Stage 6a

| Piece | Where | State |
|---|---|---|
| App shell, IPC commands, logging, data paths | `src-tauri` | done |
| URL/navigation policy, `Secret<T>` | `crates/nova-security` | done, table-tested |
| SQLite + versioned migrations | `crates/nova-storage` | done |
| Settings (typed, merge-patch, recovery), profiles | `crates/nova-data` | done |
| WebView2 host: own controllers, profiles, events, favicons, page shortcuts | `crates/nova-engine` | done |
| Tab model (pure, no engine): workspaces, groups, closed stack, split pairs | `crates/nova-tabs` | done (Stage 5b), 43 tests |
| History, bookmarks (folder tree), session, workspaces, clean-exit flag | `crates/nova-data` | done (Stage 6a) |
| Import: detect browsers/profiles, read bookmarks + history (temp copies) | `crates/nova-import` | done (Stage 6a); open tabs in 6b |
| Browser state: tabs ↔ engine views, effects | `src-tauri/src/browser.rs` | done (Stage 4) |
| Window chrome: frameless, custom caption buttons + Snap Layouts | `src-tauri/src/window_chrome.rs` | done (Stage 3) |
| Svelte UI shell (Hα, two layouts, overlays, settings, tabs, history, bookmarks) | `src/` | done |

**Changes from the Stage 0 design (all agreed):**
- **Content views are our own WebView2 controllers (D-012)**, not Tauri webviews. Tauri injects its IPC bootstrap
  into every webview it creates, so content cannot be made a Tauri webview safely. The Tauri window hosts only
  the UI webview; `nova-engine` creates content controllers as children of the same HWND.
- **One WebView2 environment for everything.** The UI webview gets it via `WebviewWindowBuilder::with_environment`,
  content profiles are `ICoreWebView2ControllerOptions::ProfileName` values inside it (`nova-<uuid>`). Verified:
  UI + 2 profiles = exactly one `msedgewebview2` browser process; cookies/localStorage isolated between profiles.
- **Typed bindings via `ts-rs`** (not tauri-specta, which is still a release candidate). `cargo test` writes
  `src/lib/bindings/*.ts`; `scripts/check.ps1` fails if they are stale.
- **Data folder** is `%LOCALAPPDATA%\dev.novabrowser.app\` (Tauri identifier): `app.db`, `Logs\`, `WebView2\`
  (one user-data folder; browser profiles live inside it). Per-profile `nova.db`/`vault.db` come with later stages.

**Threading.** All WebView2 calls run on the UI (STA) thread. `EngineHost` lives in a thread-local there;
async commands reach it through `bridge::call` (`run_on_main_thread` + channel, 15 s timeout → `engine` error).
`create_environment` initialises COM (STA) itself because Tauri's `setup` runs before wry does.

**Content-view hardening (verified by `--selftest`).**
`AreHostObjectsAllowed=false`, no `__TAURI__`/`__TAURI_INTERNALS__`/`ipc` in pages,
every top-level and frame navigation checked by `nova_security::check_navigation` (javascript:, file:, dangerous and
unknown schemes cancelled; external protocols cancelled until a consent prompt exists), `window.open` suppressed
and reported. Since Stage 7 web messaging is on only for the login-capture script (D-020): it hides `chrome.webview`
from page scripts, and the `WebMessageReceived` handler accepts only a size-limited login report from the top frame
(page address from WebView2); anything else is dropped and logged.

**Password vault (Stage 7, D-020).** `crates/nova-vault` (Argon2id + AES-256-GCM, `vault.db` next to `app.db`) has no
Tauri or WebView2 code. `src-tauri/src/vault.rs` holds the IPC commands, autolock, clipboard, fill and save-prompt
logic; `src-tauri/src/os.rs` the Windows clipboard, file dialogs, idle time and lock/sleep notifications.

**Stage 3 additions.**
- **Content host windows.** Each content controller lives in its own `NovaContentHost` child window that is raised
  to `HWND_TOP` on create/show. Without it, wry's own child window ended up above the page (Stage 2 bug: the page
  was invisible although every engine event worked). Guarded by a self-test check of the child z-order.
- **Caption buttons (`window_chrome.rs`).** The top-level window is subclassed and answers `WM_NCHITTEST` with
  `HTMINBUTTON` / `HTMAXBUTTON` / `HTCLOSE` for rectangles the UI reports (`window_set_caption_buttons`), so
  Windows 11 shows Snap Layouts. A 1/255-alpha `NovaCaptionHit` child and the subclassed `WRY_WEBVIEW` return
  `HTTRANSPARENT` there. Hover/pressed/maximized state goes back to the UI as `window://caption`. Needs ComCtl v6
  (custom manifest, `windows-app-manifest.xml`).
- **Overlays (D-014).** UI that must cover the page (settings, collapsed-rail flyout) uses a snapshot:
  `view_capture` (CapturePreview JPEG → data URL) → `<img>` painted in the page rectangle → native view hidden.
  Closing shows the view first, then drops the image. ~40 ms to open.
- **Layouts (D-013).** `appearance.layout` = `vertical` | `topBar`, `appearance.captionPlacement` = `abovePage` |
  `sidebar` (vertical only), `sidebar.width` 180–480, `sidebar.collapsed`. All switch live, no restart.

**Stage 4 additions.**
- **Rust owns tab state.** `BrowserState` (in `AppCore`) holds a `nova_tabs::TabStrip` and the runtime state of each
  view (loading, back/forward, crashed). Commands and engine events change it and return `Effect`s that run on the
  UI thread (`browser::run_effects`); every change publishes a full `BrowserSnapshot` on `browser://tabs`. The UI only
  renders snapshots. `TabStrip::plan` decides which views exist: the active one is shown, at most
  `performance.liveTabs` live views (default 4, D-025), the least recently used beyond that are closed (discarded) and recreated from their
  URL on activation. A discarded tab loses its back/forward list (WebView2 cannot serialise it).
- **Session** lives in `app.db` (`session_tabs`, migration 0002, cascades on profile delete), not in a per-profile file
  as planned in §6, because one window can mix profiles. Saved every 1.5 s when dirty and on exit; restored lazily
  (only the active tab gets a view). Blank tabs are not saved; favicons up to 32 KB are.
- **Per-profile `Profiles/<uuid>/nova.db`** (`PROFILE_MIGRATIONS`): `history_urls` + `history_visits`, `history_fts`
  (FTS5, `unicode61 remove_diacritics 2`, ł/Ł folded in triggers because unicode61 does not decompose it),
  `bookmarks` (flat, url unique; folders later). Only http(s) URLs are recorded.
- **New windows** (`target=_blank`, `window.open`) become tabs after their opener in the same profile, in the
  foreground when user-initiated. They are opened without an `opener` relationship (OAuth popups that post back to
  `window.opener` will not work yet).
- **Shortcuts inside pages** come from WebView2 `AcceleratorKeyPressed` (`nova_engine::shortcut_for`); the same table
  exists in TS for when the UI has focus. Address bar / bookmark / history shortcuts move focus to the UI webview.
- **Page colour scheme** follows the NOVA theme via `ICoreWebView2Profile::SetPreferredColorScheme`.
- **Window backdrop (D-016).** The main window is transparent; `window_chrome::apply_backdrop` sets Mica (variant by
  theme) or none from `appearance.backdrop`, at start and when the setting or theme changes (UI thread).

**Stage 5a additions (D-017).**
- **Workspaces** (`workspaces` table, `app.db` migration 0003): named sets of tabs in one window, each bound to exactly
  one profile for its lifetime. All tabs live in one `TabStrip`; each tab carries its workspace, group and profile.
  The strip keeps the current workspace and one active tab per workspace; index-based operations (move, Ctrl+1..9,
  Ctrl+Tab) work inside the current workspace. `plan()` shows only the current workspace's active tab; the
  least-recently-used discard spans all workspaces (still `MAX_LIVE_VIEWS = 4`).
- **Moving a tab to a workspace of another profile** closes it there and reopens its URL in the target profile
  (cookies and logins do not travel); the UI shows a notice. Same-profile moves keep the live view.
- **Deleting a workspace** closes its tabs without putting them on the closed-tab stack (deviation noted in the
  Stage 5a report); the last workspace and the profile of the last workspaces cannot be deleted.
- **Tab groups** (`tab_groups`): name, colour, collapsed; per workspace. `normalize()` keeps pinned tabs first and
  group members contiguous; a pinned tab leaves its group. Collapsing the active tab's group moves activation to the
  next tab after the group (else the one before); a group that is the only content stays open.
- **Closed tabs persist** (`closed_tabs`, 25 per window) and reopen into their own workspace.
- **Crash recovery.** `app_state.clean_exit` is set to `0` when a run begins and to `1` after the final session save
  on `RunEvent::Exit`. A run that finds `0` reports `crashRecovered` in `app_info`; the session is restored lazily
  as usual and the UI shows a notice with "Zacznij od pustej" (`session_start_fresh`).
- **Stage 4 upgrade:** session rows without a workspace move to a workspace of their profile (the default profile's
  is "Osobisty"; others are named after the profile).
- **Shortcuts:** Ctrl+Alt+1..9 select a workspace (switcher order), Ctrl+Shift+A opens tab search (all workspaces).
  No shortcut fires while AltGr is held (Polish layout: AltGr = Ctrl+Alt produces ą, ś, ...).

**Stage 5b additions (D-018).**
- **Split view = a pair of tabs** (`nova_tabs::Split { left, right, ratio }`, ratio in per mille 200–800). The right
  tab always follows the left one and shares its group (`normalize`); the pair moves, groups and drags as a unit.
  Activating either tab shows both; the active tab is the focused half, so every "active tab" path (address bar,
  back/forward, Ctrl+D, page shortcuts, history panel profile) needs no change. Closing, pinning or moving either tab
  to another workspace ends the split; closing the focused half focuses the other one.
- **`plan()`** shows the active tab and its partner, keeps both out of the discard (`MAX_LIVE_VIEWS` still 4, so a
  shown split leaves 2 for recently used tabs) and creates both views lazily.
- **Geometry lives in Rust:** `browser::pane_rect` splits the content rectangle into two pages with an 8 px gap and a
  2 px margin each. The snapshot carries `panes` (CSS px) so the UI draws the divider in the gap and the focus ring in
  the margins from the same numbers; the divider sends `split_set_ratio`.
- **Focus by click:** `nova-engine` reports WebView2 `GotFocus` as `EngineEvent::Focused`; for the other page of
  the shown split it becomes the active tab (no re-layout).
- **Overlays (D-014)** capture every shown page: `content_capture` returns `PageCapture { rect, dataUrl }[]`.
- **Session:** `session_tabs.split_ratio` (migration 0004) on the left tab; a pair whose right tab is blank is not
  saved as a split.

**IPC surface (UI webview only, `capabilities/ui.json`):** `app_info`, `ui_ready`, `log_from_ui`, `settings_get`,
`settings_update`, `profiles_list`, `profile_create|rename|delete`, `browser_state`, `content_set_rect|set_overlay|capture`,
`tab_new|navigate|activate|close|move|set_pinned|history|shortcut`, `history_search|list|delete|clear`,
`bookmarks_list`, `bookmark_toggle_active|remove|rename`, `suggest`, `workspace_create|update|delete|switch`,
`tab_move_to_workspace`, `group_create|update|ungroup|close`, `tab_set_group`, `session_start_fresh`,
`split_create|end|set_ratio`,
`window_set_caption_buttons`, plus the window permissions
`start-dragging`, `minimize`, `toggle-maximize`, `close` (keyboard activation of the caption buttons).
Errors are `AppError { code, message, field }`; storage/engine internals go to the log, never to the UI.

### Extensions (Stage 9, D-022)
- `crates/nova-extensions`: CRX3 parsing and signature checks (Windows CNG), unpacking, manifest reading
  (permissions grouped for the consent screen), store links, Omaha update requests and responses.
- `nova-engine` `host/extensions.rs`: per-profile `ICoreWebView2Profile7` calls (list, add, enable, remove). The
  profile object is always taken from a live view; a profile with no open view gets a hidden 1×1 helper view.
- `src-tauri/src/extensions.rs`: install flow (prepare → consent → install), in-place updates (disable, swap the
  folder, enable: keeps `chrome.storage`), popups as separate content views sized to their page and closed on focus
  loss, daily update checks. UI: `ExtensionStrip` (pins + puzzle), `ExtensionMenu`, `ExtensionConsent`,
  `ExtensionsPanel`.

### Personalization (Stage 10, D-023)
- Settings `appearance`: `preset`, `customTheme` (five colours), `customAccent`, `tint`, `tabDensity`, `tabStyle`,
  `animationSpeed`, `backdrop` (+ Mica Alt, Acrylic). `Appearance::effective_theme()` gives light/dark for the Mica
  variant and pages.
- `src/lib/themes.ts` resolves the palette (presets, derived custom palette, accent text by WCAG contrast) and
  `App.svelte` writes it to `:root` as CSS variables. `src-tauri/src/themes.rs`: `.novatheme` files and Chrome theme
  colours (`nova-extensions::read_chrome_theme`).

### Extras (Stage 11, D-024)
- Engine `host/downloads.rs`: one table of running downloads shared by all views (through `Blocking`), events
  `DownloadStarted` / `DownloadProgress` (≤ 4 per second) / `DownloadStateChanged`, `download_action`,
  `set_download_dir`. App `downloads.rs` keeps each profile's list in `nova.db` and emits `downloads://changed`.
- `reader.js` (fixed script, run with `execute_script`) → `reader.rs` validates the text blocks → `ReaderView`.
- `CommandPalette.svelte` + `palette.ts`; `DownloadsPanel.svelte`; profile editor in `SettingsPanel.svelte`.
- Profile deletion: `AppCore::delete_profile` (registry, workspaces, NOVA folders) then
  `EngineHost::delete_profile_data` (WebView2 profile). `remove_orphan_profile_data` also runs at start.

## 1. Goals and non-goals

**Goals (in priority order):** stability → security → performance → quality of UX → feature count.

**Non-goals for v1:** macOS/Linux builds, sync between devices, own rendering engine, own extension store, mobile.

## 2. High-level picture

```
┌──────────────────────────── NOVA main window (Tauri / tao HWND) ────────────────────────────┐
│ ┌──────────────┐ ┌──────────────────────────────────────────────────────────────────────┐ │
│ │              │ │  Chrome UI webview (Svelte) — top bar, address bar, menus, overlays    │ │
│ │  Chrome UI   │ ├──────────────────────────────────────────────────────────────────────┤ │
│ │  webview     │ │                                                                      │ │
│ │  (Svelte)    │ │   Content webview(s) — one WebView2 controller per *live* tab        │ │
│ │  sidebar     │ │   (only the visible one(s) are shown; split view = 2 visible)        │ │
│ │              │ │                                                                      │ │
│ └──────────────┘ └──────────────────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
        ▲  Tauri IPC (typed commands + events, capability-restricted)
        ▼
┌──────────────────────────────── Rust core process ─────────────────────────────────────────┐
│ BrowserCore (orchestrator, single source of truth for state)                                │
│  ├─ EngineHost (WebView2 environments, controllers, profiles)                               │
│  ├─ TabManager ─ WorkspaceManager ─ SessionManager ─ PerformanceManager                     │
│  ├─ HistoryManager ─ BookmarkManager ─ DownloadManager ─ SettingsManager ─ ThemeEngine      │
│  ├─ PasswordVault ─ AdBlockEngine ─ ExtensionManager ─ ProfileManager ─ ImportExport        │
│  └─ Storage (SQLite per profile, migrations) ─ Security (URL policy, IPC guard, secrets)    │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
        ▼
  msedgewebview2.exe processes (browser, GPU, network, renderers, extension SW) — owned by the Evergreen runtime
```

### Key architectural rule
**The UI (Svelte) is a view, not a source of truth.** All browser state (tabs, workspaces, history, …) lives in Rust.
The UI receives *snapshots + incremental events* and sends *intents* (commands). This keeps the UI cheap, keeps
logic testable without a webview, and prevents a compromised/buggy UI from corrupting state.

### Two kinds of webviews — strictly separated
| | Chrome UI webview | Content webviews |
|---|---|---|
| Loads | bundled app assets only (`tauri://` / `http://tauri.localhost`) | arbitrary internet pages |
| Tauri IPC | yes, restricted by capabilities | **never** — no IPC bridge, no `__TAURI__` injected |
| Extensions | no | yes (per profile) |
| User data | app-internal | per browser profile data dir |

Content webviews must never be able to call Rust commands. This is the single most important security boundary.

## 3. Module map (Rust crates / modules)

The backend is a **Cargo workspace**; heavy, independently testable parts are separate crates so they compile
and test without Tauri.

| # | Module | Crate / path | Responsibility | Depends on |
|---|---|---|---|---|
| 1 | Browser Core | `src-tauri/src/core` | Orchestrator, owns `AppState`, routes commands, emits events | all managers |
| 2 | Browser Engine | `crates/nova-engine` | WebView2 env/controller lifecycle, navigation, bounds, suspend, memory target, request interception hooks | webview2-com / Tauri |
| 3 | Tab Manager | `crates/nova-tabs` | Tab model, ordering, pin, groups, closed-tab stack, state machine | storage |
| 4 | Workspace Manager | `crates/nova-tabs::workspace` | Workspaces, per-workspace tabs/pins, profile binding | tabs, profiles |
| 5 | Bookmark Manager | `crates/nova-data::bookmarks` | Tree of folders/bookmarks, search | storage |
| 6 | History Manager | `crates/nova-data::history` | Visits, frecency, FTS search, retention | storage |
| 7 | Password Manager | `crates/nova-vault` | Encrypted vault, KDF, DPAPI wrap, autolock, generator | crypto crates |
| 8 | Extension Manager | `src-tauri/src/extensions` | Install (unpacked/CRX), enable/disable, list, popups host | engine |
| 9 | AdBlock Engine | `crates/nova-adblock` | Filter list download/compile/cache, request matching, cosmetic CSS | `adblock` crate |
| 10 | Download Manager | `src-tauri/src/downloads` | Hooks `DownloadStarting`, progress, history, MOTW, resume | engine, storage |
| 11 | Profile Manager | `crates/nova-data::profiles` | Profile registry, data dirs, isolation | storage |
| 12 | Theme Engine | `src/lib/theme` (TS) + settings | Token-based themes (CSS variables), import/export JSON | settings |
| 13 | Settings Manager | `crates/nova-data::settings` | Typed settings, schema versioning, defaults, change events | storage |
| 14 | Session Manager | `crates/nova-tabs::session` | Periodic + on-change snapshot, crash recovery, restore | tabs |
| 15 | Import/Export | `crates/nova-import` | Detect browsers/profiles, read bookmarks/history/tabs, CSV passwords | data, vault |
| 16 | Performance Manager | `src-tauri/src/performance` | Idle tracking, discard/suspend policy, memory targets, metrics | engine, tabs |
| — | Security | `crates/nova-security` | URL scheme policy, input sanitizers, secret types (`zeroize`), IPC validation | — |
| — | Storage | `crates/nova-storage` | SQLite pool, migrations, WAL, backup | `rusqlite` |

Rule: crates `nova-tabs`, `nova-data`, `nova-vault`, `nova-adblock`, `nova-import`, `nova-security`, `nova-storage`
**do not depend on Tauri or WebView2** — they are pure Rust and unit-testable in CI.

## 4. Tab management architecture

### 4.1 Tab state machine
```
            create(url, lazy=true)                     activate
  ┌────────► Unloaded ────────────────────────────────────────────┐
  │          (metadata only: url, title, favicon, scroll? no)      ▼
  │                                                          Loading ──► Live (visible | hidden)
  │                                                                       │   ▲
  │                         TrySuspend (renderer frozen, memory kept low) ▼   │ activate
  │                                                                    Suspended
  │   discard (controller destroyed, only metadata + nav history kept)   │
  └──────────────────────────── Discarded ◄──────────────────────────────┘
                                   │ activate → recreate controller → Loading
```
- **Unloaded**: tab restored from session or opened in background with lazy loading — no WebView2 controller exists.
- **Live/hidden**: controller exists, `IsVisible=false`, `MemoryUsageTargetLevel=Low`.
- **Suspended**: `ICoreWebView2_3::TrySuspend` after `performance.sleepAfterMinutes` hidden (D-025) — cheap to
  resume (wakes when shown or before NOVA navigates/scripts it), timers stop, memory partially reclaimed. Refused
  by WebView2 while the page plays audio.
- **Discarded**: controller closed → renderer process memory fully freed; restoring reloads the page.

### 4.2 Data model (Rust)
```rust
struct Tab {
    id: TabId,                 // stable u64, persisted
    workspace_id: WorkspaceId,
    group_id: Option<GroupId>,
    kind: TabKind,             // Normal | Pinned | Essential(future)
    position: OrderKey,        // fractional index string → O(1) reorder, no renumbering
    url: Url, title: String, favicon: Option<FaviconRef>,
    state: TabState,           // Unloaded | Loading | Live | Suspended | Discarded
    last_active: Instant, created_at: Timestamp,
    flags: TabFlags,           // audible, has_beforeunload, pinned_url (home url for pinned)
    opener: Option<TabId>,
}
```
- Ordering with **fractional indexing** (`OrderKey`) so drag & drop writes one row, not N.
- Pinned tab = tab with `kind=Pinned` + a remembered *home URL* (click "reset" returns there), shown separately.
- **Closed-tab stack**: ring buffer (e.g. 50) per window, persisted, storing URL + nav history + workspace + position.

### 4.3 Engine mapping
- `TabManager` (pure) decides *what* should exist; `EngineHost` reconciles *controllers* to match (like a React reconciler).
- Content area layout = a rectangle computed by the UI (sidebar width, top bar height) and sent to Rust;
  Rust calls `SetBounds` on visible controllers. Split view = 2 rectangles.
- Popups (`window.open`) → `NewWindowRequested` → new tab (or popup window for OAuth flows that require `opener`).

### 4.4 Discard policy (Performance Manager)
Candidate for suspend/discard when **all** hold: not visible, idle ≥ user threshold, not pinned (configurable),
not in exception list, not audible/capturing media, no `beforeunload`/form dirty signal *(PoC: detect via
injected script reporting form edits)*, not downloading. Order: LRU. Two stages: suspend after T1, discard after T2
or under memory pressure.

## 5. Workspace system

```
Profile 1 ──< Workspace (name, icon, color, profile_id, last_active_tab, order)
                 ├──< Pinned tabs   (own order)
                 ├──< Tab groups    (name, color, collapsed)
                 └──< Tabs          (own order)
```
- A window shows exactly **one workspace at a time**; switching hides that workspace's live controllers
  (they may be suspended by policy) and shows the target's last active tab.
- Moving a tab between workspaces **of the same profile** = metadata change only (controller survives).
- Moving between workspaces **of different profiles** = the page is reopened in the target profile
  (cookies/logins do not travel) — UI warns the user. This is how we honour "don't mix login data".
- Per-workspace session memory: each workspace persists its tabs independently; "remember session" toggle per workspace.
- Deleting a workspace: confirm dialog; its tabs go to the closed-tab stack (restorable).

## 6. Data storage model

### 6.1 Layout on disk
> Planned layout. Built in Stage 2: `%LOCALAPPDATA%\dev.novabrowser.app\` with `app.db`, `Logs\` and a single
> shared `WebView2\` folder (profiles are WebView2 ProfileNames inside it), see section 0.

```
%LOCALAPPDATA%\NovaBrowser\
  app.db                         # global: profiles registry, window state, app settings
  Profiles\<profile-uuid>\
     nova.db                     # bookmarks, history, workspaces, tabs, sessions, settings, adblock stats, downloads
     vault.db                    # encrypted password vault (separate file → separate backup/permissions)
     favicons.db                 # favicon blobs (deduplicated by hash)
     WebView2\                   # WebView2 user data folder (cookies, cache, extensions) — owned by engine
  AdBlock\lists\*.txt, engine.bin  # shared compiled filter engine (serialized)
  Logs\nova-YYYY-MM-DD.log       # rotated, secrets redacted
```
Splitting `vault.db` from `nova.db` means a corrupted history DB never touches passwords, and the vault file
contains only ciphertext.

### 6.2 SQLite settings
`journal_mode=WAL`, `synchronous=NORMAL`, `foreign_keys=ON`, migrations via embedded SQL files
(`refinery` or hand-rolled versioned migrations), one writer thread per DB + read pool. History search via **FTS5**.

### 6.3 Core tables (nova.db, abbreviated)
| Table | Key columns |
|---|---|
| `workspaces` | id, name, icon, color, profile_id, order_key, last_active_tab_id, remember_session |
| `tabs` | id, workspace_id, group_id, kind, order_key, url, title, favicon_hash, state_hint, nav_history_blob, last_active_at |
| `tab_groups` | id, workspace_id, name, color, collapsed, order_key |
| `closed_tabs` | id, closed_at, payload_json |
| `bookmarks` | id, parent_id, kind(folder/url), title, url, order_key, created_at |
| `history_urls` / `history_visits` | url, title, visit_count, last_visit / url_id, visited_at, transition |
| `history_fts` | FTS5 over title+url |
| `downloads` | id, url, path, state, bytes, total, mime, started_at, finished_at |
| `settings` | key, value_json, schema_version |
| `adblock_daily` | day, blocked (no sites stored, D-021); per-profile `adblock_exceptions` (host, added_at) |
| `extensions` (per profile) | id, dir, name, version, source, update_url, pinned, manifest_json, pending_json, pending_dir (D-022); files in `Extensions/<profile>/<dir>` |
| `permissions` | origin, permission, decision, updated_at |
| `search_engines` | id, name, keyword, url_template, is_default |

Session persistence: `tabs` table *is* the session (written incrementally, debounced 1–2 s),
plus an append-only crash journal so a crash loses at most ~2 s.

## 7. Frontend architecture (Svelte 5 + TypeScript)

- **Svelte 5 (runes)** + Vite + TypeScript strict. No heavy UI framework; own small component library.
- Stores mirror backend state: `tabsStore`, `workspacesStore`, … are fed by Tauri events; they are read-only
  from components — mutations go through a typed `api/` layer that calls Rust commands.
- Typed bindings generated from Rust (`ts-rs`, see section 0) → no drift between Rust and TS types.
- Theming = CSS custom properties (design tokens). Animations: CSS transforms/opacity only, `prefers-reduced-motion`
  honoured, global "disable animations" switch.
- Overlays (command palette, menus) that must appear **above web content**: because content webviews are native
  child windows, HTML in the UI webview cannot draw over them. **Decided in Stage 3 (D-014): page snapshot + hide
  the native view** (see section 0 and `docs/SPIKE-OVERLAYS.md`).
- As built (Stage 3): one `Shell` state class (`src/lib/shell.svelte.ts`) instead of several stores; tabs arrive in
  Stage 4 and will split it. Components in `src/lib/components/`, tokens in `src/lib/theme.css`.

## 8. Repository structure

```
nova-browser/
├─ Cargo.toml                 # workspace
├─ package.json  vite.config.ts  svelte.config.js  tsconfig.json
├─ src/                       # Svelte UI
│  ├─ app.html  main.ts  App.svelte
│  ├─ lib/
│  │  ├─ api/                 # typed wrappers over Tauri commands/events (generated bindings + thin layer)
│  │  ├─ components/          # Button, Icon, Tooltip, ContextMenu …
│  │  ├─ features/            # sidebar/, topbar/, tabs/, workspaces/, palette/, settings/, downloads/, import/, vault/
│  │  ├─ stores/
│  │  ├─ theme/               # tokens, built-in themes, theme schema
│  │  └─ utils/
│  └─ styles/
├─ src-tauri/
│  ├─ Cargo.toml  tauri.conf.json  build.rs
│  ├─ capabilities/           # least-privilege capability files
│  ├─ icons/
│  └─ src/
│     ├─ main.rs  lib.rs
│     ├─ core/                # AppState, orchestration, event bus
│     ├─ commands/            # IPC handlers (thin: validate → call manager)
│     ├─ engine_host/         # glue between nova-engine and Tauri window
│     ├─ extensions/  downloads/  performance/
│     └─ logging.rs
├─ crates/
│  ├─ nova-engine/  nova-tabs/  nova-data/  nova-vault/
│  ├─ nova-adblock/  nova-import/  nova-security/  nova-storage/
├─ migrations/                # SQL migrations (embedded at build)
├─ tests/                     # integration / e2e (WebDriver via tauri-driver) 
├─ benches/                   # memory/startup benchmark harness
├─ poc/                       # Stage 1 throwaway proof-of-concept (kept for reference, not shipped)
├─ docs/                      # ARCHITECTURE, ROADMAP, DECISIONS, TESTING, SECURITY, CHANGELOG
└─ assets/                    # logo, icon sources
```

## 9. Dependency list (planned — versions pinned at Stage 2)

| Purpose | Crate / package | Notes |
|---|---|---|
| Desktop shell | `tauri` 2 (+ `unstable` for multi-webview) | multiwebview API is marked unstable — see DECISIONS D-003 |
| Low-level WebView2 | `webview2-com` | for APIs Tauri doesn't expose (TrySuspend, MemoryUsageTargetLevel, profiles, extensions mgmt, WebResourceRequested) |
| Async | `tokio` | background IO, downloads, list updates |
| DB | `rusqlite` (bundled, FTS5) | sync API on dedicated threads; simpler & faster than sqlx for embedded |
| Serialization | `serde`, `serde_json` | |
| Errors / logs | `thiserror`, `anyhow` (bin only), `tracing`, `tracing-appender` | |
| IPC types | `specta`, `tauri-specta` | generated TS bindings |
| Crypto | `aes-gcm`, `argon2`, `rand`/`getrandom`, `zeroize`, `secrecy` | RustCrypto, audited |
| Windows APIs | `windows` crate (DPAPI `CryptProtectData`, Credential Manager, Windows Hello later) | |
| AdBlock | `adblock` (Brave's adblock-rust, MPL-2.0) | proven, used in Brave |
| Import | `rusqlite` (Chrome/Firefox DBs, copied to temp first), `csv`, `serde_json` | |
| URL | `url`, `publicsuffix`/`psl` | |
| Frontend | `svelte` 5, `vite`, `typescript`, `@tauri-apps/api` | pnpm or npm (decision) |
| Tests | `cargo test`, `insta`, `proptest`, `vitest`, `@playwright/test` or `tauri-driver` | |
| Supply chain | `cargo-deny`, `cargo-audit`, `npm audit` | run in CI |
