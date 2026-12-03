# Stage 1 — Proof of Concept Report (WebView2 via Tauri 2)

Date: 2026-12-03 · Code: `poc/` (throwaway, not production) · Raw results: `poc/results/`

## Environment
| Item | Value |
|---|---|
| OS | Windows 11 Pro 10.0.26200, 16 logical cores |
| WebView2 Runtime | 158.0.4370.45 (Evergreen) |
| Tauri / wry / webview2-com | 2.13.0 / 0.58.2 / 0.39.1 (`unstable` multiwebview) |
| Rust | 1.100.1, **`x86_64-pc-windows-gnu`** toolchain (see Problems) |
| Reference browser | Google Chrome 158.0.8127.107 (Edge is not installed on this machine) |
| Build | debug build (unoptimized) — app-side numbers will improve in release |

## How it was tested
- `nova-poc --fetch-extensions` — downloads 4 CRX files from Google's update service, verifies CRX3 signatures, unpacks.
- `nova-poc --selftest` — fully automated suite (navigation, IPC, profiles, memory, CPU, suspend, interception, extensions). Results: `results/selftest.json`. Run 3 times in total; the final run: **27 PASS / 0 FAIL**.
- `nova-poc --selftest-ext-only` — relaunch with persisted profile; extensions only: **12 PASS / 0 FAIL**.
- `scripts/measure-reference.ps1 -Browser chrome` — same 5 URLs in Chrome with a fresh profile.
- `cargo clippy`: 0 warnings.

## Results

### Navigation, tabs, isolation
| Test | Result |
|---|---|
| Navigate / back / forward / reload | ✅ |
| `window.open` intercepted (`NewWindowRequested`) → opened as our own tab | ✅ |
| **Page in a tab cannot call Rust commands** | ✅ rejected by capability ACL (`allowed on: webviews "ui"`) — but see Security findings |
| Profiles: cookies + localStorage isolated between profiles, shared inside one | ✅ |
| `TrySuspend` on hidden tabs | ✅ 1–25 ms per tab |
| Resume a suspended tab | ✅ instant, page state kept, **no reload** |

### Performance (measured, final run; earlier runs in parentheses)
| Metric | Value |
|---|---|
| Startup: process start → UI webview loaded | **414 ms** (402, 554) |
| App process (Rust/Tauri) private memory | **6–8 MB** in all scenarios |
| Engine, UI only (0 tabs) | 155 MB, 6 processes (163) |
| Engine, 1 tab | 375 MB, 12 processes (374) |
| **5 tabs, total private memory** | **766 MB**, 16 engine processes (779) |
| Chrome 158, same 5 URLs, fresh profile | **580 MB**, 16 processes (single run) |
| 5 tabs, 4 suspended (`TrySuspend` + `MemoryUsageTargetLevel=Low`) | 696 MB (−70 MB, −9 %) |
| 5 tabs, 4 discarded (webviews destroyed) | 455 MB (−311 MB, −41 %) |
| CPU, 10 s idle, 5 tabs | app 0.6 % of one core; engine 2.3 % of one core (= 0.1 % of the whole CPU) |
| New tab (create + load), warm | 580–1790 ms wall, dominated by page load |
| First tab of a new profile (creates environment) | 730 ms wall |
| Tab switch (hide + bounds + show, API time) | median 15.6 ms, max 27 ms — paint time not measured |

**Interpretation:**
- Our Rust side is negligible (≈7 MB). Memory is the engine — same as any Chromium browser.
- We use **≈190 MB more than Chrome** for 5 tabs. Main suspect, visible in the data: the **UI webview runs its own complete set of engine processes** (155 MB, 6 processes with 0 tabs), because the UI and the content profile use different data folders. Sharing one WebView2 environment (Tauri `with_environment`) should remove most of that. *Hypothesis — to verify in Stage 2, no number claimed.*
- **Discarding** is the effective memory lever (−41 %); **suspending** saves little memory but makes tabs freeze (no CPU) and resume instantly. Plan: suspend first, discard later or under memory pressure — confirms ARCHITECTURE §4.4.

### Request interception (basis for our own AdBlock)
| Metric | Value |
|---|---|
| Filter: all resource contexts + all request sources (incl. workers) | ✅ installs |
| Requests seen per load of theverge.com | 601–859 |
| Our handler time per request (incl. URL parse + 10-domain match) | **avg 25–32 µs**, max 0.3–2 ms |
| Page load median with / without blocker (3+3 runs, warm cache) | 1333 / 1401 ms (also 1278 / 1447 in run 2) — difference is within noise |

Conclusion: interception overhead is small enough. The real filter engine (`adblock` crate, EasyList + EasyPrivacy) will cost more per request — to measure in Stage 8.

