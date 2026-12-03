# Spike: UI overlays above native content views (Stage 3)

Branch `spike/overlays`. Run: `target\debug\nova-browser.exe --spike-overlays` (debug build with `custom-protocol`).
Output: `test-results/spike-overlays/report.json` and window captures (gitignored).
Machine: Windows 11 Pro 26200, WebView2 158.0.4370.45, scale 100 %, debug build. One page (en.wikipedia.org/wiki/Nova),
content area 1280×560 px. 5 open/close cycles per variant; numbers below are from the final run (run 7).

## Bug found on the way (fixed, affects Stage 2)

The content controller sat **below** the UI webview in the child-window z-order (`WRY_WEBVIEW` above
`Chrome_WidgetWin_0`), so the page was covered by the UI. Engine events, isolation and JS all worked, which is why the
Stage 2 self-test passed. wry raises its own window to `HWND_TOP` asynchronously once after creation.

Fix (`nova-engine`): every content view now lives in **our own child window** (`NovaContentHost`, `WS_CLIPSIBLINGS |
WS_CLIPCHILDREN`) that we raise to the top on creation and on show; the controller fills it. Bounds and visibility move
the host window. New self-test check "content view is above the UI webview" (14/14 pass). The spike verifies the order
survives focus changes, window moves and minimise/restore.

## Variant C: CapturePreview snapshot + hide native view

Flow: `CapturePreview` (JPEG) → data URL event → UI decodes and paints `<img>` with the overlay above it → UI
acknowledges after two animation frames → native view hidden. Close: show native view first, then drop the image.

| Metric | Median (min–max) |
|---|---|
| Capture (engine) | 23.6 ms (21.2–25.5) |
| Image + overlay painted in UI | 38.4 ms (33.8–44.5) |
| Native view hidden (end to end) | 42.3 ms (38.5–50.7) |
| Close | 12.2 ms (10.2–295.2, one outlier) |
| Snapshot size | 112 KB JPEG (1280×560) |
| Extra processes | none |

Window capture confirms the overlay draws over a pixel-identical snapshot (blurred and dimmed by CSS).
Limits: the page under the overlay is frozen (video, animations); it is not interactive while the overlay is open;
protected (DRM) video is expected to capture black (not tested); ~40 ms before the overlay appears.

## Variant B: transparent owned top-level UI window

Overlay window created once (hidden, preloaded): build 72 ms, page loaded 99 ms. Same WebView2 environment.

| Metric | Median (min–max) |
|---|---|
| Overlay painted after show | 22.3 ms (21.4–40.8) |
| Close (hide) | < 1 ms |
| Overlay takes keyboard focus / focus returns to main | yes / yes (5/5) |
| Extra processes | +1 renderer |
| Follows main window move | **no**; needs our code (Moved/Resized/DPI/monitor handling) |

Transparency works (an earlier screen capture showed the main UI through the overlay's scrim). Window-only captures
cannot prove the composite over the page, so this rests on that screen capture plus the shared DWM mechanism.
Limits: second top-level window to keep in sync (move, resize, maximise, snap, DPI, monitors, virtual desktops);
main window shows as inactive while the overlay has focus; extra renderer process and a second IPC-capable UI webview.

## Memory

Total private bytes (app + engine) fluctuated with page activity: 304 MB before, 354 MB after C runs, 385 MB with the
hidden B window, 335 MB after B runs. The only stable difference is B's extra renderer process. No per-variant memory
claim is made beyond that; a proper comparison belongs in the Stage 12 harness.

## Measurement notes

- First runs used screen capture (`CopyFromScreen`), which recorded another application's window when NOVA was covered.
  Those files were deleted; the spike now captures only NOVA's own window (`PrintWindow`, `PW_RENDERFULLCONTENT`).
- "Painted" = UI callback after Svelte flush + two `requestAnimationFrame`s; real photon latency is slightly higher.
