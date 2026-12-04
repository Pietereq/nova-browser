# NOVA Browser — Security Model

> Status: Stage 0 draft; the password-vault model (§3) was **accepted by the owner on 2026-12-04 (D-020)**,
> with a recovery key and without Windows Hello / DPAPI unlock in Stage 7.

## 1. Threat model (what we defend against)

| Threat | In scope | Mitigation summary |
|---|---|---|
| Malicious web page | ✅ | Chromium sandbox untouched; content webviews have **no** Tauri IPC; URL scheme policy |
| Malicious/compromised extension | ⚠️ partial | Permission review on install, per-profile isolation, no access to our IPC; an extension with `<all_urls>` can still read pages (same as Chrome) |
| Other user / process on the same PC, offline disk theft | ✅ | Vault encrypted with master-password-derived key; DPAPI binds to Windows user |
| Malware running as the same Windows user | ❌ not fully defendable | Locked vault = ciphertext only; unlocked vault is in memory — no browser can fully defend here. We minimise exposure window (autolock, zeroize) |
| Secrets leaking into logs/crash dumps | ✅ | `secrecy::SecretString`, redacting `Debug`, log scrubbing |
| Supply chain (crates/npm) | ✅ | lockfiles, `cargo-deny`, `cargo-audit`, `npm audit`, minimal deps |
| Tampered updates | ✅ (Stage 14) | Tauri updater signature verification |

## 2. Platform hardening

- **Never** disable Chromium security: no `--disable-web-security`, no `--no-sandbox`, no ignoring cert errors.
- **IPC boundary:** Tauri capabilities grant commands only to the UI webview label (`ui-*`). Content webviews are
  created without IPC; origin check in every command handler as defense in depth.
- **CSP** on UI webview: `default-src 'self'; script-src 'self'; object-src 'none'; frame-src 'none'`.
- **Commands are thin & validated:** every input deserialized into typed structs; URLs parsed with `url` crate;
  IDs checked to exist and belong to the caller's window/profile.
- **URL scheme policy:** allow `http`, `https`, `nova://` (internal pages), `about:blank`, `data:` (non-top-level only),
  `blob:`, `chrome-extension:` (extension pages). `file:` only via explicit user action. `javascript:` from address
  bar blocked. External protocols (`mailto:`, `ms-settings:`, app links) → confirmation dialog showing the target app;
  dangerous ones (`ms-msdt:`, `search-ms:`, `ms-officecmd:`, etc.) blocked by default.
- **Downloads:** Mark-of-the-Web is applied by WebView2; we keep SmartScreen on; dangerous extensions
  (`.exe .msi .bat .cmd .ps1 .vbs .js .scr .lnk .hta` …) require explicit "Keep" confirmation; no auto-open.
- **Permissions:** camera/mic/location/notifications/clipboard via `PermissionRequested` → our prompt, decisions
  stored per origin per profile, revocable in settings.
- **Cookies:** per-profile store; "clear browsing data" (cookies, cache, history, site data) per time range;
  option to block third-party cookies.
- **Telemetry:** none. WebView2 diagnostic data follows Windows settings; we document this. Crash reports only
  local, opt-in to send.
- **Private mode:** a separate in-memory/temporary WebView2 profile (`IsInPrivateModeEnabled`), no history
  writes, temp data dir deleted on close.

## 3. Password vault — cryptographic model (proposal)

### 3.1 Keys
```
master password ──Argon2id(salt, m=64 MiB, t=3, p=4)──► KEK (256-bit, Key-Encryption Key)
                                                          │
random 256-bit VK (Vault Key) ──AES-256-GCM(KEK)──► wrapped_VK   (stored in vault.db header)
                                                          │
each entry: AES-256-GCM(VK, nonce=96-bit random, AAD = entry_id || schema_version) ► ciphertext
```
- **VK** encrypts entries; **KEK** only wraps VK → changing the master password = re-wrap VK (no re-encrypting all entries).
- Argon2id parameters stored in header; benchmarked to ~0.5–1 s on target machine; upgradable on next unlock.
- Every field that is secret (password, notes, TOTP seed) is encrypted; **username and site origin are also
  encrypted** (searchable only when unlocked) — prevents leaking which sites you use. Trade-off: no autofill
  suggestions while locked (we show "unlock to fill").

### 3.2 Windows integration (DPAPI) — "convenience unlock"
- Optional: after a successful master-password unlock, VK can be additionally wrapped with **DPAPI**
  (`CryptProtectData`, current user scope, with app-specific entropy) and stored → allows unlock with
  **Windows Hello** (Stage 7+, via `UserConsentVerifier`) instead of typing the master password.
- DPAPI alone protects against other Windows users and offline disk theft (if Windows account has a password),
  **not** against malware running as you. That's why it's optional and gated by Windows Hello consent.
- Without the convenience option, the master password is the only way in. **No recovery** if forgotten
  (we show this clearly; offer an encrypted backup + printed recovery key option).

### 3.3 Runtime handling
- Decrypted VK lives in a `Zeroizing<[u8;32]>` in Rust only. **Plaintext passwords never enter the UI webview**
  except at the explicit moment of "reveal" or "copy", and are never stored in Svelte stores.
- Autofill: Rust injects the credential directly into the target content webview via a one-shot script on a
  user-initiated fill, after verifying the **top-level origin matches** the stored origin (eTLD+1 + scheme;
  no fill on `http:` for an `https:` entry, no fill in cross-origin iframes by default).