### Extensions (Manifest V3)
| Extension | Install (store ID kept) | Works on pages | Popup | Notes |
|---|---|---|---|---|
| uBlock Origin Lite 2026.x | ✅ | ✅ blocks 3 of 6 tracker URLs, control profile 0; 8 rulesets incl. EasyList/EasyPrivacy enabled, 202 dynamic rules | ✅ | ad scripts like `gpt.js` are swapped for harmless stubs (counts as "loaded") — expected uBO behaviour |
| Dark Reader 4.9.135 | ✅ | ✅ darkens a light page (9 injected nodes, bg → `rgb(24,26,27)`) | ✅ | skips pages that are already dark (example.com) — its own feature |
| Bitwarden 2026.11.0 | ✅ | content scripts declared; login/autofill flow **not tested** (needs account) | ✅ renders | asks for `sidePanel` — side panel API untested |
| React Developer Tools | ✅ | ✅ hook injected via `chrome.scripting.registerContentScripts` | ✅ | its DevTools panel needs DevTools integration — untested |

Also confirmed:
- **MV3 service workers run** (extension processes present: 3–4).
- **`chrome.tabs.query` sees our tabs** (each WebView of the profile = a tab). Tabs opened by extensions (welcome pages) arrived through `NewWindowRequested` and became our tabs.
- Extensions **survive restart** (profile keeps them).
- Popups work when we open `chrome-extension://<id>/<default_popup>` in our own small webview.

### "Install from store" experiment
| Step | Result |
|---|---|
| Download CRX3 from `clients2.google.com` (same endpoint Chrome uses) | ✅ 4/4 (0.35–3.5 s) |
| Verify CRX3: extension ID = hash of publisher key, RSA signature valid | ✅ 4/4 (2 valid RSA signatures each: publisher + store) |
| Unpack and install | ✅ — **ID matches the store only after we put the publisher key into `manifest.json`** (otherwise Chrome derives the ID from the folder path, breaking extension storage/sync) |
| "Add to Chrome" button on Chrome Web Store inside WebView2 | ❌ no install button found, `chrome.webstorePrivate` = undefined |

So: store pages cannot install by themselves, but **our own "Install in NOVA" button** (shown on a store page, or a pasted store link) works technically. Before shipping this we should check the Chrome Web Store / Edge Add-ons terms.

## Problems and limitations found
1. **Security: Tauri injects `window.__TAURI__` into web pages.** Commands are correctly rejected, but any website can detect the browser is NOVA/Tauri (fingerprinting), and the rejection message even reveals our capability config. Production: disable `withGlobalTauri`, verify `__TAURI_INTERNALS__` is not injected into content webviews (may need a Tauri option/patch or hosting content webviews without Tauri's IPC script). **Must be solved in Stage 2.**
2. **Extension permissions are granted silently.** WebView2 has no permission prompt or per-site host-permission control (unlike Chrome's "on click / on specific sites"). We must show our own permission screen from `manifest.json` before install. Granular runtime host-permission control is not available.
3. **No built-in toolbar / badge / extension icons** — we draw them ourselves (popup hosting proven). Badge text (`chrome.action.setBadgeText`) has no API to read — to investigate.
4. **WebView2 profiles by name** (`ProfileName`, many profiles in one browser process) are not exposed by Tauri (wry supports it internally). The PoC used separate data folders = separate browser processes per profile (costs memory). Options: small Tauri patch/PR, or create those controllers ourselves via `webview2-com`.
5. **Toolchain: Rust is the GNU (MinGW) target.** Linker reports `.rsrc merge failure: multiple non-default manifests` — the Windows app manifest may not be applied (DPI awareness, visual styles). Microsoft's tooling and Tauri's docs target **MSVC**. Recommend switching (requires Visual Studio Build Tools, a few GB).
6. Not yet tested: 10/20/30 tabs (Stage 12), long-session stability of `unstable` multiwebview, multi-monitor/DPI changes, real paint time on tab switch, extension updates, side panel, `chrome.commands` shortcuts, DevTools panels of extensions, overlays drawn above web content.

## Verdict on D-001 (exit criterion)
uBlock Origin Lite ✅ · Dark Reader ✅ · Bitwarden popup ✅ (full flow untested). The criterion is met → **recommendation: stay with WebView2.** CEF comparison is not needed now; the limits above (permissions UI, toolbar, profile names) are solvable on our side.

## Files
- `poc/src/main.rs` — app, tabs, commands · `poc/src/wv2.rs` — direct WebView2 COM (suspend, memory target, extensions, interception)
- `poc/src/mem.rs` — app vs engine memory/CPU sampling · `poc/src/crx.rs` — CRX3 download/verify/unpack · `poc/src/selftest.rs` — test suite
- `poc/capabilities/ui.json` — IPC only for the UI webview · `poc/scripts/measure-reference.ps1` — Chrome/Edge reference
- `poc/results/*.json|log` — raw results
