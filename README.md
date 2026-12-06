# NOVA Browser

A fast, private, fully customizable desktop browser for Windows 11, written in Rust. It uses the Chromium engine that
already ships with Windows (WebView2), with its own window, tabs, workspaces, password vault, ad blocker and
extension support around it.

> **Status:** version 2.3 (stages 1–12d and 15–16 done, see the [roadmap](docs/ROADMAP.md)). Interface language: Polish.

**Download:** [NOVA 2.3 for Windows 11 x64](https://github.com/Pietereq/nova-browser/releases/latest). Run
`NOVA-Browser-2.3.0-setup.exe`. It installs NOVA for your Windows user without administrator rights and adds it to the
Start menu (also "NOVA (tryb awaryjny)", which starts with the default look). Your data is kept in
`%LOCALAPPDATA%\dev.novabrowser.app`, so data from 1.0 is kept. The installer is not code-signed, so Windows
SmartScreen may warn on first start. From 2.2.2 on, new versions install from Settings → Inne → "Zaktualizuj teraz".

**New in 2.3:** the layout "Karty u góry" puts the tabs in a strip across the top as in most browsers; the
background image can be blurred and faded and shown on the new tab page; the new tab page has its own "Dostosuj
stronę" button and cards for search, an analog clock and a timer.

**New in 2.2:** the default look puts everything in one top bar with the address field across the whole width, a
bookmarks bar under it and the tabs in a sidebar that slides out from the left window edge. Settings open as a page.

| Default look with the "⋯" menu | Settings page |
|---|---|
| ![Default look: one top bar, the address field across the width, the menu open](docs/images/default-look-menu.png) | ![Settings as a page with sections on the left](docs/images/settings-page.png) |

![NOVA with the Dostosuj (customize) drawer open](docs/images/customize-drawer.png)

## Highlights

| | |
|---|---|
| **Vertical tabs and workspaces** | Tabs in a resizable sidebar (left or right), groups, pinned tabs, split view, one profile per workspace, session restore and crash recovery. |
| **Everything adjustable** | Six themes in dark and light, any accent colour, your own theme from five colours, Mica / Mica Alt / Acrylic backdrops, layouts, corners, fonts, interface size, which buttons are shown, the new-tab page. Save the whole look to a `.novalook` file. |
| **Light on memory** | At most 4 pages stay loaded (adjustable from 2 to 16), the rest unload and reload when opened; background tabs go to sleep. With 30 tabs NOVA used 1.2–1.6 GB where Chrome used 2.5 GB on the same pages. |
| **Private by default** | No telemetry, no accounts, no cloud. Built-in ad and tracker blocking (EasyList, EasyPrivacy, Polish lists), including video ads on YouTube. Chromium's security features (sandbox, SmartScreen) stay at their defaults. |
| **Password vault** | Encrypted local vault with a master password, auto-lock, generator, autofill and save prompts, CSV import and backups. |
| **Extensions** | Install Chrome Web Store / Edge Add-ons extensions per profile, with signature checks and a permission screen. |
| **Search** | Google, Bing, DuckDuckGo, Brave Search, Startpage, Ecosia, Qwant, Yahoo or your own engine; shortcuts such as `yt koty` or `w Kraków` search a site straight from the address bar. |
| **Extras** | Command palette (Ctrl+K), downloads manager (Ctrl+J), reading mode (F9), DevTools (F12), built-in PDF viewer and Picture-in-Picture, import of bookmarks, history and open tabs from Chrome, Edge, Brave, Opera and Firefox. |

## Make it yours

The brush button in the sidebar opens **Dostosuj**: a side drawer where every change shows up at once in the window
around it.

| Minimal style | Classic layout (address bar on top) |
|---|---|
| ![Minimal style: fewer buttons, sharp corners, dense tabs](docs/images/minimal.png) | ![Classic layout with the address bar on top](docs/images/classic-topbar.png) |
| **Sidebar on the right** | **Light "Papier" theme, round corners, serif font** |
| ![Sidebar on the right](docs/images/sidebar-right.png) | ![Light paper theme with round corners and a serif font](docs/images/paper-round-serif.png) |

- **Browser styles (2.1):** NOVA, Zen, Brave, macOS and Windows 11. One click sets the layout, the sidebar, the window
  buttons, corners and motion together; each part stays editable afterwards. Quick changes such as Minimalny, Wygodny
  and Klasyczny are still there.
- **Hidden sidebar (2.1):** the sidebar slides out above the page when the pointer touches the window edge, as in Zen.
- **Window buttons (2.1):** Windows buttons, or three macOS-style coloured dots on the left.
- **Updates (2.1):** once a day NOVA checks GitHub for a newer release and offers its installer. Settings → Inne.
- **Page frame and motion (2.1):** the space around the page (0–24 px), rounded page corners, smooth or springy
  animations.
- **Colours:** themes Hα, Grafit, Las, Ocean, Papier and Wysoki kontrast, light/dark/system mode, any accent colour
  (text colour picked for contrast), a custom theme with contrast warnings, `.novatheme` files and the colours of
  Chrome Web Store themes.
- **Layout:** vertical or with a top bar, sidebar left or right, caption buttons above the page or in the sidebar,
  collapsible rail, sidebar width.
- **Elements:** corners, interface font, interface size, tab density, active-tab style, close buttons, animation
  speed.
- **Buttons and sections:** show or hide each one. Hidden features stay reachable from Ctrl+K and keyboard shortcuts.
- **New tab:** greeting, clock, bookmark tiles, background (theme, accent gradient or any colour), and cards in your
  order: recently and most visited pages, a note, tasks and a calendar (stored only on your computer).
- **Arrangement (2.0):** drag the sidebar parts into any order, the top bar at the bottom, focus mode (Ctrl+Shift+F),
  automatic collapse in narrow windows.
- **More look (2.0):** any installed font, bold text, shadows, a gradient or your own image behind the bars, light and
  dark at set hours, the accent in the active workspace's colour, your own CSS for the interface.
- **Undo, sections, setups (2.0):** undo/redo every look change, reset one section, search all options, and keep
  several complete looks as named setups. "NOVA (tryb awaryjny)" in the Start menu starts with the default look.
- **Keyboard shortcuts (2.0):** Settings → Skróty klawiszowe moves or turns off 14 shortcuts, with conflict checks.
  The changed keys also work while a web page has focus.

| Zen: the hidden sidebar slid out | macOS style | Brave style |
|---|---|---|
| ![Zen style with the hidden sidebar shown above the page](docs/images/style-zen.png) | ![macOS style with coloured window buttons on the left](docs/images/style-macos.png) | ![Brave style with the address bar on top and the page to the edge](docs/images/style-brave.png) |

| New tab with cards | Shortcut editor |
|---|---|
| ![New tab with tasks, a note, a calendar and visited pages](docs/images/new-tab-cards.png) | ![Shortcut editor in Settings, one shortcut being recorded](docs/images/shortcut-editor.png) |

## Performance

Measured with `scripts/bench.ps1`. Each run opens the same 10 real sites (news, Wikipedia, GitHub, YouTube and
others, cycled for 20 and 30 tabs), waits for them to settle, then reads the private memory of the whole process
tree. Values are medians of 3–5 runs on a Ryzen 7 9800X3D with Windows 11 and WebView2 158, release build.

![Memory chart: NOVA vs Chrome at 5, 10, 20 and 30 tabs](docs/images/memory.svg)

| Tabs | NOVA (default) | NOVA + background sleep | Chrome 158 |
|---:|---:|---:|---:|
| 5 | 490 MB | 489 MB | 553 MB |
| 10 | 1214 MB | 1166 MB | 1247 MB |
| 20 | 1256 MB | 1087 MB | 1897 MB |
| 30 | 1556 MB | 1157 MB | 2531 MB |

- NOVA's own process stays at 24–29 MB; the rest is the Chromium engine.
- Switching to a loaded tab takes about 6 ms, and to an unloaded tab (page reloads) about 100 ms. A new tab opens in
  10–15 ms. Startup takes about 0.5 s to a usable window.
- The background-sleep column is a test setting (5 s). The default is 5 minutes. Full method and caveats:
  [docs/TESTING.md](docs/TESTING.md#stage-12-results-d-025-2026-12-04).

## How it is built

```mermaid
flowchart LR
  subgraph UI["NOVA UI (Svelte 5 + TypeScript)"]
    Shell[Sidebar, address bar, panels, Dostosuj]
  end
  subgraph Core["Rust core (Tauri 2)"]
    Cmd[IPC commands] --> Browser[Tab model and plan<br/>nova-tabs]
    Browser --> Engine[Engine host<br/>nova-engine]
    Cmd --> Data[(Settings, history, bookmarks<br/>nova-data + SQLite)]
    Cmd --> Vault[Password vault<br/>nova-vault]
    Engine --> Block[Ad blocking<br/>nova-adblock]
    Cmd --> Ext[Extensions<br/>nova-extensions]
    Cmd --> Imp[Import<br/>nova-import]
  end
  WV2[["WebView2 (Chromium)<br/>one controller per loaded tab"]]
  Shell <-->|typed IPC, ts-rs bindings| Cmd
  Engine -->|own child windows| WV2
```

- **Own WebView2 controllers.** Each loaded tab is a WebView2 controller in NOVA's own child window. The tab model
  decides which pages are loaded, shown, hidden, asleep or unloaded.
- **Privileged UI kept apart from pages.** The interface is a separate WebView. Pages never get access to it, and
  reading mode passes only plain text.
- **Typed boundary.** Rust types are exported to TypeScript (`ts-rs`). Settings are one validated JSON document,
  updated by merge patches.
- More: [architecture](docs/ARCHITECTURE.md), [security](docs/SECURITY.md), [decisions D-001…D-026](docs/DECISIONS.md),
  [changelog](docs/CHANGELOG.md).

## Testing

`scripts/check.ps1 -SelfTest` is the quality gate for every stage. It runs:

- `cargo fmt`, `clippy -D warnings`, Rust unit tests, `svelte-check`, Vitest;
- a check that the generated bindings are committed;
- an **in-app self-test** (108+ steps) that drives the real window: tabs, workspaces, split view, import, vault,
  ad blocking, extensions, themes, downloads, reading mode, background sleep and customization. It verifies native
  window positions and takes captures of NOVA's own window;
- a crash-recovery test that kills the process and checks the restore.

## Build from source

Requirements: Windows 11, the WebView2 runtime (included in Windows 11), Rust stable (MSVC), Node.js with pnpm.

```powershell
pnpm install
pnpm build
cargo build --release -p nova-browser --features custom-protocol
.\target\release\nova-browser.exe
```

For development: `cargo build -p nova-browser --features custom-protocol` (debug build with the self-test). Run the
full gate with `powershell -File scripts\check.ps1 -SelfTest`.

## Repository layout

```
crates/            Rust libraries: engine, tabs, data, storage, vault, adblock, extensions, import, security
src-tauri/         The application: window, IPC commands, browser logic, self-test, benchmarks
src/               The interface (Svelte 5)
docs/              Architecture, decisions, security, testing, roadmap, changelog
scripts/           Quality gate and benchmarks
bench/             The benchmark URL list
```

## License

[MIT](LICENSE). The ad-blocking filter lists (EasyList, EasyPrivacy, Polish lists) are downloaded at run time and
keep their own licenses.