- Autolock: after N minutes idle (default 15), on Windows lock/sleep, on app close. Lock = zeroize VK.
- Clipboard: copied secrets cleared after 30 s (only if clipboard still contains our value);
  excluded from Windows clipboard history (`ExcludeClipboardContentFromMonitorProcessing`).
- Logging: `SecretString` types; `Debug` prints `[REDACTED]`; a test greps logs for known test secrets.
- Brute-force: Argon2id cost + incremental delay after failed attempts.

### 3.4 Backup / export
- Encrypted export: `.novavault` file = header (Argon2 params, salt) + AES-256-GCM blob, using a **separate export
  password** (or the master password). Plain CSV export available but behind a warning + re-auth.

### 3.5 Save prompt
- An injected script in content webviews detects form submissions with password fields and posts
  **only** to a dedicated, narrow `WebMessageReceived` channel (not Tauri IPC) → Rust validates sender origin
  → UI shows "Save password?". The script never receives vault data.
- **As built (Stage 7):** the script runs before page scripts, captures `postMessage` in a closure and deletes
  `chrome.webview`, so pages cannot use or see the channel; only the top frame reports; Rust parses one fixed,
  size-limited format and takes the origin from WebView2. Details and test results: DECISIONS D-020.

## 4. Import security

| Source | Bookmarks | History | Open tabs | Passwords |
|---|---|---|---|---|
| Chrome / Edge / Brave / Opera | `Bookmarks` JSON | `History` SQLite (copied to temp — file is locked while running) | `Sessions/` SNSS files (*best-effort, PoC*) | **CSV export only** |
| Firefox | `places.sqlite` | `places.sqlite` | `sessionstore-backups/recovery.jsonlz4` (lz4) | **CSV export only** |

- We do **not** decrypt other browsers' password stores (Chrome App-Bound Encryption, Edge/Brave DPAPI-AES, Firefox NSS).
- CSV flow: explain risk → user exports from source browser → selects file → we import into vault →
  we offer **to delete the CSV** (normal delete + reminder about Recycle Bin / cloud sync folders); we never copy the CSV elsewhere.
- Source DBs are opened **read-only from a temp copy**, never modified.

## 4a. Ad blocking (D-021)
- Filter lists are untrusted input: downloaded over HTTPS only, size-limited (20 MB), must be UTF-8 list text (HTML
  error pages are refused), parsed by the `adblock` crate. A bad download keeps the previous list.
- Cosmetic rules become CSS only; selectors with `{ } ; < \ @` are dropped so a rule cannot close the style block or
  add at-rules. No scriptlets and no list JavaScript run in pages.
- The top-level document is never blocked, so a broken list cannot make a site unreachable; per-site exceptions
  turn blocking off.
- Privacy: list servers see the IP address once a day. Only daily totals are stored, never URLs or sites (except the
  sites the user chose to exempt, in that profile's database).

## 4b. Extensions (D-022)
- Packages are untrusted input. A CRX3 must carry a valid RSA-SHA256 proof by the key whose SHA-256 is the extension
  id (verified with Windows CNG, no third-party RSA code); a store download must also have the expected id. Size
  limits: 64 MB package, 256 MB unpacked. ZIP entries with absolute paths or `..` are refused; symlinks in folders
  are skipped; `_metadata` is removed.
- Only Manifest V3. Nothing is loaded before the consent screen: the package waits in `Extensions/staging/<uuid>`,
  and declining (or closing the screen) deletes it.
- The consent screen lists permissions in plain Polish, risky ones first, with an extra warning for access to all
  sites. Updates that add permissions are parked until the user accepts them; other updates install automatically
  (once a day, HTTPS update URLs only, the same id and signature checks).
- Extensions are per profile and never run in InPrivate windows. Links opened by popups or background pages become
  normal tabs and go through the usual navigation policy.
- Privacy: the update check sends the store the extension ids and versions (like Chrome). Nothing else is sent.

## 4c. Stage 11 (D-024)
- Reading mode: the extractor's result is untrusted (the page can tamper with it). Only known block kinds and plain
  text are accepted, with size limits (1500 blocks, 20 000 characters each, 400 000 in total); the UI renders text,
  never HTML, and loads no page images.
- Downloads: files are saved by WebView2 with the usual Mark-of-the-Web/SmartScreen handling; "open" only works for
  finished downloads whose file still exists and goes through the Windows shell. Removing an entry never deletes a
  file. Download URLs appear in the per-profile list only (nothing is sent anywhere).
- Profile deletion removes the profile's data from disk (NOVA files and the WebView2 profile). The startup cleanup
  only touches folders named like a profile id that is no longer registered, and does nothing if the registry is
  empty or unreadable.
- The engine's DevTools-protocol call exists for the selftest only (trusted clicks); it is not exposed through IPC.

## 5. Security tests (per stage)
- IPC: content webview attempts to call `__TAURI__`/`invoke` → must fail.
- Scheme policy unit tests (table-driven).
- Vault: known-answer tests, tamper tests (flip a byte → decrypt fails), wrong-password, nonce uniqueness, log scrubbing.
- Autofill origin matching table tests (incl. look-alike / IDN, subdomains, http↔https).
- `cargo audit` / `cargo deny` / `npm audit` clean or each finding documented.
