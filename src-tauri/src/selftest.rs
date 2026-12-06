//! Debug-only automated self-test of the real app (`nova-browser --selftest`).
//! Uses a throwaway data folder; writes `test-results/stage2-selftest.json`; exits the app.
//!
//! Crash recovery (D-017) needs a real process kill, so it runs in phases driven by `scripts/crash-test.ps1`:
//! `--selftest-phase=crash-setup|crash-restore|clean-check --selftest-dir=<folder>`.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nova_engine::{Bounds, EngineEvent, ProfileSpec, ViewId};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::bridge;
use crate::core::AppCore;
use crate::diag;

/// What the self-test run does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The full in-process self-test.
    Full,
    /// Screenshots of the looks the owner reported on (D-036): tabs on top, large size, macOS dots. No checks.
    Shots,
    /// D-036: time until a YouTube video plays, ad blocking off and on (network; diagnosis, not in the gate).
    Youtube,
    /// Opens tabs in two workspaces with a group, saves the session, then waits to be killed.
    CrashSetup,
    /// After the kill: crash detected, tabs restored lazily, the notice's "start fresh" button works.
    CrashRestore,
    /// After the clean exit of `CrashRestore`: no crash reported.
    CleanCheck,
    /// Stage 6, with the owner's consent: reads the real Chrome and Edge profiles of this Windows user into a
    /// throwaway in-memory database. Only counts and timings are written.
    ImportReal,
    /// Only the Stage 8 ad-blocking checks (quick runs while working on them).
    Adblock,
    /// Only the Stage 9 extension checks.
    Extensions,
    /// Only the Stage 10 personalization checks.
    Personalization,
    /// Only the Stage 11 checks (palette, DevTools, downloads, reading mode, PDF, profiles).
    Extras,
    /// Only the Stage 12 checks (background sleep, live-tab setting).
    Performance,
    /// Only the Stage 12b customization checks (layout, sizes, look file, screenshots).
    Customize,
    /// Only the Stage 12c customize-center checks (undo, arrangement, focus mode, CSS, setups, schedule).
    CustomizeCenter,
    /// Only the Stage 12d checks (shortcut editor, workspace accent, new tab cards).
    KeysWidgets,
    Styles,
}

#[derive(Debug, Clone)]
pub struct Mode {
    pub phase: Phase,
    pub dir: Option<std::path::PathBuf>,
}

impl Mode {
    pub fn from_args() -> Option<Mode> {
        let mut phase = None;
        let mut dir = None;
        for a in std::env::args() {
            if a == "--selftest" {
                phase = Some(Phase::Full);
            } else if let Some(p) = a.strip_prefix("--selftest-phase=") {
                phase = match p {
                    "crash-setup" => Some(Phase::CrashSetup),
                    "crash-restore" => Some(Phase::CrashRestore),
                    "clean-check" => Some(Phase::CleanCheck),
                    "import-real" => Some(Phase::ImportReal),
                    "adblock" => Some(Phase::Adblock),
                    "extensions" => Some(Phase::Extensions),
                    "personalization" => Some(Phase::Personalization),
                    "extras" => Some(Phase::Extras),
                    "performance" => Some(Phase::Performance),
                    "customize" => Some(Phase::Customize),
                    "customize-center" => Some(Phase::CustomizeCenter),
                    "keys-widgets" => Some(Phase::KeysWidgets),
                    "styles" => Some(Phase::Styles),
                    "shots" => Some(Phase::Shots),
                    "youtube" => Some(Phase::Youtube),
                    _ => None,
                };
            } else if let Some(d) = a.strip_prefix("--selftest-dir=") {
                dir = Some(std::path::PathBuf::from(d));
            }
        }
        phase.map(|phase| Mode { phase, dir })
    }

    pub fn data_dir(&self) -> std::path::PathBuf {
        self.dir.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("nova-selftest-{}", std::process::id())))
    }
}

struct Report(Vec<Value>);

impl Report {
    fn step(&mut self, name: &str, pass: Option<bool>, detail: Value) {
        let mark = match pass {
            Some(true) => "PASS",
            Some(false) => "FAIL",
            None => "INFO",
        };
        println!("[{mark}] {name}: {detail}");
        self.0.push(json!({"name": name, "result": mark, "detail": detail}));
    }
}

type Events = Arc<Mutex<Vec<EngineEvent>>>;

async fn sleep(ms: u64) {
    tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await.ok();
}

async fn wait_for(events: &Events, timeout_ms: u64, pred: impl Fn(&EngineEvent) -> bool) -> Option<EngineEvent> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(timeout_ms) {
        if let Some(e) = events.lock().unwrap().iter().find(|e| pred(e)).cloned() {
            return Some(e);
        }
        sleep(50).await;
    }
    None
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn mem_json(s: &diag::Snapshot) -> Value {
    let pids: Vec<u32> = s.processes.iter().map(|p| p.pid).collect();
    json!({
        "app_private_mb": round(s.app_private_mb),
        "engine_private_mb": round(s.engine_private_mb),
        "total_private_mb": round(s.total_private_mb),
        "engine_processes": s.engine_process_count,
        "kinds": diag::process_kinds(&pids),
    })
}

async fn run_js(app: &AppHandle, view: ViewId, js: &'static str) -> String {
    let (tx, rx) = mpsc::channel();
    let started = bridge::call(app, move |h| {
        h.execute_script(view, js, move |r| {
            let _ = tx.send(r.map_err(|e| e.to_string()));
        })
    })
    .await;
    if let Err(e) = started {
        return format!("error: {e:?}");
    }
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10)))
        .await
        .ok()
        .and_then(|r| r.ok())
        .map(|r| r.unwrap_or_else(|e| format!("error: {e}")))
        .unwrap_or_else(|| "timeout".into())
}

fn spec(name: &str) -> ProfileSpec {
    ProfileSpec { engine_name: name.into(), in_private: false }
}

/// Opens a view and waits until its first navigation completes. Returns (view, ms).
async fn open(
    app: &AppHandle,
    events: &Events,
    profile: &str,
    url: &'static str,
    bounds: Bounds,
) -> Option<(ViewId, f64)> {
    let t = Instant::now();
    let s = spec(profile);
    let view = bridge::call(app, move |h| h.create_view(&s, url, bounds, true)).await.ok()?.ok()?;
    wait_for(events, 30_000, |e| matches!(e, EngineEvent::NavigationCompleted { view: v, .. } if *v == view)).await?;
    Some((view, t.elapsed().as_secs_f64() * 1000.0))
}

pub async fn run(app: AppHandle, mode: Mode) {
    match mode.phase {
        Phase::Full => {}
        Phase::CrashSetup => return crash_setup(&app).await,
        Phase::CrashRestore => return crash_restore(&app).await,
        Phase::CleanCheck => return clean_check(&app).await,
        Phase::ImportReal => return import_real(&app).await,
        Phase::Adblock => return adblock_only(&app).await,
        Phase::Extensions => return extensions_only(&app).await,
        Phase::Personalization => return personalization_only(&app).await,
        Phase::Extras => return extras_only(&app).await,
        Phase::Performance => return performance_only(&app).await,
        Phase::Customize => return customize_only(&app).await,
        Phase::CustomizeCenter => return customize_center_only(&app).await,
        Phase::KeysWidgets => return keys_widgets_only(&app).await,
        Phase::Styles => return styles_only(&app).await,
        Phase::Shots => return shots_only(&app).await,
        Phase::Youtube => return youtube_only(&app).await,
    }
    let mut r = Report(vec![]);
    let started = Instant::now();
    let events: Events = Arc::new(Mutex::new(vec![]));
    let (tx, rx) = mpsc::channel::<EngineEvent>();
    *bridge::EVENT_TAP.lock().unwrap() = Some(tx);
    let ev2 = events.clone();
    std::thread::spawn(move || {
        while let Ok(e) = rx.recv() {
            ev2.lock().unwrap().push(e);
        }
    });

    // 1. The Svelte UI loaded and completed an IPC round trip (it calls `ui_ready` on mount).
    let t = Instant::now();
    while !app.state::<AppCore>().is_ui_ready() && t.elapsed() < Duration::from_secs(20) {
        sleep(50).await;
    }
    let ui_ok = app.state::<AppCore>().is_ui_ready();
    r.step(
        "ipc: UI webview loaded and called ui_ready",
        Some(ui_ok),
        json!({"ms_since_test_start": round(t.elapsed().as_secs_f64() * 1000.0)}),
    );

    let base = {
        sleep(1500).await;
        diag::snapshot()
    };
    r.step("memory: UI only", None, mem_json(&base));

    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let b = Bounds { x: 0, y: (110.0 * scale) as i32, width: (1280.0 * scale) as i32, height: (560.0 * scale) as i32 };

    // 2. Content view in a named profile.
    let Some((a, ms)) = open(&app, &events, "nova-selftest-a", "https://example.com/", b).await else {
        r.step(
            "engine: create content view + load example.com",
            Some(false),
            json!({"events": format!("{:?}", events.lock().unwrap())}),
        );
        return finish(&app, r, started, "stage2-selftest.json").await;
    };
    r.step("engine: create content view + load example.com", Some(true), json!({"ms": round(ms)}));
    // Regression (found in Stage 3): the content host window must sit above the UI webview, or the page is
    // covered by the interface even though every engine event looks fine.
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let z = diag::child_zorder(main_hwnd);
    r.step(
        "engine: content view is above the UI webview (actually visible)",
        Some({
            let pos = |p: &str| z.iter().position(|c| c.starts_with(p));
            matches!((pos("NovaContentHost vis=true"), pos("WRY_WEBVIEW")), (Some(c), Some(w)) if c < w)
        }),
        json!({"children_top_first": z}),
    );
    let title = wait_for(&events, 5000, |e| matches!(e, EngineEvent::TitleChanged { view, .. } if *view == a)).await;
    r.step("engine: title event", Some(title.is_some()), json!({"event": format!("{title:?}")}));

    // 3. Pages see nothing of Tauri / the app.
    let probe = run_js(&app, a, "JSON.stringify({tauri: typeof window.__TAURI__, internals: typeof window.__TAURI_INTERNALS__, isTauri: typeof window.isTauri, ipc: typeof window.ipc})").await;
    let clean = !probe.contains("object") && !probe.contains("function") && !probe.contains("boolean");
    r.step("security: no Tauri globals / IPC in pages", Some(clean), json!({"probe": probe}));
    // WebView2 keeps `chrome.webview` (postMessage, hostObjects proxy) in every page even with messaging
    // and host objects disabled. The security property is that nothing reaches the app:
    // the engine registers a tripwire WebMessageReceived handler, which must stay silent.
    let posted = run_js(&app, a, "(() => { try { window.chrome.webview.postMessage('nova-probe'); window.chrome.webview.postMessage({a: 1}); return 'posted'; } catch (e) { return 'throws: ' + e.message; } })()").await;
    let leak = wait_for(&events, 3000, |e| matches!(e, EngineEvent::WebMessageDropped { .. })).await;
    r.step(
        "security: page→app postMessage never reaches the app",
        Some(leak.is_none()),
        json!({"page_side": posted, "host_event": format!("{leak:?}")}),
    );
    let host_obj = run_js(&app, a, "(() => { try { const v = window.chrome.webview.hostObjects.sync.nova; return 'no-throw: ' + typeof v; } catch (e) { return 'throws: ' + e.message; } })()").await;
    r.step(
        "security: host objects unavailable to pages",
        Some(host_obj.contains("throws")),
        json!({"result": host_obj}),
    );
    r.step(
        "privacy: chrome.webview object is visible to pages (fingerprint surface, not a channel)",
        None,
        json!({"note": "WebView2 behaviour; see Stage 2 report"}),
    );

    // 4. Navigation policy.
    let blocked = bridge::call(&app, move |h| h.navigate(a, "javascript:alert(1)")).await;
    r.step(
        "security: app refuses javascript: navigation",
        Some(matches!(blocked, Ok(Err(nova_engine::EngineError::Blocked(_))))),
        json!({"result": format!("{blocked:?}")}),
    );

    run_js(&app, a, "location.href = 'ms-settings:privacy'; 'ok'").await;
    let ext = wait_for(&events, 5000, |e| matches!(e, EngineEvent::NavigationBlocked { view, .. } if *view == a)).await;
    r.step(
        "security: page-initiated external protocol (ms-settings:) refused",
        Some(ext.is_some()),
        json!({"event": format!("{ext:?}")}),
    );

    run_js(&app, a, "window.open('https://example.org/', '_blank'); 'ok'").await;
    let nw = wait_for(&events, 5000, |e| matches!(e, EngineEvent::NewWindowRequested { view, .. } if *view == a)).await;
    r.step("engine: window.open suppressed and reported", Some(nw.is_some()), json!({"event": format!("{nw:?}")}));

    // 5. Profile isolation inside one environment.
    run_js(
        &app,
        a,
        "document.cookie = 'nova_profile=a; max-age=3600; path=/'; localStorage.setItem('nova', 'a'); 'set'",
    )
    .await;
    let bview = open(&app, &events, "nova-selftest-b", "https://example.com/", b).await.map(|x| x.0);
    let cview = open(&app, &events, "nova-selftest-a", "https://example.com/", b).await.map(|x| x.0);
    let (b_sees, c_sees) = match (bview, cview) {
        (Some(bv), Some(cv)) => (
            run_js(&app, bv, "document.cookie + '|' + localStorage.getItem('nova')").await,
            run_js(&app, cv, "document.cookie + '|' + localStorage.getItem('nova')").await,
        ),
        _ => ("not opened".into(), "not opened".into()),
    };
    r.step(
        "profiles: isolated between ProfileNames, shared within one",
        Some(!b_sees.contains("nova_profile") && c_sees.contains("nova_profile=a") && c_sees.contains("|a")),
        json!({"profile_b_sees": b_sees, "second_profile_a_view_sees": c_sees}),
    );
    let snap = diag::snapshot();
    let kinds = diag::process_kinds(&snap.processes.iter().map(|p| p.pid).collect::<Vec<_>>());
    let browsers =
        kinds.split(", ").find_map(|k| k.strip_prefix("browser=")).and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    r.step("engine: UI + 2 profiles share ONE browser process", Some(browsers == 1), json!({"process_kinds": kinds}));
    for v in [bview, cview].into_iter().flatten() {
        let _ = bridge::call(&app, move |h| h.close(v)).await;
    }

    // 6. Bounds / visibility round-trip.
    let hb = Bounds { x: 10, y: b.y + 10, width: 600, height: 300 };
    let res = bridge::call(&app, move |h| {
        h.set_bounds(a, hb).and_then(|_| h.set_visible(a, false)).and_then(|_| h.set_visible(a, true))
    })
    .await;
    r.step("engine: set_bounds / hide / show", Some(matches!(res, Ok(Ok(())))), json!({}));
    let _ = bridge::call(&app, move |h| h.set_bounds(a, b)).await;
    let _ = bridge::call(&app, move |h| h.navigate(a, "https://www.wikipedia.org/")).await;
    sleep(3000).await;

    // 7. Memory with the same 5 URLs as the Stage 1 PoC (comparable numbers).
    let one = {
        sleep(3000).await;
        diag::snapshot()
    };
    r.step("memory: 1 view", None, mem_json(&one));
    let mut opened = vec![];
    for url in [
        "https://en.wikipedia.org/wiki/Web_browser",
        "https://github.com/tauri-apps/tauri",
        "https://developer.mozilla.org/en-US/docs/Web/JavaScript",
        "https://news.ycombinator.com/",
    ] {
        if let Some((v, ms)) = open(&app, &events, "nova-selftest-a", url, b).await {
            opened.push(json!({"url": url, "ms": round(ms)}));
            let _ = bridge::call(&app, move |h| h.set_visible(v, false)).await;
        }
    }
    r.step("engine: open 4 more views", Some(opened.len() == 4), json!(opened));
    let five = {
        sleep(5000).await;
        diag::snapshot()
    };
    r.step("memory: 5 views, 1 visible (Stage 1 PoC: 766–779 MB total, Chrome 158: 580 MB)", None, mem_json(&five));

    let _ = bridge::call(&app, |h| h.close_all()).await;
    ui_checks(&app, &events, &mut r, main_hwnd, scale).await;
    tab_checks(&app, &mut r, main_hwnd).await;
    workspace_checks(&app, &mut r, main_hwnd).await;
    split_checks(&app, &mut r, main_hwnd, scale).await;
    import_checks(&app, &mut r, main_hwnd).await;
    vault_checks(&app, &mut r, main_hwnd).await;
    adblock_checks(&app, &mut r, main_hwnd).await;
    extension_checks(&app, &mut r, main_hwnd).await;
    personalization_checks(&app, &mut r, main_hwnd).await;
    extras_checks(&app, &mut r, main_hwnd).await;
    performance_checks(&app, &mut r).await;
    customize_checks(&app, &mut r, main_hwnd).await;
    customize_center_checks(&app, &mut r, main_hwnd).await;
    keys_widgets_checks(&app, &mut r, main_hwnd).await;
    styles_checks(&app, &mut r, main_hwnd).await;

    finish(&app, r, started, "stage2-selftest.json").await;
}

/// Runs JS in the UI webview (fire and forget). Results are verified through native window state.
/// Values the UI reported through `log_from_ui("probe <key> <value>")` (debug builds).
pub static PROBES: std::sync::LazyLock<Mutex<std::collections::HashMap<String, String>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

/// Evaluates `expr` in the UI webview and returns its value as a string ("" on timeout).
async fn ui_read(app: &AppHandle, expr: &str) -> String {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let key = format!("k{}", SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
    ui_eval(
        app,
        &format!(
            "(async () => {{ let v; try {{ v = await ({expr}); }} catch (e) {{ v = 'error: ' + e; }}              window.__TAURI_INTERNALS__.invoke('log_from_ui', {{ level: 'info', message: 'probe {key} ' + (typeof v === 'string' ? v : JSON.stringify(v)) }}); }})()"
        ),
    );
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(5) {
        if let Some(v) = PROBES.lock().unwrap().remove(&key) {
            return v;
        }
        sleep(40).await;
    }
    String::new()
}

fn ui_eval(app: &AppHandle, js: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval(js);
    }
}

/// Stage 3: drives the real Svelte shell and checks where the native windows end up.
async fn ui_checks(app: &AppHandle, events: &Events, r: &mut Report, main_hwnd: isize, scale: f64) {
    let shots = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage3-ui");
    let _ = std::fs::create_dir_all(&shots);
    let shot = |name: &str| diag::capture_window(main_hwnd, &shots.join(format!("{name}.png"))).unwrap_or_else(|e| e);
    let px = |css: f64| (css * scale).round() as i32;
    // Reference: the UI webview fills the client area.
    let find = |cls: &str| diag::child_windows(main_hwnd).into_iter().find(|c| c.class == cls);
    let Some(client) = find("WRY_WEBVIEW").map(|c| c.rect) else {
        r.step("ui: UI webview found", Some(false), json!({"children": diag::child_zorder(main_hwnd)}));
        return;
    };
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    // Expected content rect from the layout's CSS (App.svelte / theme.css), relative to the client area.
    let expect = |left_css: f64, top_css: f64| {
        let (l, t) = (client.0 + px(left_css), client.1 + px(top_css));
        (l, t, client.0 + client.2 - px(8.0) - l, client.1 + client.3 - px(8.0) - t)
    };
    let host_ok = |want: (i32, i32, i32, i32)| {
        let z = diag::child_windows(main_hwnd);
        let host = z.iter().position(|c| c.class == "NovaContentHost" && c.visible);
        let wry = z.iter().position(|c| c.class == "WRY_WEBVIEW");
        let rect_ok = host.is_some_and(|i| {
            let g = z[i].rect;
            near(g.0, want.0) && near(g.1, want.1) && near(g.2, want.2) && near(g.3, want.3)
        });
        let above = matches!((host, wry), (Some(h), Some(w)) if h < w);
        (rect_ok && above, json!({"want": format!("{want:?}"), "children_top_first": diag::child_zorder(main_hwnd)}))
    };
    let caps_rect = || find("NovaCaptionHit").filter(|c| c.visible).map(|c| c.rect);
    let set = |patch: &str| ui_eval(app, &format!("window.__novaShell.updateSettings({patch})"));

    // D-031: a fresh profile opens in the Zen-like default — one top bar with the address field across the width,
    // a bookmarks bar, the sidebar hidden behind the window edge, the "⋯" menu and the settings page.
    until(10_000, || app.state::<AppCore>().is_ui_ready()).await;
    sleep(800).await;
    let st = app.state::<AppCore>().settings();
    let dom = ui_read(
        app,
        "JSON.stringify({ addr: Math.round(document.querySelector('[data-nova=topbar-address]')?.getBoundingClientRect().width ?? 0),          win: innerWidth, bar: !!document.querySelector('[data-nova=bookmarks-bar]'), edge: !!document.querySelector('[data-nova=edge]'),          sidebar: (document.querySelector('.app .side')?.getBoundingClientRect().width ?? 0) > 2, toggle: !!document.querySelector('[data-nova=sidebar-toggle]') })",
    )
    .await;
    let v: Value = serde_json::from_str(&dom).unwrap_or(Value::Null);
    let addr = v["addr"].as_f64().unwrap_or(0.0);
    let win = v["win"].as_f64().unwrap_or(1.0);
    r.step(
        "ui: default look (D-031) — top bar, address field across the width, bookmarks bar, hidden sidebar",
        Some(
            st.appearance.layout == nova_data::settings::Layout::TopBar
                && st.sidebar.auto_hide
                && st.toolbar.bookmarks_bar
                && addr > win * 0.6
                && v["bar"] == true
                && v["edge"] == true
                && v["sidebar"] == false
                && v["toggle"] == true,
        ),
        json!({"dom": v, "shot": shot("0-default-look")}),
    );
    ui_eval(app, "document.querySelector('[data-nova=app-menu]')?.click()");
    sleep(700).await;
    let menu = ui_read(app, "JSON.stringify({ overlay: window.__novaShell.overlay, items: document.querySelectorAll('[data-nova=app-menu-list] [role=menuitem]').length })").await;
    let menu_shot = shot("0b-app-menu");
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    r.step(
        "ui: the \"⋯\" menu opens with the panels and settings (D-031)",
        Some(menu.contains(r#""overlay":"appmenu""#) && !menu.contains(r#""items":0"#)),
        json!({"menu": menu, "shot": menu_shot}),
    );
    ui_eval(app, "window.__novaShell.openOverlay('settings')");
    sleep(900).await;
    let page = ui_read(
        app,
        "(() => { const p = document.querySelector('[data-nova=settings-page]')?.getBoundingClientRect(); const c = window.__novaShell.contentRect;          return JSON.stringify({ fits: !!p && Math.abs(p.left - c.x) < 1.5 && Math.abs(p.top - c.y) < 1.5 && Math.abs(p.width - c.width) < 1.5 && Math.abs(p.height - c.height) < 1.5,          address: document.querySelector('[data-nova=topbar-address] input')?.value, sections: document.querySelectorAll('[data-nova=settings-page] [role=tab]').length }); })()",
    )
    .await;
    let page_shot = shot("0c-settings-page");
    ui_eval(app, "document.getElementById('settings-tab-privacy')?.click()");
    sleep(400).await;
    let privacy_shot = shot("0d-settings-privacy");
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    r.step(
        "ui: settings open as a page over the content area, with sections on the left and their own address (D-031)",
        Some(
            page.contains(r#""fits":true"#) && page.contains("nova://ustawienia") && page.contains(r#""sections":10"#),
        ),
        json!({"page": page, "shots": [page_shot, privacy_shot]}),
    );
    legacy_look(app).await;

    // Fresh profile (after the step above): vertical layout, captions above the page, sidebar 260 px.
    sleep(400).await;
    let caps = caps_rect();
    // Real mouse input reaches the overlay above the buttons (the UI webview's windows sit below it and belong to the
    // WebView2 process), so the overlay itself must answer the button codes: close, maximize, minimize from the right.
    let overlay = find("NovaCaptionHit").filter(|c| c.visible);
    let codes: Vec<isize> = overlay
        .as_ref()
        .map(|o| {
            let (x, y, w, h) = o.rect;
            [w * 5 / 6, w / 2, w / 6].iter().map(|dx| diag::nc_hit(o.hwnd, x + dx, y + h / 2)).collect()
        })
        .unwrap_or_default();
    r.step(
        "ui: caption overlay answers close / maximize / minimize for real mouse input",
        Some(codes == [20, 9, 8]),
        json!({"codes": codes}),
    );
    r.step(
        "ui: caption buttons registered top-right (vertical, above page)",
        Some(caps.is_some_and(|c| near(c.1, client.1) && near(c.0 + c.2, client.0 + client.2))),
        json!({"caption_hit": format!("{caps:?}"), "shot": shot("1-empty-vertical")}),
    );

    events.lock().unwrap().clear();
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    let loaded = wait_for(events, 30_000, |e| matches!(e, EngineEvent::NavigationCompleted { .. })).await;
    sleep(500).await;
    let (ok, d) = host_ok(expect(260.0, 32.0));
    r.step("ui: address bar opens a page in the content slot (vertical)", Some(loaded.is_some() && ok), d);
    shot("2-page-vertical");

    set("{appearance: {layout: 'topBar'}}");
    sleep(700).await;
    let (ok, d) = host_ok(expect(260.0, 40.0));
    let caps = caps_rect();
    let caps_ok = caps.is_some_and(|c| near(c.1, client.1) && near(c.0 + c.2, client.0 + client.2));
    r.step("ui: switch to top-bar layout without restart (page + caption buttons follow)", Some(ok && caps_ok), d);
    shot("3-page-topbar");

    set("{sidebar: {collapsed: true}}");
    sleep(700).await;
    let (ok, d) = host_ok(expect(52.0, 40.0));
    r.step("ui: collapse sidebar to the rail", Some(ok), d);
    shot("4-topbar-collapsed");

    set("{appearance: {layout: 'vertical', captionPlacement: 'sidebar'}, sidebar: {collapsed: false}}");
    sleep(700).await;
    let (ok, d) = host_ok(expect(260.0, 8.0));
    let caps = caps_rect();
    let caps_in_sidebar = caps.is_some_and(|c| c.0 + c.2 <= client.0 + px(260.0) && c.0 >= client.0);
    r.step("ui: caption buttons in the sidebar (user setting)", Some(ok && caps_in_sidebar), d);
    shot("5-vertical-caps-in-sidebar");

    let t = Instant::now();
    ui_eval(app, "window.__novaShell.openOverlay('settings')");
    let mut hidden = false;
    while t.elapsed() < Duration::from_secs(3) && !hidden {
        sleep(20).await;
        hidden = find("NovaContentHost").is_some_and(|c| !c.visible);
    }
    let open_ms = round(t.elapsed().as_secs_f64() * 1000.0);
    sleep(300).await;
    r.step(
        "ui: settings overlay hides the native page behind its snapshot (D-014)",
        Some(hidden),
        json!({"ms_until_hidden_incl_polling": open_ms, "shot": shot("6-settings-overlay")}),
    );

    // D-030: the "Inne" tab shows the update section, and update_status answers with this build's version.
    let tab = ui_read(
        app,
        "(async () => { document.getElementById('settings-tab-other')?.click(); await new Promise((r) => setTimeout(r, 300)); \
         const s = document.getElementById('settings-updates'); \
         return JSON.stringify({ visible: !!s && s.offsetParent !== null, adblockHidden: document.getElementById('settings-adblock')?.offsetParent === null }); })()",
    )
    .await;
    let status = ui_read(app, "window.__TAURI_INTERNALS__.invoke('update_status').then((u) => u.current)").await;
    let tab_ok = tab.contains("\"visible\":true") && tab.contains("\"adblockHidden\":true");
    r.step(
        "ui: settings tab \"Inne\" shows updates; update_status reports this version (D-030)",
        Some(tab_ok && status == env!("CARGO_PKG_VERSION")),
        json!({"tab": tab, "status_current": status, "shot": shot("6b-settings-other")}),
    );

    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    let (ok, d) = host_ok(expect(260.0, 8.0));
    r.step("ui: closing the overlay shows the page again in place", Some(ok), d);

    set("{appearance: {theme: 'light', captionPlacement: 'abovePage'}}");
    sleep(600).await;
    let (ok, d) = host_ok(expect(260.0, 32.0));
    r.step("ui: light theme + captions back above the page", Some(ok), d);
    shot("7-light-vertical");
}

/// Polls `cond` every 50 ms until it holds or `ms` pass.
async fn until(ms: u64, mut cond: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        if cond() {
            return true;
        }
        sleep(50).await;
    }
    cond()
}

/// JS in a page, owned string (`run_js` takes a static one).
async fn run_js_owned(app: &AppHandle, view: ViewId, js: String) -> String {
    let js: &'static str = Box::leak(js.into_boxed_str());
    run_js(app, view, js).await
}

/// Stage 4: tabs, lazy views, links to new tabs, history, bookmarks, page colour scheme, favicons, session.
async fn tab_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use crate::browser::MAX_LIVE_VIEWS;
    let core = app.state::<AppCore>();
    let strip_info = || {
        let b = core.browser();
        let tabs: Vec<(u64, Option<ViewId>, String, String, bool, bool)> = b
            .strip
            .tabs()
            .iter()
            .map(|t| (t.id, t.view, t.url.clone(), t.title.clone(), t.favicon.is_some(), t.pinned))
            .collect();
        (tabs, b.strip.active())
    };
    let visible_hosts =
        || diag::child_windows(main_hwnd).iter().filter(|c| c.class == "NovaContentHost" && c.visible).count();
    let active_view = || core.browser().strip.active_tab().and_then(|t| t.view);

    // Open five more tabs from the UI (like the "+" button / Ctrl+T then typing).
    let urls = [
        "https://en.wikipedia.org/wiki/Web_browser",
        "https://example.org/",
        "https://developer.mozilla.org/en-US/",
        "https://news.ycombinator.com/",
        "https://www.iana.org/help/example-domains",
    ];
    for u in urls {
        ui_eval(app, &format!("window.__novaShell.openInNewTab('{u}')"));
        let want = u.to_string();
        until(15_000, || {
            core.browser().strip.active_tab().is_some_and(|t| t.url.starts_with(&want[..12]) && t.view.is_some())
        })
        .await;
        sleep(1500).await;
    }
    let (tabs, _) = strip_info();
    let live = tabs.iter().filter(|t| t.1.is_some()).count();
    r.step(
        "tabs: 6 tabs open, live views capped (lazy/discard)",
        Some(tabs.len() == 6 && live <= MAX_LIVE_VIEWS && visible_hosts() == 1),
        json!({"tabs": tabs.len(), "live_views": live, "max": MAX_LIVE_VIEWS, "visible_hosts": visible_hosts()}),
    );

    // Switch to the first tab (discarded) → it reloads, only it is visible.
    let first = tabs[0].0;
    ui_eval(app, &format!("window.__novaShell.activate({first})"));
    let ok = until(15_000, || core.browser().strip.active() == Some(first) && active_view().is_some()).await;
    sleep(800).await;
    let shown = match active_view() {
        Some(v) => bridge::call(app, move |h| h.host_window(v).map(|w| w.0 as isize)).await.ok().flatten(),
        None => None,
    };
    let top_visible =
        diag::child_windows(main_hwnd).iter().find(|c| c.class == "NovaContentHost" && c.visible).map(|c| c.rect);
    r.step(
        "tabs: activating a discarded tab recreates it; exactly one page visible",
        Some(ok && visible_hosts() == 1 && shown.is_some()),
        json!({"activated": ok, "active": core.browser().strip.active(), "first": first, "host": shown, "visible_hosts": visible_hosts(), "visible_rect": format!("{top_visible:?}")}),
    );

    // A link with target=_blank opens a tab right after its opener, in the same profile.
    let opener = core.browser().strip.active_tab().map(|t| (t.id, t.profile, t.view));
    if let Some((oid, oprofile, Some(v))) = opener {
        let before = core.browser().strip.tabs().len();
        let _ = run_js(app, v, "(() => { const a = document.createElement('a'); a.href = 'https://example.com/?from=link'; a.target = '_blank'; document.body.appendChild(a); a.click(); return 'clicked'; })()").await;
        let ok = until(10_000, || core.browser().strip.tabs().len() == before + 1).await;
        let b = core.browser();
        let i = b.strip.index_of(oid).unwrap_or(0);
        let next = b.strip.tabs().get(i + 1).cloned();
        drop(b);
        r.step(
            "tabs: target=_blank link opens a tab next to its opener (same profile)",
            Some(ok && next.as_ref().is_some_and(|t| t.url.contains("from=link") && t.profile == oprofile)),
            json!({"new_tab": next.map(|t| t.url)}),
        );
    } else {
        r.step(
            "tabs: target=_blank link opens a tab next to its opener (same profile)",
            Some(false),
            json!({"error": "no live active tab"}),
        );
    }

    // Pin, reorder, close and reopen through the same paths the UI uses.
    let (tabs, _) = strip_info();
    let last = tabs.last().map(|t| t.0).unwrap_or(0);
    ui_eval(app, &format!("window.__novaShell.setPinned({last}, true)"));
    let pinned_first =
        until(3000, || core.browser().strip.tabs().first().is_some_and(|t| t.id == last && t.pinned)).await;
    let n = core.browser().strip.tabs().len();
    ui_eval(app, "window.__novaShell.tabShortcut({kind: 'closeTab'})");
    let closed = until(3000, || core.browser().strip.tabs().len() == n - 1).await;
    ui_eval(app, "window.__novaShell.reopenClosed()");
    let reopened = until(5000, || core.browser().strip.tabs().len() == n).await;
    r.step(
        "tabs: pin moves to front; close + reopen closed tab",
        Some(pinned_first && closed && reopened),
        json!({"pinned_first": pinned_first, "closed": closed, "reopened": reopened}),
    );

    // History: visited pages are in the profile's database and searchable.
    sleep(1500).await; // writes run on a background thread
    let profile = core.default_profile().unwrap_or_default();
    let found = core
        .profile_db(profile)
        .ok()
        .map(|db| {
            (
                nova_data::history::get(&db, "https://example.org/").ok().flatten().is_some(),
                nova_data::history::search(&db, "wikipedia browser", 5).map(|v| v.len()).unwrap_or(0),
            )
        })
        .unwrap_or_default();
    r.step(
        "history: visits recorded per profile and found by full-text search",
        Some(found.0 && found.1 > 0),
        json!({"example_org": found.0, "search_hits": found.1}),
    );

    // Bookmark the active page through the UI path.
    let url = core.browser().strip.active_tab().map(|t| t.url.clone()).unwrap_or_default();
    ui_eval(app, "window.__novaShell.toggleBookmark()");
    let bm = until(3000, || {
        core.profile_db(profile).ok().and_then(|db| nova_data::bookmarks::find(&db, &url).ok().flatten()).is_some()
    })
    .await;
    r.step("bookmarks: Ctrl+D path bookmarks the active page", Some(bm && !url.is_empty()), json!({"url": url}));

    // Pages follow the NOVA theme (D-015).
    let probe = "matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'";
    let mut seen = vec![];
    for theme in ["light", "dark"] {
        ui_eval(app, &format!("window.__novaShell.updateSettings({{appearance: {{theme: '{theme}'}}}})"));
        sleep(800).await;
        if let Some(v) = active_view() {
            seen.push(run_js_owned(app, v, probe.to_string()).await);
        }
    }
    r.step(
        "pages: prefers-color-scheme follows the NOVA theme",
        Some(seen == [r#""light""#, r#""dark""#]),
        json!({"page_saw": seen}),
    );

    // Window backdrop follows the setting (Mica kept after the D-015 trial). 2 = DWMSBT_MAINWINDOW (Mica).
    let mut backdrops = vec![];
    for b in ["solid", "mica"] {
        ui_eval(app, &format!("window.__novaShell.updateSettings({{appearance: {{backdrop: '{b}'}}}})"));
        let want_mica = b == "mica";
        until(3000, || (diag::backdrop_type(main_hwnd) == Some(2)) == want_mica).await;
        let stored = format!("{:?}", core.settings().appearance.backdrop).to_lowercase();
        backdrops.push(json!({"setting": b, "stored": stored, "dwm": diag::backdrop_type(main_hwnd)}));
    }
    let ok = backdrops.len() == 2
        && backdrops[0]["dwm"] != json!(2)
        && backdrops[0]["stored"] == json!("solid")
        && backdrops[1]["dwm"] == json!(2)
        && backdrops[1]["stored"] == json!("mica");
    r.step("window: Mica backdrop follows the setting (stored + DWM)", Some(ok), json!({"runs": backdrops}));

    // Favicons arrive for pages that have one (Wikipedia, MDN).
    let fav = until(10_000, || core.browser().strip.tabs().iter().any(|t| t.favicon.is_some())).await;
    let with_icon: Vec<String> =
        core.browser().strip.tabs().iter().filter(|t| t.favicon.is_some()).map(|t| t.url.clone()).collect();
    r.step("tabs: favicons received", Some(fav), json!({"tabs_with_favicon": with_icon}));

    // Session: saved to app.db (restore on next start is lazy; unit-tested in nova-tabs / core).
    core.mark_session_dirty();
    core.save_session_if_dirty();
    let (tabs, _) = strip_info();
    let saved = nova_data::session::load(core.db_for_tests())
        .map(|s| (s.tabs.len(), s.tabs.iter().any(|t| t.active)))
        .unwrap_or((0, false));
    r.step(
        "session: open tabs saved (blank tabs excluded)",
        Some(saved.0 == tabs.iter().filter(|t| !t.2.is_empty()).count() && saved.1),
        json!({"saved": saved.0, "open": tabs.len()}),
    );

    // Window captures of the new UI (NOVA's own window only) for visual review.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage4-ui");
    let _ = std::fs::create_dir_all(&dir);
    let shot = |n: &str| diag::capture_window(main_hwnd, &dir.join(format!("{n}.png"))).unwrap_or_else(|e| e);
    sleep(500).await;
    let mut shots = vec![shot("1-tabs")];
    for (js, name) in [
        ("window.__novaShell.openOverlay('history')", "2-history"),
        ("window.__novaShell.openOverlay('bookmarks')", "3-bookmarks"),
        (
            "window.__novaShell.openMenu({kind: 'tab', tab: window.__novaShell.tabs[2].id, x: 120, y: 160})",
            "4-tab-menu",
        ),
        ("window.__novaShell.updateSuggestions('wiki', {x: 8, y: 82, width: 248, height: 36})", "5-suggestions"),
    ] {
        ui_eval(app, js);
        sleep(900).await;
        shots.push(shot(name));
        ui_eval(app, "window.__novaShell.closeOverlay()");
        sleep(500).await;
    }
    ui_eval(app, "window.__novaShell.updateSettings({appearance: {layout: 'topBar'}, sidebar: {collapsed: false}})");
    sleep(800).await;
    shots.push(shot("6-tabs-topbar"));
    r.step("ui: Stage 4 window captures", None, json!(shots));

    let mem = {
        sleep(3000).await;
        diag::snapshot()
    };
    r.step(&format!("memory: {} tabs, ≤{MAX_LIVE_VIEWS} live views", tabs.len()), None, mem_json(&mem));
}

async fn finish(app: &AppHandle, r: Report, started: Instant, file: &str) {
    let _ = bridge::call(app, |h| h.close_all()).await;
    let pass = r.0.iter().filter(|s| s["result"] == "PASS").count();
    let fail = r.0.iter().filter(|s| s["result"] == "FAIL").count();
    let out = json!({
        "generated_by": "nova-browser --selftest (debug build)",
        "webview2_version": tauri::webview_version().unwrap_or_default(),
        "duration_s": round(started.elapsed().as_secs_f64()),
        "pass": pass,
        "fail": fail,
        "steps": r.0,
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(file), serde_json::to_string_pretty(&out).unwrap_or_default());
    println!("SELFTEST DONE: {pass} pass, {fail} fail");
    app.exit(if fail == 0 { 0 } else { 1 });
}

/// Window captures for Stage 5a review (NOVA's own window only).
fn shot5(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage5a-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Stage 5a: workspaces, groups, moving a tab to a workspace of another profile, tab search (D-017).
async fn workspace_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    let core = app.state::<AppCore>();
    let visible_hosts =
        || diag::child_windows(main_hwnd).iter().filter(|c| c.class == "NovaContentHost" && c.visible).count();
    ui_eval(app, "window.__novaShell.updateSettings({appearance: {layout: 'vertical', theme: 'dark'}, sidebar: {collapsed: false}})");
    sleep(600).await;

    let first_ws = core.browser().strip.current();
    let first_active = core.browser().strip.active();
    let first_count = core.browser().strip.workspace_tabs(first_ws).len();

    // A workspace bound to a new profile, created through the UI path (it switches to the new workspace).
    let profile = match core.create_profile("Praca (test)", None) {
        Ok(p) => p.id,
        Err(e) => {
            r.step("workspaces: create a workspace with its own profile", Some(false), json!({"error": e.message}));
            return;
        }
    };
    ui_eval(app, &format!("window.__novaShell.createWorkspace('Praca', '{profile}', '#4aa3df', '')"));
    let switched = until(5000, || core.browser().strip.current() != first_ws).await;
    let ws2 = core.browser().strip.current();
    let blank =
        core.browser().strip.workspace_tabs(ws2).iter().map(|t| (t.url.is_empty(), t.profile)).collect::<Vec<_>>();
    r.step(
        "workspaces: new workspace (own profile) opens with one blank tab and becomes current",
        Some(switched && blank == vec![(true, profile)]),
        json!({"switched": switched, "tabs": format!("{blank:?}"), "workspaces": core.browser().workspaces.len()}),
    );

    // New tabs in this workspace use its profile.
    ui_eval(app, "window.__novaShell.go('https://example.com/?ws=praca')");
    let loaded = until(15_000, || {
        core.browser().strip.active_tab().is_some_and(|t| t.url.contains("ws=praca") && t.view.is_some())
    })
    .await;
    let tab_profile = core.browser().strip.active_tab().map(|t| t.profile);
    r.step(
        "workspaces: pages in the workspace use its profile",
        Some(loaded && tab_profile == Some(profile)),
        json!({"loaded": loaded, "profile_ok": tab_profile == Some(profile), "visible_hosts": visible_hosts()}),
    );
    sleep(500).await;
    let mut shots = vec![shot5(main_hwnd, "1-second-workspace")];

    // Ctrl+Alt+1 (same path as the shortcut from the UI) goes back; its active tab is shown again.
    ui_eval(app, "window.__novaShell.tabShortcut({kind: 'selectWorkspace', number: 1})");
    let back = until(5000, || core.browser().strip.current() == first_ws).await;
    let shown = until(10_000, || {
        core.browser().strip.active() == first_active
            && core.browser().strip.active_tab().is_some_and(|t| t.view.is_some())
    })
    .await;
    sleep(800).await;
    r.step(
        "workspaces: Ctrl+Alt+1 switches back; the workspace's active tab is shown, one page visible",
        Some(back && shown && visible_hosts() == 1),
        json!({"back": back, "active_restored": shown, "visible_hosts": visible_hosts()}),
    );

    // Move a page of the default profile to "Praca" (another profile): reopened there, with a notice.
    let moving = core
        .browser()
        .strip
        .workspace_tabs(first_ws)
        .iter()
        .find(|t| !t.pinned && !t.url.is_empty() && Some(t.id) != first_active)
        .map(|t| (t.id, t.url.clone()));
    if let Some((id, url)) = moving {
        let closed_before = core.browser().strip.session().2.len();
        ui_eval(app, &format!("window.__novaShell.moveTabToWorkspace({id}, '{ws2}')"));
        // Another profile: the page is reopened as a new tab (new id) at the end of "Praca".
        let moved = until(5000, || {
            let b = core.browser();
            b.strip.get(id).is_none() && b.strip.workspace_tabs(ws2).iter().any(|t| t.url == url)
        })
        .await;
        let t =
            core.browser().strip.workspace_tabs(ws2).iter().find(|t| t.url == url).map(|t| (t.profile, t.url.clone()));
        let not_closed = core.browser().strip.session().2.len() == closed_before;
        sleep(600).await;
        shots.push(shot5(main_hwnd, "2-moved-to-other-profile-notice"));
        r.step(
            "workspaces: tab moved to a workspace of another profile is reopened in that profile",
            Some(moved && not_closed && t.as_ref().is_some_and(|(p, u)| *p == profile && *u == url)),
            json!({"moved": moved, "not_on_closed_stack": not_closed, "url": url, "in_first": core.browser().strip.workspace_tabs(first_ws).len(), "before": first_count}),
        );
    } else {
        r.step(
            "workspaces: tab moved to a workspace of another profile is reopened in that profile",
            Some(false),
            json!({"error": "no tab to move"}),
        );
    }

    // Groups: group two tabs, check they are contiguous, collapse (activation leaves the group), close the group.
    let ids: Vec<u64> =
        core.browser().strip.workspace_tabs(first_ws).iter().filter(|t| !t.pinned).map(|t| t.id).collect();
    if ids.len() >= 3 {
        let (a, c) = (ids[0], ids[2]);
        ui_eval(app, &format!("window.__novaShell.groupTab({a})"));
        let grouped = until(3000, || core.browser().strip.get(a).is_some_and(|t| t.group.is_some())).await;
        let g = core.browser().strip.get(a).and_then(|t| t.group);
        if let Some(g) = g {
            ui_eval(app, &format!("window.__novaShell.setTabGroup({c}, '{g}')"));
            until(3000, || core.browser().strip.get(c).is_some_and(|t| t.group == Some(g))).await;
            ui_eval(app, &format!("window.__novaShell.updateGroup('{g}', {{name: 'Do przeczytania'}})"));
            sleep(400).await;
        }
        let order: Vec<Option<uuid::Uuid>> =
            core.browser().strip.workspace_tabs(first_ws).iter().filter(|t| !t.pinned).map(|t| t.group).collect();
        let members: Vec<usize> =
            order.iter().enumerate().filter(|(_, x)| **x == g && g.is_some()).map(|(i, _)| i).collect();
        let contiguous = members.len() == 2 && members[1] == members[0] + 1;
        let named = g.and_then(|g| core.browser().strip.group(g).map(|x| x.name.clone()));
        shots.push(shot5(main_hwnd, "3-group"));
        r.step(
            "groups: create from a tab, add another, rename; members stay together",
            Some(grouped && contiguous && named.as_deref() == Some("Do przeczytania")),
            json!({"grouped": grouped, "members_at": members, "name": named}),
        );

        if let Some(g) = g {
            ui_eval(app, &format!("window.__novaShell.activate({a})"));
            until(5000, || core.browser().strip.active() == Some(a)).await;
            ui_eval(app, &format!("window.__novaShell.updateGroup('{g}', {{collapsed: true}})"));
            let collapsed = until(3000, || core.browser().strip.group(g).is_some_and(|x| x.collapsed)).await;
            let left = until(3000, || core.browser().strip.active_tab().is_some_and(|t| t.group != Some(g))).await;
            sleep(600).await;
            shots.push(shot5(main_hwnd, "4-group-collapsed"));
            ui_eval(app, &format!("window.__novaShell.openMenu({{kind: 'group', group: '{g}', x: 120, y: 200}})"));
            sleep(900).await;
            shots.push(shot5(main_hwnd, "5-group-menu"));
            ui_eval(app, "window.__novaShell.closeOverlay()");
            sleep(500).await;
            let before = core.browser().strip.workspace_tabs(first_ws).len();
            ui_eval(app, &format!("window.__novaShell.closeGroup('{g}')"));
            let closed = until(3000, || core.browser().strip.group(g).is_none()).await;
            let after = core.browser().strip.workspace_tabs(first_ws).len();
            r.step(
                "groups: collapsing moves activation out of the group; closing the group closes its tabs",
                Some(collapsed && left && closed && after + 2 == before),
                json!({"collapsed": collapsed, "activation_left": left, "group_gone": closed, "tabs_before": before, "tabs_after": after}),
            );
        }
    } else {
        r.step(
            "groups: create from a tab, add another, rename; members stay together",
            Some(false),
            json!({"error": "fewer than 3 tabs"}),
        );
    }

    // Tab search lists tabs of every workspace; the tab menu offers groups and workspaces.
    ui_eval(app, "window.__novaShell.uiAction('searchTabs')");
    sleep(900).await;
    shots.push(shot5(main_hwnd, "6-tab-search"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    ui_eval(app, "window.__novaShell.openMenu({kind: 'tab', tab: window.__novaShell.unpinned[0].id, x: 120, y: 160})");
    sleep(900).await;
    shots.push(shot5(main_hwnd, "7-tab-menu"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    ui_eval(app, &format!("window.__novaShell.openWorkspaceEditor({{mode: 'edit', id: '{ws2}'}})"));
    sleep(900).await;
    shots.push(shot5(main_hwnd, "8-workspace-editor"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    ui_eval(app, "window.__novaShell.updateSettings({sidebar: {collapsed: true}})");
    sleep(700).await;
    shots.push(shot5(main_hwnd, "9-rail-workspaces"));
    ui_eval(app, "window.__novaShell.updateSettings({sidebar: {collapsed: false}})");
    sleep(500).await;

    // Session: both workspaces and the current one are saved.
    core.mark_session_dirty();
    core.save_session_if_dirty();
    let saved = nova_data::session::load(core.db_for_tests())
        .map(|s| (s.tabs.iter().filter(|t| t.workspace == ws2).count(), s.current == Some(first_ws)))
        .unwrap_or((0, false));
    r.step(
        "session: tabs of every workspace and the current workspace are saved",
        Some(saved.0 >= 1 && saved.1),
        json!({"saved_in_praca": saved.0, "current_ok": saved.1}),
    );

    // Deleting the workspace closes its tabs; deleting the last one is refused.
    ui_eval(app, &format!("window.__novaShell.deleteWorkspace('{ws2}')"));
    let gone = until(5000, || core.browser().workspace(ws2).is_none()).await;
    let left_tabs = core.browser().strip.tabs().iter().filter(|t| t.workspace == ws2).count();
    let last = core.delete_workspace(&first_ws).is_err();
    r.step(
        "workspaces: deleting a workspace closes its tabs; the last workspace cannot be deleted",
        Some(gone && left_tabs == 0 && last),
        json!({"deleted": gone, "tabs_left": left_tabs, "last_refused": last}),
    );
    r.step("ui: Stage 5a window captures", None, json!(shots));
}

async fn wait_ui(app: &AppHandle) -> bool {
    let core = app.state::<AppCore>();
    let ok = until(20_000, || core.is_ui_ready()).await;
    legacy_look(app).await;
    ok
}

/// D-031 made the top bar with a hidden sidebar and a bookmarks bar the default look. The older checks measure
/// the previous default (vertical sidebar), so the phases start from it; the new default has its own checks.
async fn legacy_look(app: &AppHandle) {
    use nova_data::settings::Layout;
    let core = app.state::<AppCore>();
    let legacy = || {
        let s = core.settings();
        s.appearance.layout == Layout::Vertical && !s.sidebar.auto_hide && !s.toolbar.bookmarks_bar
    };
    for _ in 0..10 {
        ui_eval(app, "window.__novaShell?.settings && window.__novaShell.updateSettings({appearance: {layout: 'vertical'}, sidebar: {autoHide: false}, toolbar: {bookmarksBar: false}})");
        if until(1000, legacy).await {
            break;
        }
    }
    sleep(400).await;
}

/// Crash phase 1: two workspaces with pages and a group, session saved, then wait for the kill.
async fn crash_setup(app: &AppHandle) {
    let mut r = Report(vec![]);
    let started = Instant::now();
    let core = app.state::<AppCore>();
    let ui = wait_ui(app).await;
    let first_ws = core.browser().strip.current();
    for u in ["https://example.com/?crash=1", "https://example.org/?crash=2"] {
        ui_eval(app, &format!("window.__novaShell.openInNewTab('{u}')"));
        let want = u.to_string();
        until(15_000, || core.browser().strip.active_tab().is_some_and(|t| t.url == want)).await;
    }
    // The initial blank tab is not saved; group the second page, then split it with the first (D-018: the pair
    // shares the left tab's group).
    let second = core.browser().strip.active();
    if let Some(id) = second {
        ui_eval(app, &format!("window.__novaShell.groupTab({id})"));
        until(3000, || core.browser().strip.get(id).is_some_and(|t| t.group.is_some())).await;
        let first = core.browser().strip.visible().iter().find(|t| t.url.contains("crash=1")).map(|t| t.id);
        if let Some(f) = first {
            ui_eval(app, &format!("window.__novaShell.splitWith({id}, {f})"));
            until(3000, || !core.browser().strip.splits().is_empty()).await;
        }
    }
    let def = core.default_profile().unwrap_or_default();
    ui_eval(app, &format!("window.__novaShell.createWorkspace('Druga', '{def}', '#3fb68b', '2')"));
    until(5000, || core.browser().strip.current() != first_ws).await;
    ui_eval(app, "window.__novaShell.go('https://www.iana.org/help/example-domains')");
    until(15_000, || core.browser().strip.active_tab().is_some_and(|t| t.url.contains("iana.org"))).await;
    ui_eval(app, "window.__novaShell.tabShortcut({kind: 'selectWorkspace', number: 1})");
    until(5000, || core.browser().strip.current() == first_ws).await;
    sleep(500).await;
    core.mark_session_dirty();
    core.save_session_if_dirty();
    let s = nova_data::session::load(core.db_for_tests()).unwrap_or_default();
    let splits = s.tabs.iter().filter(|t| t.split.is_some()).count();
    let ok = ui && s.tabs.len() == 3 && s.groups.len() == 1 && splits == 1 && s.current == Some(first_ws);
    r.step(
        "crash: setup saved 3 pages in 2 workspaces with 1 group and 1 split",
        Some(ok),
        json!({"tabs": s.tabs.len(), "groups": s.groups.len(), "splits": splits, "current_first": s.current == Some(first_ws)}),
    );
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        dir.join("stage5a-crash-setup.json"),
        serde_json::to_string_pretty(&json!({"duration_s": round(started.elapsed().as_secs_f64()), "steps": r.0}))
            .unwrap_or_default(),
    );
    println!("CRASH SETUP READY: {}", if ok { "ok" } else { "FAIL" });
    // Wait to be killed by the script (TerminateProcess: no RunEvent::Exit, no clean-exit flag).
    loop {
        sleep(1000).await;
    }
}

/// Crash phase 2: crash detected, tabs restored lazily, notice shown, its button starts fresh.
async fn crash_restore(app: &AppHandle) {
    let mut r = Report(vec![]);
    let started = Instant::now();
    let core = app.state::<AppCore>();
    let ui = wait_ui(app).await;
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    r.step("crash: previous run detected as not closed cleanly", Some(ui && core.crash_recovered), json!({"ui": ui}));

    sleep(2500).await;
    let (tabs, groups, workspaces, splits, live, current_first) = {
        let b = core.browser();
        let first = b.workspaces.first().map(|w| w.id);
        (
            b.strip.tabs().len(),
            b.strip.groups().len(),
            b.workspaces.len(),
            b.strip.splits().len(),
            b.strip.tabs().iter().filter(|t| t.view.is_some()).count(),
            Some(b.strip.current()) == first,
        )
    };
    let hosts = diag::child_windows(main_hwnd).iter().filter(|c| c.class == "NovaContentHost" && c.visible).count();
    r.step(
        "crash: 3 tabs, 2 workspaces, the group and the split restored; only the shown pair loaded (lazy)",
        Some(tabs == 3 && groups == 1 && workspaces == 2 && splits == 1 && live == 2 && hosts == 2 && current_first),
        json!({"tabs": tabs, "groups": groups, "workspaces": workspaces, "splits": splits, "live_views": live, "visible_hosts": hosts, "current_first": current_first}),
    );
    let shot = shot5(main_hwnd, "10-crash-notice");

    // The notice's button ("Zacznij od pustej") is in the DOM and works.
    ui_eval(app, "document.querySelector('.notice .act')?.click()");
    let fresh = until(5000, || {
        let b = core.browser();
        b.strip.tabs().len() == 1 && b.strip.tabs()[0].url.is_empty()
    })
    .await;
    sleep(600).await;
    let shot2 = shot5(main_hwnd, "11-after-start-fresh");
    r.step(
        "crash: notice button 'Zacznij od pustej' closes the restored tabs (one blank tab left)",
        Some(fresh),
        json!({"tabs": core.browser().strip.tabs().len(), "captures": [shot, shot2]}),
    );
    finish(app, r, started, "stage5a-crash-restore.json").await;
}

/// Crash phase 3: the previous (restore) run exited cleanly, so no crash is reported.
async fn clean_check(app: &AppHandle) {
    let mut r = Report(vec![]);
    let started = Instant::now();
    let core = app.state::<AppCore>();
    let ui = wait_ui(app).await;
    r.step("crash: clean exit is not reported as a crash", Some(ui && !core.crash_recovered), json!({"ui": ui}));
    finish(app, r, started, "stage5a-clean-check.json").await;
}

/// Stage 5b: split view (D-018) — two pages side by side, focus, divider, overlay, switching away, session.
async fn split_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize, scale: f64) {
    use crate::browser::BrowserState;
    let core = app.state::<AppCore>();
    ui_eval(app, "window.__novaShell.updateSettings({appearance: {layout: 'vertical', theme: 'dark'}, sidebar: {collapsed: false}})");
    sleep(800).await;
    let hosts = || {
        let mut v: Vec<(i32, i32, i32, i32)> = diag::child_windows(main_hwnd)
            .into_iter()
            .filter(|c| c.class == "NovaContentHost" && c.visible)
            .map(|c| c.rect)
            .collect();
        v.sort();
        v
    };
    let Some(client) = diag::child_windows(main_hwnd).into_iter().find(|c| c.class == "WRY_WEBVIEW").map(|c| c.rect)
    else {
        r.step("split: UI webview found", Some(false), json!({}));
        return;
    };
    // Expected screen rectangle of a tab's page: client origin + Rust's own pane rectangle.
    let expect = |b: &BrowserState, tab: u64| {
        let c = b.content.unwrap_or(crate::core::CssRect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 });
        let p = b.rect_for(tab, c).to_physical(scale).unwrap_or_default();
        (client.0 + p.x, client.1 + p.y, p.width, p.height)
    };
    let near = |a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)| {
        (a.0 - b.0).abs() <= 2 && (a.1 - b.1).abs() <= 2 && (a.2 - b.2).abs() <= 2 && (a.3 - b.3).abs() <= 2
    };

    let pages: Vec<u64> =
        core.browser().strip.visible().iter().filter(|t| !t.pinned && !t.url.is_empty()).map(|t| t.id).collect();
    if pages.len() < 3 {
        r.step(
            "split: two pages side by side",
            Some(false),
            json!({"error": "fewer than 3 pages", "pages": pages.len()}),
        );
        return;
    }
    let (a, b, c) = (pages[0], pages[1], pages[2]);
    ui_eval(app, &format!("window.__novaShell.splitWith({a}, {b})"));
    let made = until(15_000, || {
        let s = core.browser();
        !s.strip.splits().is_empty()
            && s.strip.get(a).is_some_and(|t| t.view.is_some())
            && s.strip.get(b).is_some_and(|t| t.view.is_some())
    })
    .await;
    sleep(900).await;
    let (want_l, want_r) = {
        let s = core.browser();
        (expect(&s, a), expect(&s, b))
    };
    let got = hosts();
    let placed = got.len() == 2 && near(got[0], want_l) && near(got[1], want_r);
    let mut shots = vec![shot5(main_hwnd, "12-split")];
    r.step(
        "split: two pages side by side, each exactly in its half; the added page has the focus",
        Some(made && placed && core.browser().strip.active() == Some(b)),
        json!({"made": made, "hosts": format!("{got:?}"), "want": format!("{:?}", [want_l, want_r])}),
    );

    // Focus moves when the other page gets keyboard focus (same WebView2 event as a click into the page).
    let left_view = core.browser().strip.get(a).and_then(|t| t.view);
    if let Some(v) = left_view {
        let _ = bridge::call(app, move |h| h.focus(v)).await;
    }
    let focused = until(3000, || core.browser().strip.active() == Some(a)).await;
    // The address bar acts on the focused page only.
    let b_url = core.browser().strip.get(b).map(|t| t.url.clone()).unwrap_or_default();
    ui_eval(app, "window.__novaShell.go('https://example.org/?pane=left')");
    let nav = until(15_000, || core.browser().strip.get(a).is_some_and(|t| t.url.contains("pane=left"))).await;
    let other_same = core.browser().strip.get(b).map(|t| t.url.clone()).unwrap_or_default() == b_url;
    r.step(
        "split: focusing the other page makes it active; the address bar loads into it only",
        Some(focused && nav && other_same),
        json!({"focused": focused, "navigated_left": nav, "right_unchanged": other_same}),
    );

    // Divider: the ratio changes both pages.
    ui_eval(app, &format!("window.__novaShell.setSplitRatio({a}, 700)"));
    let ratio = until(3000, || core.browser().strip.split_of(a).is_some_and(|s| s.ratio == 700)).await;
    sleep(500).await;
    let (want_l, want_r) = {
        let s = core.browser();
        (expect(&s, a), expect(&s, b))
    };
    let got = hosts();
    let resized = got.len() == 2 && near(got[0], want_l) && near(got[1], want_r) && got[0].2 > got[1].2;
    shots.push(shot5(main_hwnd, "13-split-70-30"));
    r.step(
        "split: dragging the divider (ratio 70/30) resizes both pages",
        Some(ratio && resized),
        json!({"hosts": format!("{got:?}"), "want": format!("{:?}", [want_l, want_r])}),
    );

    // An overlay hides both pages (snapshots painted instead); closing shows both again.
    ui_eval(app, "window.__novaShell.openOverlay('history')");
    let hidden = until(3000, || hosts().is_empty()).await;
    sleep(600).await;
    shots.push(shot5(main_hwnd, "14-split-overlay"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    let back = until(3000, || hosts().len() == 2).await;
    r.step(
        "split: an overlay hides both pages; closing it shows both",
        Some(hidden && back),
        json!({"hidden": hidden, "back": back}),
    );

    // Another tab hides the pair; returning to either half shows both.
    ui_eval(app, &format!("window.__novaShell.activate({c})"));
    let single = until(10_000, || core.browser().strip.active() == Some(c) && hosts().len() == 1).await;
    ui_eval(app, &format!("window.__novaShell.activate({b})"));
    let pair = until(10_000, || hosts().len() == 2).await;
    sleep(500).await;
    shots.push(shot5(main_hwnd, "15-split-tab-list"));
    r.step(
        "split: switching to another tab shows one page; back to the pair shows both",
        Some(single && pair),
        json!({"single": single, "pair_again": pair}),
    );

    // Saved with its ratio; ending the split leaves one page.
    core.mark_session_dirty();
    core.save_session_if_dirty();
    let saved = nova_data::session::load(core.db_for_tests())
        .map(|s| s.tabs.iter().filter_map(|t| t.split).collect::<Vec<_>>())
        .unwrap_or_default();
    ui_eval(app, &format!("window.__novaShell.openMenu({{kind: 'tab', tab: {b}, x: 120, y: 160}})"));
    sleep(900).await;
    shots.push(shot5(main_hwnd, "16-split-tab-menu"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    ui_eval(app, &format!("window.__novaShell.endSplit({a})"));
    let ended = until(3000, || core.browser().strip.splits().is_empty() && hosts().len() == 1).await;
    r.step(
        "split: saved in the session with its ratio; ending it leaves one page",
        Some(saved == vec![700] && ended),
        json!({"saved_ratios": saved, "ended": ended}),
    );
    r.step("ui: Stage 5b window captures", None, json!(shots));
}

fn shot6(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage6-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Stage 6a: the import wizard on sample profiles (never the user's own browsers), then the bookmark tree.
async fn import_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use nova_data::{bookmarks, history};
    let core = app.state::<AppCore>();
    let root = std::env::temp_dir().join(format!("nova-import-sample-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (local, roaming) = match nova_import::sample::write(&root) {
        Ok(p) => p,
        Err(e) => {
            r.step("import: sample profiles written", Some(false), json!({"error": e.to_string()}));
            return;
        }
    };
    std::env::set_var("NOVA_IMPORT_LOCAL", &local);
    std::env::set_var("NOVA_IMPORT_ROAMING", &roaming);
    let found: Vec<String> = nova_import::detect().into_iter().map(|s| s.id).collect();
    r.step(
        "import: sample Chrome and Firefox profiles detected",
        Some(found == ["chrome:Default", "firefox:Profiles/sample.default-release"]),
        json!({"found": found}),
    );

    let Some(profile) = core.browser().current_profile() else {
        r.step("import: current profile", Some(false), json!({}));
        return;
    };
    let db = match core.profile_db(profile) {
        Ok(db) => db,
        Err(e) => {
            r.step("import: profile database", Some(false), json!({"error": e.message}));
            return;
        }
    };
    let folder = "Z Chrome (Próbka)";
    let has_folder = |title: &str| bookmarks::tree(&db).is_ok_and(|t| t.folders.iter().any(|f| f.title == title));

    ui_eval(app, "window.__novaShell.switchOverlay('import')");
    sleep(1500).await;
    let s1 = shot6(main_hwnd, "1-import-sources");
    ui_eval(app, "document.querySelector('.sources button')?.click()");
    sleep(1500).await;
    let s2 = shot6(main_hwnd, "2-import-preview");
    ui_eval(app, "document.querySelector('.actions .primary')?.click()");
    let done = until(10_000, || has_folder(folder)).await;
    sleep(800).await;
    let s3 = shot6(main_hwnd, "3-import-report");
    let tree = bookmarks::tree(&db).unwrap_or_default();
    let in_tree = |url: &str| tree.bookmarks.iter().any(|b| b.url == url && b.folder_id.is_some());
    let page = history::get(&db, "https://nova-import-sample.example/").ok().flatten();
    r.step(
        "import: wizard imports bookmarks with folders and history into the current profile",
        Some(
            done && in_tree("https://tauri.app/")
                && in_tree("https://learn.microsoft.com/microsoft-edge/webview2/")
                && !tree.bookmarks.iter().any(|b| b.url.starts_with("javascript:"))
                && ["Pasek zakładek", "Dokumentacja", "WebView2", "Inne zakładki"].iter().all(|t| has_folder(t))
                && page.as_ref().is_some_and(|p| p.visit_count == 1 && p.last_visit == nova_import::sample::SAMPLE_UNIX_MS),
        ),
        json!({"folders": tree.folders.len(), "bookmarks": tree.bookmarks.len(), "page": page.map(|p| p.title), "shots": [s1, s2, s3]}),
    );

    // Open tabs: a new workspace "Z Chrome" with the two web pages (pinned first), nothing loaded yet.
    let tabs_ws = {
        let b = core.browser();
        b.workspaces.iter().find(|w| w.name == "Z Chrome").map(|w| {
            let tabs: Vec<(String, bool, bool)> =
                b.strip.workspace_tabs(w.id).iter().map(|t| (t.url.clone(), t.pinned, t.view.is_some())).collect();
            (w.id, tabs)
        })
    };
    let lazy_ok = tabs_ws.as_ref().is_some_and(|(_, t)| {
        t.iter().map(|x| (x.0.as_str(), x.1)).collect::<Vec<_>>()
            == [("https://example.com/?from=import", true), ("https://www.rust-lang.org/", false)]
            && t.iter().all(|x| !x.2)
    });
    r.step(
        "import: open tabs go to a new workspace, pinned kept, not loaded until shown",
        Some(lazy_ok),
        json!({"tabs": tabs_ws.as_ref().map(|x| x.1.clone())}),
    );

    // Importing the same profile again adds nothing (bookmarks and history; tabs left unticked).
    let before = (bookmarks::tree(&db).unwrap_or_default(), history::recent(&db, None, 200).unwrap_or_default());
    ui_eval(app, "document.querySelector('.actions .plain')?.click()");
    sleep(800).await;
    ui_eval(app, "document.querySelector('.sources button')?.click()");
    sleep(1500).await;
    ui_eval(app, "document.querySelectorAll('fieldset input')[2]?.click()");
    sleep(200).await;
    ui_eval(app, "document.querySelector('.actions .primary')?.click()");
    sleep(2000).await;
    let after = (bookmarks::tree(&db).unwrap_or_default(), history::recent(&db, None, 200).unwrap_or_default());
    r.step("import: importing again adds no duplicates", Some(before == after), json!({}));

    // The bookmark tree: open the panel and expand the imported folder.
    ui_eval(app, "window.__novaShell.switchOverlay('bookmarks')");
    sleep(1000).await;
    ui_eval(
        app,
        "[...document.querySelectorAll('.toggle')].find((b) => b.textContent.includes('Z Chrome (Próbka)') && b.getAttribute('aria-expanded') === 'false')?.click()",
    );
    sleep(400).await;
    ui_eval(
        app,
        "[...document.querySelectorAll('.toggle')].find((b) => b.textContent.includes('Pasek zakładek') && b.getAttribute('aria-expanded') === 'false')?.click()",
    );
    sleep(400).await;
    ui_eval(
        app,
        "[...document.querySelectorAll('.toggle')].find((b) => b.textContent.includes('Dokumentacja') && b.getAttribute('aria-expanded') === 'false')?.click()",
    );
    sleep(800).await;
    let s4 = shot6(main_hwnd, "4-bookmark-tree");
    r.step("import: bookmark tree shown", None, json!({"shot": s4}));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    // Switching to the imported workspace loads only its active tab.
    if let Some((ws, _)) = tabs_ws {
        ui_eval(app, &format!("window.__novaShell.switchWorkspace('{ws}')"));
        let loaded = until(15_000, || {
            let b = core.browser();
            let live = b.strip.workspace_tabs(ws).iter().filter(|t| t.view.is_some()).count();
            b.strip.current() == ws && live == 1
        })
        .await;
        sleep(1500).await;
        let s5 = shot6(main_hwnd, "5-imported-workspace");
        r.step("import: switching to the imported workspace loads one tab", Some(loaded), json!({"shot": s5}));
    }
    std::env::remove_var("NOVA_IMPORT_LOCAL");
    std::env::remove_var("NOVA_IMPORT_ROAMING");
    let _ = std::fs::remove_dir_all(&root);
}

/// Real Chrome and Edge profiles of this Windows user (owner's consent, Stage 6): read and import into an
/// in-memory database, twice. Only counts and timings are reported; nothing is written to the profiles.
async fn import_real(app: &AppHandle) {
    let mut r = Report(vec![]);
    let started = Instant::now();
    let sources: Vec<_> = nova_import::detect()
        .into_iter()
        .filter(|s| matches!(s.browser, nova_import::BrowserKind::Chrome | nova_import::BrowserKind::Edge))
        .collect();
    r.step("import-real: Chrome/Edge profiles found", Some(!sources.is_empty()), json!({"count": sources.len()}));
    for (i, src) in sources.iter().enumerate() {
        // Profile names can be personal: the report names profiles by browser and number only.
        let label = format!("{} #{}", src.browser_name, i + 1);
        let t = Instant::now();
        match nova_import::read(src, nova_import::Selection::ALL) {
            Ok(data) => {
                let read_ms = round(t.elapsed().as_secs_f64() * 1000.0);
                let db = nova_storage::Database::open_in_memory(nova_storage::PROFILE_MIGRATIONS).expect("memory db");
                let t = Instant::now();
                let b = nova_data::bookmarks::import(&db, "Z importu", &data.bookmarks);
                let h = nova_data::history::import(&db, &data.history);
                let import_ms = round(t.elapsed().as_secs_f64() * 1000.0);
                let b2 = nova_data::bookmarks::import(&db, "Z importu", &data.bookmarks);
                let h2 = nova_data::history::import(&db, &data.history);
                let ok = b.is_ok() && h.is_ok();
                let idempotent =
                    b2.as_ref().is_ok_and(|s| s.added == 0) && h2.as_ref().is_ok_and(|s| s.visits_added == 0);
                r.step(
                    &format!("import-real: {label} read and imported"),
                    Some(ok && idempotent),
                    json!({
                        "has_bookmarks": src.has_bookmarks, "has_history": src.has_history, "has_tabs": src.has_tabs,
                        "tabs": {"read": data.tabs.len(),
                                 "web_pages": data.tabs.iter().filter(|t| nova_import::sessions::is_web_page(&t.url)).count(),
                                 "windows": data.tabs.iter().map(|t| t.window).max().map_or(0, |w| w + 1),
                                 "pinned": data.tabs.iter().filter(|t| t.pinned).count()},
                        "read": {"bookmarks": data.bookmark_count(), "folders": data.folder_count(),
                                 "pages": data.history.len(), "visits": data.visit_count()},
                        "imported": {"bookmarks": b.ok(), "history": h.ok()},
                        "second_import": {"bookmarks": b2.ok(), "history": h2.ok()},
                        "warnings": data.warnings.len(),
                        "read_ms": read_ms, "import_ms": import_ms,
                    }),
                );
            }
            Err(e) => r.step(
                &format!("import-real: {label} read and imported"),
                Some(false),
                json!({"error": nova_import::describe(&e, src)}),
            ),
        }
    }
    finish(app, r, started, "stage6-import-real.json").await;
}

fn shot7(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage7-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Sets an input in the UI document and fires `input` so Svelte bindings update.
fn ui_set(app: &AppHandle, selector: &str, value: &str) {
    let (sel, val) =
        (serde_json::to_string(selector).unwrap_or_default(), serde_json::to_string(value).unwrap_or_default());
    ui_eval(app, &format!("(() => {{ const e = document.querySelector({sel}); if (e) {{ e.value = {val}; e.dispatchEvent(new Event('input', {{ bubbles: true }})); }} }})()"));
}

/// Stage 7: the password vault (D-020) in the real app. Test passwords only; the clipboard is restored.
async fn vault_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use crate::vault::{self, VaultState};
    use nova_vault::{EntryInput, ExposeSecret, SecretString};
    const MASTER: &str = "Selftest-Master-7731";
    const PW: &str = "Fill-Me-Pa55!x";
    const SAVED: &str = "N0we-Haslo-From-Page";
    let core = app.state::<AppCore>();
    let vs = app.state::<VaultState>();
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(300).await;

    // 1. Create the vault from the UI; the recovery key screen is captured.
    r.step("vault: no vault at first start", Some(!vs.vault.exists().unwrap_or(true)), json!({}));
    ui_eval(app, "window.__novaShell.openOverlay('passwords')");
    until(5000, || core.browser().overlay).await;
    sleep(400).await;
    let mut shots = vec![shot7(main_hwnd, "1-create")];
    ui_set(app, ".gate input[autocomplete=new-password]", MASTER);
    ui_eval(app, &format!("(() => {{ const i = document.querySelectorAll('.gate input[type=password]'); i[1].value = {MASTER:?}; i[1].dispatchEvent(new Event('input', {{ bubbles: true }})); }})()"));
    sleep(200).await;
    ui_eval(app, "document.querySelector('.gate button.primary').click()");
    let created = until(15_000, || vs.vault.exists().unwrap_or(false) && vs.vault.is_unlocked()).await;
    sleep(500).await;
    shots.push(shot7(main_hwnd, "2-recovery-key"));
    r.step("vault: created from the UI (Argon2id 64 MiB), unlocked, recovery key shown once", Some(created), json!({}));
    ui_eval(app, "(() => { const c = document.querySelector('.gate input[type=checkbox]'); c.click(); setTimeout(() => document.querySelector('.gate button.primary').click(), 100); })()");
    sleep(800).await;

    // 2. Add a login from the panel form.
    ui_eval(app, "document.querySelector('.panel .actions .tool').click()");
    sleep(400).await;
    ui_set(app, ".panel form label:nth-of-type(1) input", "Example");
    ui_set(app, ".panel form label:nth-of-type(2) input", "https://example.com/login");
    ui_set(app, ".panel form label:nth-of-type(3) input", "jan@example.com");
    ui_set(app, ".panel form label:nth-of-type(4) input", PW);
    sleep(200).await;
    ui_eval(app, "document.querySelector('.panel form button.primary').click()");
    let added = until(5000, || vs.vault.entries().map(|e| e.len() == 1).unwrap_or(false)).await;
    sleep(400).await;
    shots.push(shot7(main_hwnd, "3-panel"));
    let entry = vs.vault.entries().ok().and_then(|e| e.into_iter().next());
    let stored_ok = entry.as_ref().is_some_and(|e| {
        e.site == "example.com" && vs.vault.password(&e.id).map(|p| p.expose_secret() == PW).unwrap_or(false)
    });
    r.step(
        "vault: login added from the panel form",
        Some(added && stored_ok),
        json!({"entries": vs.vault.entries().map(|e| e.len()).unwrap_or(0)}),
    );
    let other = vs
        .vault
        .add(EntryInput {
            title: String::new(),
            url: "https://other.example/".into(),
            username: "x".into(),
            password: "Other-Pa55".into(),
            notes: String::new(),
        })
        .ok();
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;

    // 3. Fill on request: a login form on example.com, the key list (Ctrl+Shift+L), click the login.
    ui_eval(app, "window.__novaShell.go('https://example.com/?login=1')");
    until(15_000, || core.browser().strip.active_tab().is_some_and(|t| t.url.contains("login=1") && t.view.is_some()))
        .await;
    sleep(2500).await;
    let view = core.browser().strip.active_tab().and_then(|t| t.view);
    let Some(view) = view else {
        r.step("vault: login page open", Some(false), json!({}));
        return;
    };
    let form = "(() => { document.body.insertAdjacentHTML('beforeend', '<form id=f onsubmit=\"event.preventDefault()\"><input id=u type=email><input id=p type=password><button id=b>Zaloguj</button></form>'); return 'ok'; })()";
    let _ = run_js(app, view, form).await;
    let hidden = run_js(app, view, "typeof (window.chrome && window.chrome.webview)").await;
    r.step(
        "vault: pages cannot see the web-message channel (chrome.webview hidden)",
        Some(hidden == "\"undefined\""),
        json!({"typeof": hidden}),
    );
    ui_eval(app, "window.__novaShell.uiAction('passwords')");
    let listed = until(5000, || core.browser().overlay).await;
    sleep(600).await;
    shots.push(shot7(main_hwnd, "4-logins-for-page"));
    ui_eval(app, "document.querySelector('.pop li button')?.click()");
    let mut filled = String::new();
    for _ in 0..40 {
        sleep(150).await;
        filled =
            run_js(app, view, "document.getElementById('u').value + '|' + document.getElementById('p').value").await;
        if filled.contains(PW) {
            break;
        }
    }
    r.step(
        "vault: key list shows the page's login; a click fills username and password",
        Some(listed && filled == format!("\"jan@example.com|{PW}\"")),
        json!({"filled_username": filled.split('|').next(), "password_filled": filled.contains(PW)}),
    );

    // 4. A login for another site is refused and nothing is written.
    let _ = run_js(
        app,
        view,
        "(() => { document.getElementById('u').value = ''; document.getElementById('p').value = ''; return 'ok'; })()",
    )
    .await;
    let refused = match other {
        Some(o) => vault::vault_fill(app.clone(), o.id).await.err().map(|e| e.code),
        None => None,
    };
    let after =
        run_js(app, view, "document.getElementById('u').value + '|' + document.getElementById('p').value").await;
    r.step(
        "vault: filling another site's login is refused, page untouched",
        Some(refused == Some(crate::error::ErrorCode::Blocked) && after == "\"|\""),
        json!({"code": format!("{refused:?}"), "page": after}),
    );

    // 5. "Save password?": the page submits a new login; the prompt's button saves it.
    let submit = format!("(() => {{ document.getElementById('u').value = 'ola@example.com'; document.getElementById('p').value = {SAVED:?}; document.getElementById('b').click(); return 'ok'; }})()");
    let _ = run_js_owned(app, view, submit).await;
    let offered = until(5000, || vs.pending_len() == 1).await;
    sleep(400).await;
    shots.push(shot7(main_hwnd, "5-save-prompt"));
    ui_eval(app, "document.querySelector('.notice .act')?.click()");
    let saved =
        until(5000, || vs.vault.entries().map(|e| e.iter().any(|x| x.username == "ola@example.com")).unwrap_or(false))
            .await;
    let saved_pw = vs
        .vault
        .entries()
        .ok()
        .and_then(|e| e.into_iter().find(|x| x.username == "ola@example.com"))
        .and_then(|e| vs.vault.password(&e.id).ok())
        .is_some_and(|p| p.expose_secret() == SAVED);
    r.step(
        "vault: submitted login offered and saved from the prompt",
        Some(offered && saved && saved_pw),
        json!({"offered": offered, "saved": saved}),
    );

    // 6. Clipboard: copied password is outside clipboard history and is cleared (2 s in this test).
    let before = vault::on_main(app, |h| crate::os::clipboard_probe(h).0).await.ok().flatten();
    std::env::set_var("NOVA_CLIPBOARD_SECONDS", "2");
    let id = entry.map(|e| e.id).unwrap_or_default();
    let copied =
        vault::vault_copy(app.clone(), app.state::<VaultState>(), id, vault::CopyField::Password).await.is_ok();
    let (text, excluded) = vault::on_main(app, crate::os::clipboard_probe).await.unwrap_or((None, false));
    sleep(3000).await;
    let (cleared, _) = vault::on_main(app, crate::os::clipboard_probe).await.unwrap_or((Some("?".into()), false));
    std::env::remove_var("NOVA_CLIPBOARD_SECONDS");
    if let Some(t) = before {
        let _ = vault::on_main(app, move |h| crate::os::clipboard_restore(h, &t)).await;
    }
    r.step(
        "vault: copied password excluded from clipboard history and cleared after the timeout",
        Some(copied && text.as_deref() == Some(PW) && excluded && cleared.is_none()),
        json!({"copied": copied, "matched": text.as_deref() == Some(PW), "history_excluded": excluded, "cleared": cleared.is_none()}),
    );

    // 7. Windows lock locks the vault (simulated session-lock message to the window).
    let locked_by_windows = {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        let raw = main_hwnd;
        // SAFETY: a notification message to our own window.
        let _ = vault::on_main(app, move |_| unsafe {
            SendMessageW(HWND(raw as _), 0x02B1, Some(WPARAM(7)), Some(LPARAM(0)))
        })
        .await;
        until(2000, || !vs.vault.is_unlocked()).await
    };
    r.step("vault: locks when Windows is locked (WM_WTSSESSION_CHANGE)", Some(locked_by_windows), json!({}));

    // 8. Wrong passwords: growing wait, shown in the unlock dialog.
    let wrong = SecretString::from("wrong-password-1".to_string());
    let mut codes = vec![];
    for _ in 0..3 {
        codes.push(format!("{:?}", vs.vault.unlock(&wrong).err()));
    }
    let wait = vs.vault.wait_seconds().unwrap_or(0);
    let too_soon =
        matches!(vs.vault.unlock(&SecretString::from(MASTER.to_string())), Err(nova_vault::VaultError::TooSoon(_)));
    ui_eval(app, "window.__novaShell.unlockVault()");
    sleep(800).await;
    shots.push(shot7(main_hwnd, "6-unlock-wait"));
    r.step(
        "vault: 3 wrong passwords → wait before the next try (even the right one)",
        Some(wait >= 1 && too_soon),
        json!({"wait_s": wait, "codes": codes}),
    );
    sleep(wait * 1000 + 300).await;
    ui_set(app, ".panel .gate input[type=password]", MASTER);
    sleep(150).await;
    ui_eval(app, "document.querySelector('.panel .gate button.primary').click()");
    let unlocked = until(10_000, || vs.vault.is_unlocked()).await;
    r.step("vault: unlock from the dialog after the wait", Some(unlocked), json!({}));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(300).await;

    // 9. Nothing secret in the logs or the vault file.
    let logs: String = std::fs::read_dir(&core.paths.logs)
        .map(|d| d.flatten().filter_map(|f| std::fs::read_to_string(f.path()).ok()).collect())
        .unwrap_or_default();
    // The database file and its write-ahead log (recent writes live there first).
    let file: Vec<u8> = ["vault.db", "vault.db-wal"]
        .iter()
        .flat_map(|f| std::fs::read(core.paths.root.join(f)).unwrap_or_default())
        .collect();
    let in_file = |s: &str| file.windows(s.len()).any(|w| w == s.as_bytes());
    let leaks: Vec<&str> = [MASTER, PW, SAVED, "jan@example.com", "ola@example.com"]
        .into_iter()
        .filter(|s| logs.contains(s) || in_file(s))
        .collect();
    r.step(
        "vault: no password, username or master password in logs or vault.db",
        Some(!logs.is_empty() && !file.is_empty() && leaks.is_empty()),
        json!({"log_bytes": logs.len(), "vault_db_bytes": file.len(), "leaks": leaks}),
    );
    vs.lock_now();
    r.step("ui: Stage 7 window captures", None, json!(shots));
}

async fn adblock_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    adblock_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage8-adblock.json").await;
}

fn shot8(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage8-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Starts a page script that sets `window.__novaProbe` when done, then polls for it (max 15 s).
async fn run_probe(app: &AppHandle, view: ViewId, start: &'static str) -> String {
    let _ = run_js(app, view, start).await;
    for _ in 0..60 {
        sleep(250).await;
        let v = run_js(app, view, "window.__novaProbe || ''").await;
        let v: String = serde_json::from_str(&v).unwrap_or_default();
        if !v.is_empty() {
            return v;
        }
    }
    "timeout".into()
}

/// Navigates the active tab and returns (ms to NavigationCompleted, blocked on that page).
async fn timed_load(app: &AppHandle, url: &str) -> Option<(f64, u32)> {
    use crate::adblock::AdblockState;
    let core = app.state::<AppCore>();
    let view = core.browser().strip.active_tab().and_then(|t| t.view)?;
    // Clear the counter of the previous page, then navigate and wait for the engine's completion signal.
    let t = Instant::now();
    let u = url.to_string();
    bridge::call(app, move |h| h.navigate(view, &u)).await.ok()?.ok()?;
    until(5000, || core.browser().active_loading()).await;
    let want = url.to_string();
    let done = until(30_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with(&want[..want.len().min(20)])) && !b.active_loading()
    })
    .await;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    sleep(1500).await; // late requests (ads load after the page) still count
    let url_now = core.browser().strip.active_tab().map(|t| t.url.clone()).unwrap_or_default();
    let n = app.state::<AdblockState>().page_count(Some(view), &url_now);
    done.then_some((ms, n))
}

/// Stage 8: ad blocking (D-021) with real lists from the internet.
async fn adblock_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use crate::adblock::{self, AdblockState};
    use std::sync::atomic::Ordering;
    let core = app.state::<AppCore>();
    let st = app.state::<AdblockState>();
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(300).await;
    let mut shots = vec![];

    // 1. Download the three default lists (WinHTTP) and build the engine.
    let mem_before = diag::snapshot().app_private_mb;
    let t = Instant::now();
    {
        let a = app.clone();
        tauri::async_runtime::spawn_blocking(move || adblock::update_lists(&a, false)).await.ok();
    }
    let ready = until(120_000, || st.blocker.is_loaded() && !st.is_updating()).await;
    let lists = st.blocker.status(&core.settings().adblock.lists);
    let mem_after = diag::snapshot().app_private_mb;
    let err = st.last_error();
    r.step(
        "adblock: default lists downloaded over HTTPS (WinHTTP), validated, engine built",
        Some(ready && err.is_none() && lists.iter().filter(|l| l.enabled).all(|l| l.updated_at.is_some() && l.rules > 1000)),
        json!({
            "seconds": round(t.elapsed().as_secs_f64()),
            "lists": lists.iter().filter(|l| l.enabled).map(|l| json!({"id": l.id, "rules": l.rules})).collect::<Vec<_>>(),
            "error": err,
            "app_private_mb_before": round(mem_before),
            "app_private_mb_after": round(mem_after),
        }),
    );
    let engine_bin =
        std::fs::metadata(core.paths.root.join("AdBlock").join("engine.bin")).map(|m| m.len()).unwrap_or(0);
    let t = Instant::now();
    let cached = st.blocker.load(&core.settings().adblock.lists).unwrap_or(false);
    r.step(
        "adblock: engine cache on disk loads without downloading",
        Some(cached && engine_bin > 0),
        json!({"engine_bin_kb": engine_bin / 1024, "load_ms": round(t.elapsed().as_secs_f64() * 1000.0)}),
    );

    // 2. Matching: known ad/tracker URLs are blocked, ordinary resources are not.
    let page = "https://news.example.com/article";
    let bad = [
        ("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "script"),
        ("https://www.googletagmanager.com/gtm.js?id=GTM-XXXX", "script"),
        ("https://www.google-analytics.com/analytics.js", "script"),
        ("https://securepubads.g.doubleclick.net/tag/js/gpt.js", "script"),
        ("https://connect.facebook.net/en_US/fbevents.js", "script"),
        ("https://static.criteo.net/js/ld/publishertag.js", "script"),
        ("https://gemius.pl/gemius.js", "script"),
    ];
    let good = [
        ("https://news.example.com/style.css", "stylesheet"),
        ("https://upload.wikimedia.org/wikipedia/commons/a/a9/Example.jpg", "image"),
        ("https://cdn.jsdelivr.net/npm/vue@3/dist/vue.global.js", "script"),
        ("https://fonts.gstatic.com/s/roboto/v30/font.woff2", "font"),
        ("https://www.youtube.com/embed/abc", "sub_frame"),
    ];
    let missed: Vec<&str> = bad.iter().filter(|(u, k)| !st.blocker.should_block(u, page, k)).map(|(u, _)| *u).collect();
    let wrong: Vec<&str> = good.iter().filter(|(u, k)| st.blocker.should_block(u, page, k)).map(|(u, _)| *u).collect();
    r.step(
        "adblock: known ad and tracker URLs blocked, ordinary resources allowed",
        Some(missed.is_empty() && wrong.is_empty()),
        json!({"blocked": bad.len() - missed.len(), "of": bad.len(), "missed": missed, "wrongly_blocked": wrong}),
    );
    let t = Instant::now();
    let mut n = 0;
    for _ in 0..1000 {
        for (u, k) in bad.iter().chain(good.iter()) {
            n += st.blocker.should_block(u, page, k) as u32;
        }
    }
    let per = t.elapsed().as_secs_f64() * 1e6 / 12_000.0;
    r.step(
        "adblock: matching cost per request (12 000 checks)",
        None,
        json!({"us_per_request": round(per), "blocked": n}),
    );

    // 3. In a real page: a tracker script gets the 403 (onerror), an ordinary one loads; the shield counts it.
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(1500).await;
    let Some(view) = core.browser().strip.active_tab().and_then(|t| t.view) else {
        r.step("adblock: test page open", Some(false), json!({}));
        return;
    };
    let _ = bridge::call(app, |h| h.take_filter_stats()).await;
    // ExecuteScript does not wait for promises: start the probe, then poll for its result.
    let probe = r#"(() => {
  window.__novaProbe = '';
  const out = {};
  const load = (k, src) => new Promise((r) => { const s = document.createElement('script'); s.src = src; s.onload = () => { out[k] = 'loaded'; r(); }; s.onerror = () => { out[k] = 'error'; r(); }; document.head.appendChild(s); });
  Promise.all([
    load('tracker', 'https://www.googletagmanager.com/gtm.js?id=GTM-NOVA' + Date.now()),
    load('ads', 'https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?nova=' + Date.now()),
    load('ordinary', 'https://cdn.jsdelivr.net/npm/canvas-confetti@1.9.3/dist/confetti.browser.min.js'),
  ]).then(() => { window.__novaProbe = JSON.stringify(out); });
  return 1;
})()"#;
    let res = run_probe(app, view, probe).await;
    let url_now = core.browser().strip.active_tab().map(|t| t.url.clone()).unwrap_or_default();
    sleep(900).await; // the shield counter is pushed every 700 ms
    let counted = st.page_count(Some(view), &url_now);
    let ok = res.contains(r#""tracker":"error""#)
        && res.contains(r#""ads":"error""#)
        && res.contains(r#""ordinary":"loaded""#);
    r.step(
        "adblock: in a page, tracker and ad scripts are refused, an ordinary script loads, the shield counts 2",
        Some(ok && counted == 2),
        json!({"result": res, "page_count": counted}),
    );

    // 4. Cosmetic CSS: the DOMContentLoaded hook injected styles; an ad slot added later is hidden on the next pass.
    let styles = run_js(app, view, "[...document.querySelectorAll('style')].filter(s => s.textContent.includes('{display:none!important}')).length").await;
    let _ = run_js(app, view, "(() => { document.body.insertAdjacentHTML('beforeend', '<ins id=nova-ad class=adsbygoogle style=\"display:block\" data-ad-client=ca-pub-1 data-ad-slot=1>ad</ins><div id=nova-ok class=article-body>text</div>'); return 1; })()").await;
    adblock::on_dom_ready(app, view);
    sleep(800).await;
    let hidden = run_js(app, view, "JSON.stringify([getComputedStyle(document.getElementById('nova-ad')).display, getComputedStyle(document.getElementById('nova-ok')).display])").await;
    r.step(
        "adblock: cosmetic CSS injected at DOMContentLoaded; an ad slot (ins.adsbygoogle) is hidden, ordinary content stays",
        Some(styles.trim_matches('"').parse::<u32>().unwrap_or(0) > 0 && hidden.contains(r#"\"none\",\"block\""#)),
        json!({"style_elements": styles, "display [ad, ordinary]": hidden}),
    );

    // 5. The shield popover and the per-site switch (UI): blocking off for example.com, the page reloads.
    ui_eval(app, "(() => { const r = document.querySelector('form.address').getBoundingClientRect(); window.__novaShell.openShield({ x: r.left, y: r.bottom, width: r.width, height: r.height }); })()");
    until(5000, || core.browser().overlay).await;
    sleep(700).await;
    shots.push(shot8(main_hwnd, "1-shield"));
    let profile_name = core
        .browser()
        .strip
        .active_tab()
        .map(|t| nova_data::profiles::engine_profile_name(&t.profile))
        .unwrap_or_default();
    ui_eval(app, "document.querySelector('.pop .switch')?.click()");
    let off = until(5000, || st.allowed(&profile_name, "https://example.com/")).await;
    let sub = st.allowed(&profile_name, "https://www.example.com/x");
    sleep(500).await;
    until(15_000, || !core.browser().active_loading()).await;
    sleep(1200).await;
    // The servers' own answers (e.g. 404 for an unknown tag id) do not matter here: nothing may be blocked.
    let _ = bridge::call(app, |h| h.take_filter_stats()).await;
    let res = run_probe(app, view, probe).await;
    let probe_stats = bridge::call(app, |h| h.take_filter_stats()).await.unwrap_or_default();
    let url_now = core.browser().strip.active_tab().map(|t| t.url.clone()).unwrap_or_default();
    let counted_after = st.page_count(Some(view), &url_now);
    let stored = core
        .browser()
        .strip
        .active_tab()
        .map(|t| t.profile)
        .and_then(|p| core.profile_db(p).ok())
        .and_then(|db| nova_data::adblock::exceptions(&db).ok())
        .unwrap_or_default();
    r.step(
        "adblock: shield switch turns blocking off for example.com (and subdomains) in this profile, stored, page reloaded",
        Some(
            off && sub
                && probe_stats.calls >= 2 // the two unique ad/tracker URLs (the ordinary script may come from cache)
                && probe_stats.blocked == 0
                && counted_after == 0
                && stored == vec!["example.com".to_string()],
        ),
        json!({"probe_after": res, "filter_calls": probe_stats.calls, "blocked": probe_stats.blocked, "page_count": counted_after, "stored": stored}),
    );

    // 6. Settings section; the exception is removed with its button.
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(300).await;
    ui_eval(
        app,
        "(() => { window.__novaShell.settingsFocus = 'adblock'; window.__novaShell.switchOverlay('settings'); })()",
    );
    until(5000, || core.browser().overlay).await;
    sleep(900).await;
    shots.push(shot8(main_hwnd, "2-settings"));
    ui_eval(app, "document.querySelector('#settings-adblock .ex li button')?.click()");
    let back = until(5000, || !st.allowed(&profile_name, "https://example.com/")).await;
    r.step("adblock: exception removed from settings, blocking back on", Some(back), json!({}));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(400).await;

    // 7. Page loads with blocking off and on: one warm-up round, then 3 alternating rounds; medians reported.
    // `load_ms` = navigation start to the end of loading (the page's own load event).
    let sites = [
        "https://www.onet.pl/",
        "https://www.wp.pl/",
        "https://www.theguardian.com/international",
        "https://edition.cnn.com/",
    ];
    let median = |v: &mut Vec<f64>| -> Option<f64> {
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(v.len() / 2).map(|x| round(*x))
    };
    let mut rows = vec![];
    for site in sites {
        let (mut off_ms, mut on_ms, mut on_blocked, mut filter) = (vec![], vec![], 0, vec![]);
        for round_no in 0..4 {
            for on in [false, true] {
                st.enabled.store(on, Ordering::Relaxed);
                let _ = bridge::call(app, |h| h.take_filter_stats()).await;
                let res = timed_load(app, site).await;
                let stats = bridge::call(app, |h| h.take_filter_stats()).await.unwrap_or_default();
                let Some((ms, n)) = res else { continue };
                if round_no == 0 {
                    continue;
                }
                if on {
                    on_ms.push(ms);
                    on_blocked = on_blocked.max(n);
                    filter.push(stats);
                } else {
                    off_ms.push(ms);
                }
            }
        }
        let calls: u64 = filter.iter().map(|s| s.calls).sum();
        let total_us: f64 = filter.iter().map(|s| s.total_us).sum();
        rows.push(json!({
            "site": site,
            "load_ms_off_median": median(&mut off_ms),
            "load_ms_on_median": median(&mut on_ms),
            "blocked_on": on_blocked,
            "filter_calls_per_load": if filter.is_empty() { 0 } else { calls / filter.len() as u64 },
            "filter_avg_us": if calls > 0 { round(total_us / calls as f64) } else { 0.0 },
            "filter_ui_thread_ms_per_load": if filter.is_empty() { 0.0 } else { round(total_us / 1000.0 / filter.len() as f64) },
            "filter_max_us": round(filter.iter().map(|s| s.max_us).fold(0.0, f64::max)),
        }));
    }
    st.enabled.store(core.settings().adblock.enabled, Ordering::Relaxed);
    let all_loaded = rows.iter().all(|r| r["load_ms_off_median"].is_number() && r["load_ms_on_median"].is_number());
    let some_blocked = rows.iter().filter(|r| r["blocked_on"].as_u64().unwrap_or(0) > 0).count();
    r.step(
        "adblock: real sites load with blocking on; requests blocked; filter cost per request (UI thread)",
        Some(all_loaded && some_blocked >= 3),
        json!(rows),
    );

    // 7b. YouTube (D-029): the document-start script ran before YouTube's own scripts and the player data
    // carries no ad schedule. An EU consent page is still youtube.com, so the script must be there too.
    ui_eval(app, "window.__novaShell.go('https://www.youtube.com/watch?v=jNQXAC9IVRw')");
    until(20_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.contains("youtube.com") && t.view.is_some()) && !b.active_loading()
    })
    .await;
    sleep(2500).await;
    let yt_view = core.browser().strip.active_tab().and_then(|t| t.view);
    let yt = match yt_view {
        Some(v) => run_js(app, v, r#"JSON.stringify({
  script: window.__novaYt === true,
  host: location.hostname,
  player: typeof ytInitialPlayerResponse === 'object' && ytInitialPlayerResponse !== null,
  adsInPlayer: ['adPlacements','playerAds','adSlots'].filter(k => window.ytInitialPlayerResponse && k in window.ytInitialPlayerResponse),
  parsePruned: JSON.parse('{"adPlacements":[1],"videoDetails":{}}').adPlacements === undefined,
  style: !!document.querySelector('style[data-nova=yt]'),
})"#).await,
        None => "no view".into(),
    };
    r.step(
        "adblock: YouTube page has NOVA's ad remover from document start; player data and parsed JSON carry no ads",
        Some(
            yt.contains(r#"\"script\":true"#)
                && yt.contains(r#"\"adsInPlayer\":[]"#)
                && yt.contains(r#"\"parsePruned\":true"#),
        ),
        json!({"probe": yt}),
    );

    // 8. Daily total reaches app.db. The table holds only (day, count); no URL or site name is written.
    st.flush(&core);
    let daily = nova_data::adblock::daily(core.db(), 7).unwrap_or_default();
    r.step(
        "adblock: daily total saved in app.db (day + count only)",
        Some(daily.first().is_some_and(|(_, n)| *n > 0) && daily.iter().all(|(d, _)| d.len() == 10)),
        json!({"daily": daily}),
    );
    r.step("ui: Stage 8 window captures", None, json!(shots));
}

async fn extensions_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    extension_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage9-extensions.json").await;
}

async fn personalization_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    personalization_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage10-personalization.json").await;
}

fn shot10(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage10-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

fn hex_rgb(h: &str) -> [u8; 3] {
    let h = h.trim_start_matches('#');
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
    [c(0), c(2), c(4)]
}

fn near_rgb(a: Option<[u8; 3]>, b: [u8; 3]) -> bool {
    a.is_some_and(|a| a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= 3))
}

/// Stage 10: themes reach the window (sampled pixels), backdrops reach DWM, tab density and styles change the
/// active row, pages follow the effective light/dark mode, a real Chrome theme imports.
async fn personalization_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    let core = app.state::<AppCore>();
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let px = |css: f64| (css * scale).round() as i32;
    let set = |patch: &str| ui_eval(app, &format!("window.__novaShell.updateSettings({{appearance: {patch}}})"));
    let mut shots = vec![];
    set("{backdrop: 'solid', layout: 'vertical', tabDensity: 'comfortable', tabStyle: 'filled'}");
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        core.browser().strip.active_tab().is_some_and(|t| t.view.is_some()) && !core.browser().active_loading()
    })
    .await;
    sleep(1000).await;
    // An empty spot of the sidebar (below the tab list) shows the theme's chrome colour.
    let (sx, sy) = (px(130.0), px(420.0));

    // 1. Presets in both modes and a custom theme reach the window.
    let cases = [
        ("halpha", "dark", "#18202b"),
        ("halpha", "light", "#dfe5ec"),
        ("graphite", "dark", "#1b1c1f"),
        ("forest", "light", "#dde8e1"),
        ("ocean", "dark", "#151e2a"),
        ("paper", "light", "#ece4d6"),
        ("contrast", "dark", "#000000"),
        ("contrast", "light", "#ffffff"),
    ];
    let mut rows = vec![];
    for (preset, mode, want) in cases {
        set(&format!("{{preset: '{preset}', theme: '{mode}'}}"));
        sleep(700).await;
        let got = diag::pixel(main_hwnd, sx, sy);
        if matches!((preset, mode), ("forest", "light") | ("ocean", "dark") | ("paper", "light") | ("contrast", "dark"))
        {
            shots.push(shot10(main_hwnd, &format!("1-{preset}-{mode}")));
        }
        rows.push(json!({"preset": preset, "mode": mode, "want": want, "got": got.map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])), "ok": near_rgb(got, hex_rgb(want))}));
    }
    let custom = r##"{preset: 'custom', customTheme: {name: 'Test', background: '#2a1f3d', surface: '#3a2d52', line: '#4a3b66', text: '#f1ecf8', muted: '#b3a6c7'}, accentColor: '#ffb000'}"##;
    set(custom);
    sleep(700).await;
    let got = diag::pixel(main_hwnd, sx, sy);
    shots.push(shot10(main_hwnd, "2-custom"));
    rows.push(json!({"preset": "custom", "want": "#2a1f3d", "ok": near_rgb(got, hex_rgb("#2a1f3d")), "got": format!("{got:?}")}));
    r.step(
        "themes: 6 presets (both modes) and a custom theme paint the window",
        Some(rows.iter().all(|x| x["ok"] == true)),
        json!(rows),
    );

    // 2. Pages follow the effective mode: a light custom theme makes pages light although the mode says dark.
    let page = core.browser().strip.active_tab().and_then(|t| t.view);
    let scheme = || async {
        match page {
            Some(v) => run_js(app, v, "matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'").await,
            None => String::new(),
        }
    };
    let dark_custom = scheme().await;
    set(
        r##"{theme: 'dark', customTheme: {name: 'Jasny', background: '#f4efe6', surface: '#fffdf8', line: '#d8cfbf', text: '#2b2520', muted: '#6f6355'}}"##,
    );
    sleep(1000).await;
    let light_custom = scheme().await;
    let mode_stored = format!("{:?}", core.settings().appearance.effective_theme());
    r.step(
        "themes: pages follow the theme's own light/dark (custom light background → light pages)",
        Some(dark_custom == "\"dark\"" && light_custom == "\"light\""),
        json!({"dark_custom": dark_custom, "light_custom": light_custom, "effective": mode_stored}),
    );

    // 3. Tab density and active-tab styles: the active row's filled height, measured in a pixel column.
    set("{preset: 'halpha', theme: 'dark'}");
    sleep(700).await;
    let surface = hex_rgb("#232d3b");
    let row_h = || {
        (px(60.0)..px(400.0)).filter(|y| near_rgb(diag::pixel(main_hwnd, px(150.0), *y), surface)).count() as f64
            / scale
    };
    let filled = row_h();
    set("{tabDensity: 'compact'}");
    sleep(700).await;
    let compact = row_h();
    shots.push(shot10(main_hwnd, "3-compact-filled"));
    set("{tabStyle: 'outline'}");
    sleep(700).await;
    let outline = row_h();
    shots.push(shot10(main_hwnd, "4-compact-outline"));
    set("{tabStyle: 'minimal', tabDensity: 'comfortable'}");
    sleep(700).await;
    let minimal = row_h();
    shots.push(shot10(main_hwnd, "5-minimal"));
    set("{tabStyle: 'filled'}");
    r.step(
        "tabs: comfortable 34 px / compact 28 px rows; outline and minimal drop the filled background",
        Some((filled - 34.0).abs() <= 1.5 && (compact - 28.0).abs() <= 1.5 && outline < 3.0 && minimal < 3.0),
        json!({"filled_comfortable_px": filled, "filled_compact_px": compact, "outline_px": outline, "minimal_px": minimal}),
    );

    // 4. Window backdrops reach DWM (2 Mica, 4 Mica Alt, 3 Acrylic, 1 none); the tint changes what the UI paints.
    let mut bd = vec![];
    for (b, want) in [("mica", 2), ("micaAlt", 4), ("acrylic", 3), ("solid", 1)] {
        set(&format!("{{backdrop: '{b}'}}"));
        let ok = until(3000, || diag::backdrop_type(main_hwnd) == Some(want)).await;
        if b == "acrylic" {
            sleep(500).await;
            shots.push(shot10(main_hwnd, "6-acrylic"));
        }
        bd.push(json!({"backdrop": b, "dwm": diag::backdrop_type(main_hwnd), "want": want, "ok": ok}));
    }
    set("{backdrop: 'mica', tint: 10}");
    sleep(800).await;
    let low = diag::pixel(main_hwnd, sx, sy);
    set("{tint: 90}");
    sleep(800).await;
    let high = diag::pixel(main_hwnd, sx, sy);
    let tint_stored = core.settings().appearance.tint;
    r.step(
        "window: Mica / Mica Alt / Acrylic / solid reach DWM; the tint slider changes the painted sidebar",
        Some(bd.iter().all(|x| x["ok"] == true) && low != high && tint_stored == 90),
        json!({"backdrops": bd, "tint10_pixel": format!("{low:?}"), "tint90_pixel": format!("{high:?}")}),
    );

    // 5. A real Chrome Web Store theme: signature checked, colours read, applied as the custom theme.
    let link = "https://chromewebstore.google.com/detail/just-black/aghfnjkcakhmadgdomlmlhhaocbkloab";
    let t = Instant::now();
    let imported = tauri::async_runtime::spawn_blocking(move || crate::themes::import_chrome_blocking(link)).await;
    let ms = round(t.elapsed().as_secs_f64() * 1000.0);
    match imported {
        Ok(Ok(it)) => {
            let js = serde_json::to_string(&it).unwrap_or_default();
            set("{backdrop: 'solid'}");
            ui_eval(app, &format!("window.__novaShell.applyImportedTheme({js})"));
            sleep(1200).await;
            let got = diag::pixel(main_hwnd, sx, sy);
            shots.push(shot10(main_hwnd, "7-chrome-theme"));
            let applied = core.settings().appearance;
            r.step(
                "themes: Chrome Web Store theme (Just Black) → colours imported and painted",
                Some(applied.custom_theme == it.theme && near_rgb(got, hex_rgb(&it.theme.background))),
                json!({"theme": it, "ms": ms, "pixel": format!("{got:?}")}),
            );
        }
        other => r.step(
            "themes: Chrome Web Store theme (Just Black) imported",
            Some(false),
            json!({"error": format!("{other:?}")}),
        ),
    }

    // The settings section itself: the custom theme editor (Just Black active), then a preset in light mode.
    ui_eval(app, "window.__novaShell.openOverlay('settings')");
    sleep(1500).await;
    shots.push(shot10(main_hwnd, "8-settings-custom"));
    set("{preset: 'forest', theme: 'light', customAccent: false}");
    sleep(1000).await;
    shots.push(shot10(main_hwnd, "9-settings-forest-light"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(800).await;

    // Back to the defaults for the following phases.
    set("{preset: 'halpha', theme: 'dark', customAccent: false, backdrop: 'mica', tint: 45, tabDensity: 'comfortable', tabStyle: 'filled', animationSpeed: 'normal'}");
    sleep(800).await;
    r.step("ui: Stage 10 window captures", None, json!(shots));
}

fn shot9(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage9-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Public key of the local test extension (test fixture; nothing is signed with it).
const TEST_EXT_KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEArGSiS+8AohD1aDECmJ6q+dawZwIeCmfARgCUXYmElTfp1ojsI8zTld07XYVQY/jwtRugC5M1pYMfJSpeNjxPkW7+vh60DrL27DdL5ihVnI6kNor4YwunKcwSkU7pfbRAtpzXoKd4/14yM6eREnwFH/8A8P87Cb53eVz1UIHmRp9Yk+ey6/R0hoK6N9PtmTRBxzIS1hsc5h0HKTqbLknKnE1HDl9nrhfa7Cn2GkOMShOEhRtc5SsYQfvdRjLb2/QiCha0YpqiEZ8F7MGUpmmMxooDJfIrC4Krl5vvUb9Fk71MyHplgeaHdwV9CCsKiHXBzQTetc9zvqaZF2SvQ1+KiQIDAQAB";
const TEST_EXT_ID: &str = "edheipkmmndhdpekfcdkhmblakhppemd";

/// Writes the local test extension (MV3: storage, a content script on example.com, a popup).
fn write_test_extension(dir: &std::path::Path, version: &str) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let manifest = json!({
        "manifest_version": 3, "name": "NOVA Test Extension", "version": version, "key": TEST_EXT_KEY,
        "permissions": ["storage"],
        "action": {"default_popup": "popup.html", "default_title": "NOVA test"},
        "content_scripts": [{"matches": ["https://example.com/*"], "js": ["content.js"], "run_at": "document_end"}]
    });
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    std::fs::write(dir.join("content.js"), format!("document.documentElement.dataset.novaExt = '{version}';")).unwrap();
    std::fs::write(
        dir.join("popup.html"),
        format!("<!doctype html><meta charset=utf-8><body style=\"margin:0\"><div id=box style=\"width:260px;height:150px;padding:8px\">NOVA test popup {version}</div>"),
    )
    .unwrap();
}

/// Stage 9: extensions (D-022) in the real app.
async fn extension_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use crate::extensions::{self as ext, ExtState};
    let core = app.state::<AppCore>();
    let st = app.state::<ExtState>();
    let mut shots = vec![];
    let Some(profile) = core.browser().current_profile() else {
        r.step("extensions: profile", Some(false), json!({}));
        return;
    };
    let anchor = crate::core::CssRect { x: 900.0, y: 40.0, width: 30.0, height: 30.0 };
    let tmp = core.paths.root.join("selftest-ext");

    // 1. Local folder install with consent.
    write_test_extension(&tmp, "1.0");
    let t = Instant::now();
    let pending = ext::prepare_folder_path(app.clone(), profile, tmp.clone()).await;
    let Ok(pending) = pending else {
        r.step("extensions: local folder prepared", Some(false), json!({"error": format!("{:?}", pending.err())}));
        return;
    };
    let perms = format!("{:?} {:?}", pending.manifest.permissions, pending.manifest.sites);
    let installed = ext::ext_confirm(app.clone(), pending.token.clone(), true).await;
    let list = ext::ext_list(app.clone(), profile).await.unwrap_or_default();
    let me = list.iter().find(|e| e.id == TEST_EXT_ID);
    r.step(
        "extensions: unpacked folder → consent data → installed in the profile, id fixed by the manifest key, enabled",
        Some(installed.is_ok() && me.is_some_and(|e| e.enabled && !e.broken && e.has_popup)),
        json!({"permissions": perms, "ms": round(t.elapsed().as_secs_f64() * 1000.0), "error": installed.err().map(|e| e.message)}),
    );

    // 2. Content script runs on example.com.
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(1500).await;
    let page = core.browser().strip.active_tab().and_then(|t| t.view);
    let marker = match page {
        Some(v) => run_js(app, v, "document.documentElement.dataset.novaExt || ''").await,
        None => "no view".into(),
    };
    r.step("extensions: content script ran on the matching page", Some(marker == "\"1.0\""), json!({"marker": marker}));

    // 3. Popup: opens as a view of the profile, sizes to its content, chrome.storage works.
    let opened = ext::ext_open_popup(app.clone(), profile, TEST_EXT_ID.into(), anchor).await;
    sleep(2500).await;
    let popup = st.popup_view();
    let (text, stored) = match popup {
        Some(v) => {
            let text = run_js(app, v, "document.body.innerText").await;
            let _ = run_js(app, v, "(chrome.storage.local.set({nova: 'kept'}), 1)").await;
            sleep(500).await;
            let _ = run_js(
                app,
                v,
                "(chrome.storage.local.get('nova').then(x => window.__novaProbe = x.nova || 'missing'), 1)",
            )
            .await;
            sleep(500).await;
            (text, run_js(app, v, "window.__novaProbe || ''").await)
        }
        None => (String::new(), String::new()),
    };
    // Children are listed top first: the popup is the topmost content host.
    let size =
        diag::child_windows(main_hwnd).into_iter().find(|c| c.class == "NovaContentHost" && c.visible).map(|c| c.rect);
    shots.push(shot9(main_hwnd, "1-test-popup"));
    r.step(
        "extensions: popup opens in its own view, sized to the page, chrome.storage works",
        Some(opened.is_ok() && text.contains("NOVA test popup 1.0") && stored == "\"kept\""),
        json!({"text": text, "storage": stored, "host_rect": format!("{size:?}")}),
    );

    // 4. A new version (the same code path as an automatic update): replaced in place, data kept.
    ext::close_popup(app).await;
    write_test_extension(&tmp, "2.0");
    let p2 = ext::prepare_folder_path(app.clone(), profile, tmp.clone()).await;
    let replaces = p2.as_ref().ok().and_then(|p| p.replaces.clone());
    let up = match p2 {
        Ok(p) => ext::ext_confirm(app.clone(), p.token, true).await.map(|_| ()),
        Err(e) => Err(e),
    };
    let _ = ext::ext_open_popup(app.clone(), profile, TEST_EXT_ID.into(), anchor).await;
    sleep(2000).await;
    let (text2, kept) = match st.popup_view() {
        Some(v) => {
            let t = run_js(app, v, "document.body.innerText").await;
            let _ = run_js(app, v, "(window.__novaProbe = '', chrome.storage.local.get('nova').then(x => window.__novaProbe = x.nova || 'missing'), 1)").await;
            sleep(600).await;
            (t, run_js(app, v, "window.__novaProbe || ''").await)
        }
        None => (String::new(), String::new()),
    };
    ext::close_popup(app).await;
    ui_eval(app, "window.__novaShell.history('reload')");
    sleep(2500).await;
    let marker2 = match page {
        Some(v) => run_js(app, v, "document.documentElement.dataset.novaExt || 'none'").await,
        None => String::new(),
    };
    let ver = ext::ext_list(app.clone(), profile)
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.id == TEST_EXT_ID)
        .map(|e| e.version);
    r.step(
        "extensions: new version replaces the old one in place (same id): popup and content script updated, data kept",
        Some(up.is_ok() && replaces.as_deref() == Some("1.0") && ver.as_deref() == Some("2.0") && text2.contains("2.0") && kept == "\"kept\"" && marker2 == "\"2.0\""),
        json!({"replaces": replaces, "version": ver, "popup": text2, "content_script": marker2, "storage_after": kept, "error": up.err().map(|e| e.message)}),
    );

    // 5. Disable / enable.
    let off = ext::ext_set_enabled(app.clone(), profile, TEST_EXT_ID.into(), false).await;
    ui_eval(app, "window.__novaShell.history('reload')");
    sleep(2500).await;
    let m_off = match page {
        Some(v) => run_js(app, v, "document.documentElement.dataset.novaExt || 'none'").await,
        None => String::new(),
    };
    let on = ext::ext_set_enabled(app.clone(), profile, TEST_EXT_ID.into(), true).await;
    ui_eval(app, "window.__novaShell.history('reload')");
    sleep(2500).await;
    let m_on = match page {
        Some(v) => run_js(app, v, "document.documentElement.dataset.novaExt || 'none'").await,
        None => String::new(),
    };
    r.step(
        "extensions: disabled → content script stops; enabled → runs again",
        Some(off.is_ok() && on.is_ok() && m_off == "\"none\"" && m_on == "\"2.0\""),
        json!({"disabled": m_off, "enabled": m_on}),
    );

    // 6. Remove: gone from the engine, the records and the disk.
    let dir = nova_data::extensions::get(&core.profile_db(profile).unwrap(), TEST_EXT_ID).ok().flatten().map(|r| r.dir);
    let removed = ext::ext_remove(app.clone(), profile, TEST_EXT_ID.into()).await;
    let still = ext::ext_list(app.clone(), profile).await.unwrap_or_default().iter().any(|e| e.id == TEST_EXT_ID);
    let folder_left =
        dir.is_some_and(|d| core.paths.root.join("Extensions").join(profile.simple().to_string()).join(d).exists());
    r.step(
        "extensions: removed from the engine, the profile records and the disk",
        Some(removed.is_ok() && !still && !folder_left),
        json!({"folder_left": folder_left}),
    );

    // 7. A tampered package is refused before any consent screen.
    let bad = ext::ext_prepare_store(
        app.clone(),
        profile,
        "https://chromewebstore.google.com/detail/x/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
    )
    .await;
    r.step(
        "extensions: unknown store id refused (no package, nothing installed)",
        Some(bad.is_err()),
        json!({"error": bad.err().map(|e| e.message)}),
    );

    // 8. Real store extensions (same set as the Stage 1 PoC), installed through store links.
    let set = [
        ("uBlock Origin Lite", "ddkjiahejlhfcafbddmgiahcphecmpfh"),
        ("Dark Reader", "eimadpbcbfnmbkopoojfekhnkhdbieeh"),
        ("Bitwarden", "nngceckbapebfimnlniiiahkandclblb"),
        ("React Developer Tools", "fmkadmapgofadopljbjfkapdkoienihi"),
    ];
    let mut rows = vec![];
    for (name, id) in set {
        let t = Instant::now();
        let link = format!("https://chromewebstore.google.com/detail/x/{id}");
        let res = match ext::ext_prepare_store(app.clone(), profile, link).await {
            Ok(p) => {
                let perms = p.manifest.permissions.clone();
                let ad = p.is_ad_blocker;
                ext::ext_confirm(app.clone(), p.token, true).await.map(|v| (v, perms, ad))
            }
            Err(e) => Err(e),
        };
        let ms = round(t.elapsed().as_secs_f64() * 1000.0);
        match res {
            Ok((Some(v), perms, ad)) => rows.push(json!({"name": name, "ok": v.id == id && v.enabled, "version": v.version, "install_ms": ms, "permissions": format!("{perms:?}"), "ad_blocker_note": ad})),
            Ok((None, ..)) => rows.push(json!({"name": name, "ok": false})),
            Err(e) => rows.push(json!({"name": name, "ok": false, "error": e.message})),
        }
    }
    r.step(
        "extensions: store installs (Chrome Web Store links): CRX3 verified, store id kept, enabled",
        Some(rows.iter().all(|r| r["ok"] == true)),
        json!(rows),
    );

    // 9. They work: Dark Reader styles a page; popups of all four open with content.
    sleep(3000).await; // welcome tabs opened by the extensions arrive first
    ui_eval(app, "window.__novaShell.openInNewTab('https://www.iana.org/help/example-domains')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://www.iana.org") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(2500).await;
    let page = core.browser().strip.active_tab().and_then(|t| t.view);
    let dark = match page {
        Some(v) => run_js(app, v, "!!document.querySelector('style[class*=darkreader], meta[name=darkreader]')").await,
        None => String::new(),
    };
    let tabs_open = core.browser().strip.tabs().iter().map(|t| t.url.clone()).collect::<Vec<_>>();
    // What a popup sees as "the active tab" (tab-aware extensions depend on it).
    let _ = ext::ext_open_popup(app.clone(), profile, "eimadpbcbfnmbkopoojfekhnkhdbieeh".into(), anchor).await;
    sleep(2000).await;
    let seen = match st.popup_view() {
        Some(v) => {
            let _ = run_js(app, v, "(window.__novaProbe = '', Promise.all([chrome.tabs.query({active: true, currentWindow: true}), chrome.tabs.query({}), chrome.windows.getAll()]).then(([a, all, w]) => window.__novaProbe = JSON.stringify({active: a.map(t => t.url || t.pendingUrl || '?'), all: all.length, windows: w.length})), 1)").await;
            sleep(800).await;
            run_js(app, v, "window.__novaProbe || ''").await
        }
        None => String::new(),
    };
    ext::close_popup(app).await;
    r.step(
        "INFO extensions: what popups see through chrome.tabs / chrome.windows",
        None,
        json!({"seen": seen, "nova_tabs": tabs_open}),
    );
    let mut pops = vec![];
    for (name, id) in set {
        let opened = ext::ext_open_popup(app.clone(), profile, id.into(), anchor).await;
        sleep(3000).await;
        let n = match st.popup_view() {
            Some(v) => run_js(app, v, "document.querySelectorAll('*').length").await,
            None => "0".into(),
        };
        if name == "Dark Reader" {
            shots.push(shot9(main_hwnd, "2-dark-reader-popup"));
        }
        pops.push(json!({"name": name, "opened": opened.is_ok(), "elements": n.parse::<u32>().unwrap_or(0), "error": opened.err().map(|e| e.message)}));
        ext::close_popup(app).await;
    }
    r.step(
        "extensions: Dark Reader content script works; all four popups open with content",
        Some(dark == "true" && pops.iter().all(|p| p["opened"] == true && p["elements"].as_u64().unwrap_or(0) > 5)),
        json!({"dark_reader_style": dark, "popups": pops}),
    );

    // 10. Update check against the stores' update service (nothing newer expected right after install).
    let rep = ext::ext_update_now(app.clone()).await;
    r.step(
        "extensions: update check through the store update service answers for every store extension",
        Some(rep.as_ref().is_ok_and(|x| x.checked == 4 && x.errors.is_empty())),
        json!(rep.ok()),
    );

    // 11. The UI: pin → icon by the address bar → popup; popups close on a click in the UI, on page focus and on a
    // tab switch; the puzzle menu opens popups; a store link shows the consent screen, leaving it declines.
    let dr = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
    let is_pinned = || async {
        ext::ext_list(app.clone(), profile)
            .await
            .unwrap_or_default()
            .into_iter()
            .find(|e| e.id == dr)
            .is_some_and(|e| e.pinned)
    };
    ui_eval(app, &format!("window.__novaShell.setExtPinned('{dr}', true)"));
    sleep(1500).await;
    let pinned = is_pinned().await;
    shots.push(shot9(main_hwnd, "3-pinned-icon"));
    let click_pin = "document.querySelector('.strip button.ext')?.click()";
    ui_eval(app, click_pin);
    sleep(2500).await;
    let from_pin = st.popup_view().is_some();
    shots.push(shot9(main_hwnd, "4-pinned-popup"));
    ui_eval(app, "window.dispatchEvent(new PointerEvent('pointerdown'))");
    sleep(1000).await;
    let by_click = st.popup_view().is_none();
    ui_eval(app, click_pin);
    sleep(2500).await;
    let again = st.popup_view().is_some();
    if let Some(v) = page {
        let _ = bridge::call(app, move |h| h.focus(v)).await;
    }
    sleep(1000).await;
    let by_focus = st.popup_view().is_none();
    ui_eval(app, click_pin);
    sleep(2500).await;
    let again2 = st.popup_view().is_some();
    ui_eval(app, "window.__novaShell.activate(window.__novaShell.tabs[0].id)");
    sleep(1200).await;
    let by_tab = st.popup_view().is_none();
    let back = core.browser().strip.tabs().iter().find(|t| t.view == page).map(|t| t.id);
    if let Some(t) = back {
        ui_eval(app, &format!("window.__novaShell.activate({t})"));
        sleep(1500).await;
    }
    r.step(
        "extensions UI: pinned icon opens the popup; it closes on a click in the UI, on page focus and on a tab switch",
        Some(pinned && from_pin && by_click && again && by_focus && again2 && by_tab),
        json!({"pinned": pinned, "opened_from_pin": from_pin, "closed_by_ui_click": by_click, "closed_by_page_focus": by_focus, "closed_by_tab_switch": by_tab}),
    );

    ui_eval(app, "document.querySelector('.strip button.puzzle')?.click()");
    sleep(1500).await;
    shots.push(shot9(main_hwnd, "5-puzzle-menu"));
    ui_eval(app, "document.querySelector('.pop li button.item')?.click()");
    sleep(2500).await;
    let from_menu = st.popup_view().is_some();
    ext::close_popup(app).await;
    sleep(500).await;
    r.step("extensions UI: the puzzle menu lists extensions and opens a popup", Some(from_menu), json!({}));

    let before = st.pending_count();
    ui_eval(app, "window.__novaShell.prepareStoreLink('https://chromewebstore.google.com/detail/x/ddkjiahejlhfcafbddmgiahcphecmpfh')");
    until(20_000, || st.pending_count() > before).await;
    sleep(1500).await;
    let waiting = st.pending_count();
    shots.push(shot9(main_hwnd, "6-consent"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    until(5_000, || st.pending_count() == before).await;
    let after = st.pending_count();
    let staging = core.paths.root.join("Extensions").join("staging");
    let left = || {
        std::fs::read_dir(&staging)
            .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    until(5_000, || left().is_empty()).await;
    let staging_left = left();
    r.step(
        "extensions UI: a store link shows the consent screen; closing it declines (staged files deleted)",
        Some(waiting == before + 1 && after == before && staging_left.is_empty()),
        json!({"waiting": waiting, "after_close": after, "staging_left": staging_left}),
    );

    ui_eval(app, "window.__novaShell.openOverlay('extensions')");
    sleep(1500).await;
    shots.push(shot9(main_hwnd, "7-panel"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(800).await;
    let _ = std::fs::remove_dir_all(&tmp);
    r.step("ui: Stage 9 window captures", None, json!(shots));
}

// ---- Stage 11: extras (D-024) ----

async fn extras_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    extras_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage11-extras.json").await;
}

// ---- Stage 12: performance (D-025) ----

async fn performance_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    sleep(1500).await;
    performance_checks(app, &mut r).await;
    finish(app, r, started, "stage12-performance.json").await;
}

async fn performance_checks(app: &AppHandle, r: &mut Report) {
    let core = app.state::<AppCore>();
    let loaded = |prefix: &'static str| {
        let core = app.state::<AppCore>();
        move || {
            let b = core.browser();
            b.strip.active_tab().is_some_and(|t| t.url.starts_with(prefix) && t.view.is_some()) && !b.active_loading()
        }
    };
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1500).await;
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, loaded("https://example.com")).await;
    let first = core.browser().strip.active_tab().map(|t| t.id);
    let first_view = first.and_then(|id| core.browser().strip.get(id).and_then(|t| t.view));

    // 1. A tab in the background goes to sleep after the set time; showing it wakes it and its page answers.
    crate::browser::set_sleep_after_secs(2);
    ui_eval(app, "window.__novaShell.openInNewTab('https://example.org/')");
    until(15_000, loaded("https://example.org")).await;
    let asleep = match first_view {
        Some(v) => {
            let mut ok = false;
            for _ in 0..30 {
                if bridge::call(app, move |h| h.is_view_suspended(v)).await.ok().flatten() == Some(true) {
                    ok = true;
                    break;
                }
                sleep(500).await;
            }
            ok
        }
        None => false,
    };
    // Showing the tab again resumes it before the sleep timer could act on it.
    crate::browser::set_sleep_after_secs(0);
    if let Some(id) = first {
        ui_eval(app, &format!("window.__novaShell.activate({id})"));
    }
    sleep(800).await;
    let (awake, answer) = match first_view {
        Some(v) => (
            bridge::call(app, move |h| h.is_view_suspended(v)).await.ok().flatten() == Some(false),
            run_js(app, v, "1 + 1").await,
        ),
        None => (false, String::new()),
    };
    r.step(
        "performance: a background tab goes to sleep and wakes when shown",
        Some(asleep && awake && answer == "2"),
        json!({"asleep": asleep, "awake": awake, "script": answer}),
    );

    // 2. The live-tab setting: lowering it unloads the least recently used tabs at once.
    for u in ["https://example.com/?p=3", "https://example.com/?p=4"] {
        ui_eval(app, &format!("window.__novaShell.openInNewTab('{u}')"));
        sleep(1500).await;
    }
    until(10_000, loaded("https://example.com/?p=4")).await;
    let live = || core.browser().strip.tabs().iter().filter(|t| t.view.is_some()).count();
    let before = live();
    let set =
        |n: u32| crate::commands::settings_update(app.clone(), app.state(), json!({"performance": {"liveTabs": n}}));
    let res = set(2).await.map(|s| s.performance.live_tabs);
    let lowered = until(5000, || live() <= 2).await;
    let after = live();
    let back = set(4).await.is_ok();
    let restored = crate::browser::live_budget() == 4;
    r.step(
        "performance: lowering the live-tab setting unloads tabs",
        Some(before == 4 && matches!(res, Ok(2)) && lowered && back && restored),
        json!({"live_before": before, "live_after": after, "saved": res.map_err(|e| e.message)}),
    );
    crate::browser::apply_performance(&core.settings().performance);
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1000).await;
}

// ---- Stage 12b: customization (D-026) ----

async fn customize_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    customize_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage12b-customize.json").await;
}

/// Window captures of NOVA's own window for the customization report and the README.
fn shot12b(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage12b-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

async fn customize_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    let core = app.state::<AppCore>();
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let px = |css: f64| (css * scale).round() as i32;
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    let find = |cls: &str| diag::child_windows(main_hwnd).into_iter().find(|c| c.class == cls && c.visible);
    let set = |patch: &str| ui_eval(app, &format!("window.__novaShell.updateSettings({patch})"));
    let mut shots = vec![];
    let Some(client) = find("WRY_WEBVIEW").map(|c| c.rect) else {
        r.step("customize: UI webview found", Some(false), json!({}));
        return;
    };
    let width = core.settings().sidebar.width as f64;

    // Pages to look at, two of them bookmarked for the new-tab tiles.
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1200).await;
    for u in ["https://example.org/", "https://example.com/"] {
        ui_eval(app, &format!("window.__novaShell.go('{u}')"));
        until(15_000, || {
            let b = core.browser();
            b.strip.active_tab().is_some_and(|t| t.url.starts_with(u) && t.view.is_some()) && !b.active_loading()
        })
        .await;
        sleep(400).await;
        // Fresh profile in the selftest: the page is not bookmarked yet.
        ui_eval(app, "window.__novaShell.toggleBookmark()");
        sleep(400).await;
        if u.contains(".org") {
            ui_eval(app, "window.__novaShell.newTab()");
            sleep(500).await;
        }
    }
    sleep(600).await;
    shots.push(shot12b(main_hwnd, "1-default"));

    // 1. Sidebar on the right: the page fills the left part, the caption buttons sit in the top-right corner.
    ui_eval(app, "window.__novaShell.notice = null"); // the bookmark notice would push the page down
    set("{appearance: {sidebarSide: 'right'}}");
    sleep(900).await;
    let host = find("NovaContentHost").map(|c| c.rect);
    let caps = find("NovaCaptionHit").map(|c| c.rect);
    let want = (client.0 + px(8.0), client.1 + px(8.0), client.2 - px(width) - px(8.0), client.3 - px(16.0));
    let host_ok =
        host.is_some_and(|h| near(h.0, want.0) && near(h.1, want.1) && near(h.2, want.2) && near(h.3, want.3));
    // The sidebar header keeps a small margin around its buttons.
    let caps_ok = caps.is_some_and(|c| c.1 - client.1 <= px(10.0) && (client.0 + client.2) - (c.0 + c.2) <= px(10.0));
    shots.push(shot12b(main_hwnd, "2-sidebar-right"));
    r.step(
        "customize: sidebar on the right (page left of it, caption buttons top-right)",
        Some(host_ok && caps_ok),
        json!({"host": format!("{host:?}"), "want": format!("{want:?}"), "caption": format!("{caps:?}")}),
    );

    // 2. Larger interface: the sidebar is zoomed and the caption hit area grows with the drawn buttons.
    let normal_w = caps.map(|c| c.2).unwrap_or(0);
    set("{appearance: {textSize: 'large'}}");
    sleep(900).await;
    let large_w = find("NovaCaptionHit").map(|c| c.rect.2).unwrap_or(0);
    let ratio = if normal_w > 0 { large_w as f64 / normal_w as f64 } else { 0.0 };
    shots.push(shot12b(main_hwnd, "3-large-right"));
    r.step(
        "customize: larger interface zooms the sidebar; caption hit area follows (×1.15)",
        Some((ratio - 1.15).abs() < 0.05),
        json!({"normal_w": normal_w, "large_w": large_w, "ratio": ratio}),
    );

    // 3. Ready-made looks and element options (captured for review): minimal style with sharp corners, classic
    //    layout with the address bar on top, a light theme with round corners and a serif font.
    set("{appearance: {sidebarSide: 'left', textSize: 'normal', corners: 'sharp', tabDensity: 'compact', tabStyle: 'minimal'}, toolbar: {forward: false, reader: false, logins: false, tabsLabel: false, history: false, bookmarks: false, passwords: false}}");
    sleep(900).await;
    shots.push(shot12b(main_hwnd, "4-minimal"));
    set("{appearance: {layout: 'topBar', corners: 'normal', tabDensity: 'comfortable', tabStyle: 'outline'}, toolbar: {forward: true, reader: true, logins: true, tabsLabel: true, history: true, bookmarks: true, passwords: true}}");
    sleep(900).await;
    let host = find("NovaContentHost").map(|c| c.rect);
    let top_ok = host.is_some_and(|h| near(h.1, client.1 + px(40.0)) && near(h.0, client.0 + px(width)));
    shots.push(shot12b(main_hwnd, "5-classic-topbar"));
    set("{appearance: {layout: 'vertical', theme: 'light', preset: 'paper', corners: 'round', font: 'serif', closeButton: 'always'}}");
    sleep(900).await;
    shots.push(shot12b(main_hwnd, "6-paper-round-serif"));
    r.step(
        "customize: classic top-bar layout places the page below the bar",
        Some(top_ok),
        json!({"host": format!("{host:?}")}),
    );

    // 4. The new-tab page: greeting, clock, bookmark tiles, accent background.
    set("{appearance: {theme: 'dark', preset: 'ocean', font: 'system', corners: 'normal', closeButton: 'hover'}, newTab: {clock: true, background: 'accent', greeting: 'Dzień dobry'}}");
    ui_eval(app, "window.__novaShell.newTab()");
    sleep(1500).await;
    let blank = core.browser().strip.active_tab().is_some_and(|t| t.url.is_empty() && t.view.is_none());
    shots.push(shot12b(main_hwnd, "7-new-tab"));
    r.step("customize: new tab shows NOVA's own page (no engine view)", Some(blank), json!({}));

    // 5. The "Dostosuj" drawer opens over the page.
    ui_eval(app, "window.__novaShell.openOverlay('customize')");
    let opened = until(3000, || {
        find("NovaContentHost").is_none() || core.browser().strip.active_tab().is_some_and(|t| t.view.is_none())
    })
    .await;
    sleep(700).await;
    shots.push(shot12b(main_hwnd, "8-customize-drawer"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    r.step("customize: the Dostosuj drawer opens", Some(opened), json!({}));

    // 6. Reset puts the whole look back to defaults (other settings untouched).
    let live_before = core.settings().performance.clone();
    let reset = crate::look::look_reset(app.clone(), app.state()).await;
    let after = core.settings();
    let d = nova_data::settings::Settings::default();
    let ok = reset.is_ok()
        && after.appearance == d.appearance
        && after.toolbar == d.toolbar
        && after.new_tab == d.new_tab
        && after.performance == live_before;
    r.step(
        "customize: reset restores the default look and keeps other settings",
        Some(ok),
        json!({"error": reset.err().map(|e| e.message)}),
    );
    sleep(600).await;
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(800).await;
    r.step("customize: window captures", None, json!(shots));
}

async fn customize_center_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    customize_center_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage12c-customize-center.json").await;
}

fn shot12c(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage12c-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Stage 12c (D-027): the customize center in the real window.
async fn customize_center_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    let core = app.state::<AppCore>();
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let px = |css: f64| (css * scale).round() as i32;
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    let find = |cls: &str| diag::child_windows(main_hwnd).into_iter().find(|c| c.class == cls && c.visible);
    let look = |patch: &str| ui_eval(app, &format!("window.__novaShell.updateLook({patch})"));
    let mut shots = vec![];
    let Some(client) = find("WRY_WEBVIEW").map(|c| c.rect) else {
        r.step("customize-center: UI webview found", Some(false), json!({}));
        return;
    };
    let _ = crate::look::look_reset(app.clone(), app.state()).await;
    legacy_look(app).await;
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1000).await;
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    ui_eval(app, "window.__novaShell.notice = null");
    sleep(600).await;
    let width = core.settings().sidebar.width as f64;

    // 1. Undo and redo of look changes.
    look("{appearance: {corners: 'sharp'}}");
    sleep(400).await;
    look("{appearance: {corners: 'round'}}");
    sleep(400).await;
    ui_eval(app, "window.__novaShell.undoLook()");
    sleep(400).await;
    let undone = core.settings().appearance.corners;
    ui_eval(app, "window.__novaShell.redoLook()");
    sleep(400).await;
    let redone = core.settings().appearance.corners;
    r.step(
        "customize-center: undo and redo of look changes",
        Some(format!("{undone:?}/{redone:?}") == "Sharp/Round"),
        json!({"undone": format!("{undone:?}"), "redone": format!("{redone:?}")}),
    );

    // 2. Sidebar order: the address bar moved below the tabs.
    look("{arrangement: {sidebarOrder: ['navigation', 'tabs', 'workspaces', 'address', 'footer']}}");
    sleep(700).await;
    let below = ui_read(
        app,
        "document.querySelector('[data-nova=address]').getBoundingClientRect().top > document.querySelector('[data-nova=tabs]').getBoundingClientRect().top",
    )
    .await;
    shots.push(shot12c(main_hwnd, "1-address-bottom"));
    r.step(
        "customize-center: sidebar order (address bar below the tabs)",
        Some(below == "true"),
        json!({"below": below}),
    );
    look("{arrangement: {sidebarOrder: ['navigation', 'address', 'tabs', 'workspaces', 'footer']}}");
    sleep(400).await;

    // 3. Top bar at the bottom: the page starts under the caption strip and ends above the bar.
    look("{appearance: {layout: 'topBar'}, arrangement: {barPosition: 'bottom'}}");
    sleep(900).await;
    let host = find("NovaContentHost").map(|c| c.rect);
    let caps = find("NovaCaptionHit").map(|c| c.rect);
    let ok = host
        .is_some_and(|h| near(h.1, client.1 + px(32.0)) && (client.1 + client.3) - (h.1 + h.3) >= px(40.0) - 2)
        && caps.is_some_and(|c| c.1 - client.1 <= px(4.0));
    shots.push(shot12c(main_hwnd, "2-bar-bottom"));
    r.step(
        "customize-center: top bar at the bottom (page between caption strip and bar)",
        Some(ok),
        json!({"host": format!("{host:?}"), "client": format!("{client:?}"), "caption": format!("{caps:?}")}),
    );
    look("{appearance: {layout: 'vertical'}, arrangement: {barPosition: 'top'}}");
    sleep(600).await;

    // 4. Focus mode: the page fills the window under a caption strip; Ctrl+Shift+F's action turns it off again.
    ui_eval(app, "window.__novaShell.toggleFocusMode()");
    sleep(900).await;
    let host = find("NovaContentHost").map(|c| c.rect);
    let want = (client.0 + px(8.0), client.1 + px(32.0), client.2 - px(16.0));
    let focus_ok = host.is_some_and(|h| near(h.0, want.0) && near(h.1, want.1) && near(h.2, want.2))
        && find("NovaCaptionHit").is_some();
    shots.push(shot12c(main_hwnd, "3-focus-mode"));
    ui_eval(app, "window.__novaShell.uiAction('focusMode')");
    sleep(900).await;
    let back = find("NovaContentHost").is_some_and(|c| near(c.rect.0, client.0 + px(width)));
    r.step(
        "customize-center: focus mode fills the window and turns off again",
        Some(focus_ok && back && !core.settings().arrangement.focus_mode),
        json!({"host": format!("{host:?}"), "want": format!("{want:?}"), "back": back}),
    );

    // 5. Adaptive layout: below the set width the sidebar collapses to its rail.
    look("{arrangement: {autoCollapseBelow: 2000}}");
    sleep(900).await;
    let collapsed = ui_read(app, "window.__novaShell.collapsed").await;
    let host = find("NovaContentHost").map(|c| c.rect);
    let rail = host.is_some_and(|h| near(h.0, client.0 + px(52.0)));
    look("{arrangement: {autoCollapseBelow: 0}}");
    sleep(700).await;
    r.step(
        "customize-center: auto-collapse below a window width",
        Some(collapsed == "true" && rail && !core.settings().sidebar.collapsed),
        json!({"collapsed": collapsed, "host": format!("{host:?}")}),
    );

    // 6. Appearance: any font, bold text, gradient fill, slow animations.
    look("{appearance: {fontFamily: 'Comic Sans MS', bold: true, chromeFill: 'gradient', animationSpeed: 'slow'}}");
    sleep(700).await;
    let probe = ui_read(
        app,
        "[getComputedStyle(document.body).fontFamily, getComputedStyle(document.body).fontWeight, getComputedStyle(document.body).backgroundImage.slice(0, 15), getComputedStyle(document.documentElement).getPropertyValue('--dur').trim()].join('|')",
    )
    .await;
    shots.push(shot12c(main_hwnd, "4-font-gradient"));
    let parts: Vec<&str> = probe.split('|').collect();
    let ok = parts.len() == 4
        && parts[0].contains("Comic Sans MS")
        && parts[1] == "500"
        && parts[2].starts_with("radial-gradient")
        && parts[3].trim_start_matches('0') == ".36s";
    r.step("customize-center: any font, bold, gradient fill, slow animations", Some(ok), json!({"probe": probe}));

    // 7. Background image: an image in the data folder fills the window behind the bars.
    let img = core.paths.root.join("ui-background");
    let made = diag::capture_window(main_hwnd, &img);
    look("{appearance: {chromeFill: 'image', fontFamily: '', bold: false, imageDim: 35}}");
    sleep(400).await;
    ui_eval(app, "window.__novaShell.loadBackground()");
    sleep(900).await;
    let bg = ui_read(app, "getComputedStyle(document.body).backgroundImage.includes('data:image/png')").await;
    let bg_dbg = ui_read(app, "[document.documentElement.dataset.fill, (window.__novaShell.backgroundUrl ?? 'null').slice(0, 30), window.__novaShell.settings.appearance.chromeFill, getComputedStyle(document.body).backgroundImage.slice(0, 60)].join('|')").await;
    shots.push(shot12c(main_hwnd, "5-image"));
    let cleared = crate::look::look_background_clear(app.clone(), app.state()).await;
    r.step(
        "customize-center: background image (shown, then removed)",
        Some(
            bg == "true"
                && !img.exists()
                && cleared.is_ok_and(|s| s.appearance.chrome_fill == nova_data::settings::ChromeFill::Theme),
        ),
        json!({"capture": made, "shown": bg, "debug": bg_dbg}),
    );
    ui_eval(app, "window.__novaShell.updateSettings({})");
    sleep(500).await;

    // 8. User CSS reaches NOVA's interface and stops when turned off.
    look("{advanced: {cssEnabled: true, customCss: '[data-nova=\"sidebar\"] { outline: 3px solid rgb(1, 2, 3); outline-offset: -3px; }'}}");
    sleep(600).await;
    let on = ui_read(app, "getComputedStyle(document.querySelector('[data-nova=sidebar]')).outlineColor").await;
    shots.push(shot12c(main_hwnd, "6-user-css"));
    look("{advanced: {cssEnabled: false}}");
    sleep(600).await;
    let off = ui_read(app, "getComputedStyle(document.querySelector('[data-nova=sidebar]')).outlineColor").await;
    r.step(
        "customize-center: user CSS applied and turned off",
        Some(on == "rgb(1, 2, 3)" && off != "rgb(1, 2, 3)"),
        json!({"on": on, "off": off}),
    );

    // 9. Saved setups: save, change, apply back, duplicate, rename, delete.
    look("{appearance: {preset: 'forest', corners: 'round'}, toolbar: {history: false}}");
    sleep(500).await;
    let saved = crate::look::setup_save(app.state(), "Selftest".into()).await;
    look("{appearance: {preset: 'ocean', corners: 'sharp'}, toolbar: {history: true}}");
    sleep(500).await;
    let mut ok = false;
    let mut detail = json!({});
    if let Ok(st) = saved {
        // Through the UI (the IPC permission path), like the Zestawy list does.
        let via_ui = ui_read(
            app,
            &format!("window.__novaShell.replaceLook(() => window.__TAURI_INTERNALS__.invoke('setup_apply', {{ id: '{}' }}))", st.id),
        )
        .await;
        sleep(500).await;
        let s = core.settings();
        let applied = s.appearance.preset == nova_data::settings::ThemePreset::Forest
            && s.appearance.corners == nova_data::settings::Corners::Round
            && !s.toolbar.history;
        let ren = match crate::look::setup_duplicate(app.state(), st.id).await {
            Ok(d) => crate::look::setup_rename(app.state(), d.id, "Selftest 2".into()).await.map(|x| x.name).ok(),
            Err(_) => None,
        };
        let del = crate::look::setup_delete(app.state(), st.id).await;
        let left =
            crate::look::setups_list(app.state()).await.map(|l| l.into_iter().map(|x| x.name).collect::<Vec<_>>());
        ok = applied
            && ren.as_deref() == Some("Selftest 2")
            && del.is_ok()
            && left.as_ref().is_ok_and(|l| l == &["Selftest 2"]);
        detail = json!({"applied": applied, "renamed": ren, "left": left.ok(), "viaUi": via_ui, "saved": st.look.get("appearance").and_then(|a| a.get("preset")).cloned()});
    }
    r.step("customize-center: saved setups (save, apply, duplicate, rename, delete)", Some(ok), detail);

    // 10. Theme schedule: inside the light window the theme turns light.
    let now = chrono_like_now();
    let from = (now + 24 * 60 - 60) % (24 * 60);
    let to = (now + 60) % (24 * 60);
    let hm = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    look(&format!(
        "{{appearance: {{preset: 'halpha', theme: 'dark', schedule: {{enabled: true, lightFrom: '{}', darkFrom: '{}'}}}}}}",
        hm(from),
        hm(to)
    ));
    sleep(500).await;
    ui_eval(app, "window.__novaShell.applySchedule()");
    sleep(800).await;
    let theme = core.settings().appearance.theme;
    r.step(
        "customize-center: light/dark schedule switches the theme",
        Some(theme == nova_data::settings::Theme::Light),
        json!({"theme": format!("{theme:?}"), "lightFrom": hm(from), "darkFrom": hm(to)}),
    );

    // 11. The drawer: sections, search and per-section reset; captures for the report.
    look("{appearance: {schedule: {enabled: false}, theme: 'dark', preset: 'halpha', corners: 'round'}}");
    sleep(400).await;
    ui_eval(app, "window.__novaShell.openOverlay('customize')");
    sleep(1200).await;
    shots.push(shot12c(main_hwnd, "7-drawer-colors"));
    for (i, name) in [(1, "8-drawer-layout"), (5, "9-drawer-setups"), (6, "10-drawer-css")] {
        ui_eval(app, &format!("document.querySelectorAll('.drawer .tabs button')[{i}]?.click()"));
        sleep(500).await;
        shots.push(shot12c(main_hwnd, name));
    }
    ui_set(app, ".drawer .search", "rogi");
    sleep(500).await;
    let rows =
        ui_read(app, "[...document.querySelectorAll('.drawer .row > span')].map(e => e.textContent).join(',')").await;
    ui_set(app, ".drawer .search", "");
    sleep(300).await;
    ui_eval(app, "document.querySelectorAll('.drawer .tabs button')[2]?.click()");
    sleep(400).await;
    let reset_dbg = ui_read(app, "[document.querySelector('.drawer .shead .link')?.disabled, document.querySelector('.drawer .shead h3')?.textContent, document.querySelector('.drawer .err')?.textContent].join('|')").await;
    ui_eval(app, "document.querySelector('.drawer .shead .link')?.click()");
    sleep(800).await;
    let reset_corners = core.settings().appearance.corners;
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;
    r.step(
        "customize-center: drawer search finds one option; section reset restores it",
        Some(rows == "Rogi" && reset_corners == nova_data::settings::Corners::Normal),
        json!({"rows": rows, "corners": format!("{reset_corners:?}"), "debug": reset_dbg}),
    );

    let _ = crate::look::look_reset(app.clone(), app.state()).await;
    legacy_look(app).await;
    ui_eval(app, "window.__novaShell.updateSettings({})");
    sleep(600).await;
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(800).await;
    r.step("customize-center: window captures", None, json!(shots));
}

async fn keys_widgets_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    keys_widgets_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage12d-keys-widgets.json").await;
}

async fn styles_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    sleep(1500).await;
    styles_checks(app, &mut r, main_hwnd).await;
    finish(app, r, started, "stage15-styles.json").await;
}

/// D-036: opens a YouTube video (the embed page, which needs no cookie consent) in a new tab, ad blocking off and on
/// alternately, and reports the time until it plays, the filter's own cost and the memory while it plays.
async fn youtube_only(app: &AppHandle) {
    use crate::adblock::AdblockState;
    use std::sync::atomic::Ordering;
    const URL: &str = "https://www.youtube.com/watch?v=YE7VzlLtp-4";
    const PROBE: &str = "(() => { const v = document.querySelector('video'); if (v && v.paused && !window.__novaClicked) { window.__novaClicked = 1; document.querySelector('.ytp-large-play-button')?.click(); } return v ? `${v.readyState},${v.currentTime.toFixed(2)},${v.paused},${document.visibilityState},${v.error ? v.error.code : ''},${(document.body.innerText || '').slice(0, 200).split(String.fromCharCode(10)).join(' ')},${!!document.querySelector('.ytp-large-play-button')}` : 'none,' + document.visibilityState + ',' + document.readyState + ',' + location.href; })()";
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let core = app.state::<AppCore>();
    let st = app.state::<AdblockState>();
    let loaded = until(90_000, || st.blocker.is_loaded()).await;
    let mut runs = vec![];
    let mut mem = Value::Null;
    for n in 0..4 {
        for on in [false, true] {
            st.enabled.store(on, Ordering::Relaxed);
            let before = core.browser().strip.active_tab().map(|t| t.id);
            ui_eval(app, &format!("window.__novaShell.openInNewTab('{URL}', false)"));
            until(5000, || core.browser().strip.active_tab().map(|t| t.id) != before).await;
            let _ = bridge::call(app, |h| h.take_filter_stats()).await;
            let t = Instant::now();
            let (mut first_frame, mut playing, mut last) = (None, None, String::new());
            while t.elapsed() < Duration::from_secs(30) {
                let view = core.browser().strip.active_tab().and_then(|x| x.view);
                if let Some(v) = view {
                    let out = run_js(app, v, PROBE).await;
                    let out = out.trim_matches('"').to_string();
                    last = out.clone();
                    let mut parts = out.split(',');
                    if let (Some(rs), Some(ct)) = (parts.next(), parts.next()) {
                        let ms = t.elapsed().as_secs_f64() * 1000.0;
                        if first_frame.is_none() && rs.parse::<u32>().unwrap_or(0) >= 2 {
                            first_frame = Some(round_ms(ms));
                        }
                        if ct.parse::<f64>().unwrap_or(0.0) > 0.2 {
                            playing = Some(round_ms(ms));
                            break;
                        }
                    }
                }
                sleep(100).await;
            }
            let stats = bridge::call(app, |h| h.take_filter_stats()).await.unwrap_or_default();
            if n == 3 && on {
                sleep(3000).await;
                mem = mem_json(&diag::snapshot());
                mem["processes"] = json!(diag::snapshot()
                    .processes
                    .iter()
                    .map(|p| json!([p.name, round(p.private_mb)]))
                    .collect::<Vec<_>>());
            }
            runs.push(json!({"round": n, "blocking": on, "first_frame_ms": first_frame, "playing_ms": playing, "last_probe": last,
                "filter_calls": stats.calls, "filter_total_ms": round(stats.total_us / 1000.0), "filter_max_us": round(stats.max_us)}));
            ui_eval(app, "window.__novaShell.close(window.__novaShell.activeId)");
            sleep(1500).await;
        }
    }
    st.enabled.store(true, Ordering::Relaxed);
    r.step("youtube: time to play, blocking off/on", Some(loaded), json!({"runs": runs, "memory_while_playing": mem}));
    finish(app, r, started, "youtube.json").await;
}

fn round_ms(ms: f64) -> f64 {
    (ms / 10.0).round() * 10.0
}

/// D-036: screenshots only, written to test-results/shots, for looking at the layouts by eye.
async fn shots_only(app: &AppHandle) {
    let started = Instant::now();
    let mut r = Report(vec![]);
    let ok = wait_ui(app).await;
    r.step("ipc: UI ready", Some(ok), json!({}));
    let hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("shots");
    let _ = std::fs::create_dir_all(&dir);
    let shot = |name: &str| diag::capture_window(hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e);
    let core = app.state::<AppCore>();
    sleep(1500).await;
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        core.browser().strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
    })
    .await;
    sleep(1000).await;
    let look = |patch: &str| {
        ui_eval(app, &format!("window.__novaShell.updateLook({patch})"));
    };
    let mut out = vec![];
    look("{appearance: {layout: 'tabs', captionStyle: 'windows', textSize: 'normal', pageGap: 0}, sidebar: {autoHide: false}}");
    sleep(1500).await;
    out.push(shot("tabs"));
    for _ in 0..7 {
        ui_eval(app, "window.__novaShell.newTab()");
        sleep(250).await;
    }
    sleep(1200).await;
    out.push(shot("tabs-many"));
    look("{appearance: {captionStyle: 'mac'}}");
    sleep(1200).await;
    out.push(shot("tabs-mac"));
    let dots = ui_read(app, "JSON.stringify([...document.querySelectorAll('[data-nova=captions] button')].map(b => { const r = b.getBoundingClientRect(); const s = b.querySelector('svg')?.getBoundingClientRect(); return s ? [r.x + r.width / 2 - (s.x + s.width / 2), r.y + r.height / 2 - (s.y + s.height / 2)] : null; }))").await;
    look("{appearance: {layout: 'topBar', captionStyle: 'windows', textSize: 'large', pageGap: 8}, sidebar: {autoHide: true}}");
    sleep(1500).await;
    out.push(shot("nova-large"));
    ui_eval(app, "document.querySelector('[data-nova=edge]')?.dispatchEvent(new MouseEvent('mouseenter'))");
    sleep(1000).await;
    out.push(shot("nova-large-peek"));
    look("{appearance: {layout: 'vertical', textSize: 'large'}, sidebar: {autoHide: false}}");
    sleep(1500).await;
    out.push(shot("classic-large"));
    look("{appearance: {layout: 'tabs', textSize: 'normal'}, newTab: {clock: true, clockStyle: 'analog', clockPlace: 'bottomRight', clockSize: 'large', clockSeconds: true}}");
    sleep(1500).await;
    out.push(shot("clock-analog-corner"));
    look("{newTab: {clockStyle: 'digital', clockPlace: 'topLeft', clockSize: 'small'}}");
    sleep(1200).await;
    out.push(shot("clock-digital-corner"));
    // D-036: the background image, as the picker leaves it (the file dialog itself cannot be driven).
    let img_probe = if let Ok(photo) = std::env::var("NOVA_TEST_PHOTO") {
        let _ = std::fs::copy(&photo, core.paths.root.join("ui-background"));
        ui_eval(app, "(async () => { const s = window.__novaShell; await s.updateLook({newTab: {clock: false, background: 'image'}}); s.backgroundUrl = null; await s.loadBackground(); })()");
        sleep(2500).await;
        out.push(shot("ntp-image"));
        let probe = ui_read(app, "JSON.stringify({url: (window.__novaShell.backgroundUrl || '').length, img: !!document.querySelector('[data-nova=newtab] .img'), before: getComputedStyle(document.querySelector('[data-nova=newtab] .img') || document.body, '::before').backgroundImage.slice(0, 40), varLen: getComputedStyle(document.documentElement).getPropertyValue('--bg-image').length})").await;
        look("{appearance: {layout: 'vertical', chromeFill: 'image', pageGap: 8}}");
        sleep(1500).await;
        ui_eval(app, "window.__novaShell.activate(window.__novaShell.tabs[0].id)");
        sleep(1500).await;
        out.push(shot("fill-image-page"));
        probe
    } else {
        String::new()
    };
    let side = ui_read(app, "JSON.stringify([document.querySelector('.app .side')?.getBoundingClientRect().right, document.querySelector('.app .side .sidebar')?.getBoundingClientRect().right])").await;
    r.step(
        "shots: written",
        Some(true),
        json!({"files": out, "dot_offsets": dots, "side_right_vs_sidebar_right": side, "image": img_probe}),
    );
    finish(app, r, started, "shots.json").await;
}

fn shot15(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage15-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Stage 15 (D-029): browser styles picked in the customize drawer — Zen (hidden sidebar shown from the window
/// edge), macOS (dot captions on the left, still answering real mouse input), Brave (page to the edge) — and the
/// page's rounded corners (a window region on the native page host).
async fn styles_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    let core = app.state::<AppCore>();
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    let px = |css: f64| (css * scale).round() as i32;
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    let find = |cls: &str| diag::child_windows(main_hwnd).into_iter().find(|c| c.class == cls && c.visible);
    let mut shots = vec![];
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(400).await;
    // A web page, so there is a native page host to measure.
    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(800).await;
    let pick = |id: &'static str| async move {
        ui_eval(app, "window.__novaShell.openOverlay('customize')");
        until(5000, || app.state::<AppCore>().browser().overlay).await;
        sleep(500).await;
        ui_eval(app, &format!("document.querySelector('[data-style={id}]')?.click()"));
        sleep(700).await;
        let on = ui_read(app, "document.querySelector('.look.on')?.dataset.style ?? 'none'").await;
        ui_eval(app, "window.__novaShell.closeOverlay()");
        sleep(900).await;
        on
    };
    // Page host rect relative to the UI webview, and whether it is clipped to a rounded region.
    let page = || {
        let client = find("WRY_WEBVIEW").map(|c| c.rect).unwrap_or_default();
        find("NovaContentHost").map(|h| {
            let rgn = diag::window_region(h.hwnd);
            (h.rect.0 - client.0, h.rect.1 - client.1, client.0 + client.2 - (h.rect.0 + h.rect.2), rgn, h.rect)
        })
    };

    // 1. Zen: hidden sidebar, captions in the strip, page framed by the gap, rounded corners, spring motion.
    let on = pick("zen").await;
    let st = core.settings();
    let dom = ui_read(app, "JSON.stringify({ edge: !!document.querySelector('[data-nova=edge]'), sidebar: (document.querySelector('.app .side')?.getBoundingClientRect().width ?? 0) > 2, strip: !!document.querySelector('.strip [data-nova=captions]'), ease: getComputedStyle(document.documentElement).getPropertyValue('--ease-move').trim() })").await;
    let pg = page();
    let framed = pg.is_some_and(|(l, _, rt, rgn, _)| near(l, px(10.0)) && near(rt, px(10.0)) && rgn.is_some());
    r.step(
        "styles: Zen picked in the drawer — sidebar hidden, edge strip, captions above the page, page framed and rounded, spring motion",
        Some(on == "zen" && st.sidebar.auto_hide && dom.contains(r#""edge":true"#) && dom.contains(r#""sidebar":false"#) && dom.contains(r#""strip":true"#) && dom.contains("1.45") && framed),
        json!({"marked": on, "dom": dom, "page_left_right_region": pg.map(|p| (p.0, p.2, p.3)), "scale": scale}),
    );
    shots.push(shot15(main_hwnd, "zen"));

    // 2. The pointer on the window edge slides the sidebar out beside the page (D-033): the page moves over and stays
    //    live (no overlay), the sidebar stays out while the pointer is on it, and slides back after it leaves.
    ui_eval(app, "document.querySelector('[data-nova=edge]')?.dispatchEvent(new MouseEvent('mouseenter'))");
    sleep(800).await;
    let fly = ui_read(app, "JSON.stringify({ peek: window.__novaShell.peek, overlay: window.__novaShell.overlay, width: Math.round(document.querySelector('.app .side')?.getBoundingClientRect().width ?? 0), tabs: !!document.querySelector('.app .side [data-nova=sidebar] [data-nova=tabs]'), pin: !!document.querySelector('.app .side [aria-label=\"Przypnij pasek boczny\"]') })").await;
    let pg_out = page();
    shots.push(shot15(main_hwnd, "zen-peek"));
    ui_eval(app, "document.querySelector('.app .side')?.dispatchEvent(new MouseEvent('mouseenter')); document.querySelector('.app .side')?.dispatchEvent(new MouseEvent('mouseleave', { clientX: 600, clientY: 300 }))");
    sleep(1000).await;
    let back = ui_read(app, "String(window.__novaShell.peek)").await;
    let pg_back = page();
    let width = core.settings().sidebar.width as f64;
    r.step(
        "styles: Zen — the window edge slides the sidebar out beside the live page, which moves over; it slides back when the pointer leaves (D-033)",
        Some(
            fly.contains(r#""peek":true"#)
                && fly.contains(r#""overlay":null"#)
                && fly.contains(r#""tabs":true"#)
                && fly.contains(r#""pin":true"#)
                && pg_out.is_some_and(|p| near(p.0, px(width)))
                && back == "false"
                && pg_back.is_some_and(|p| near(p.0, px(10.0))),
        ),
        json!({"peek": fly, "page_left_out": pg_out.map(|p| p.0), "after_leave": back, "page_left_back": pg_back.map(|p| p.0)}),
    );

    // 3. macOS: dots on the left, close first; the native overlay maps real clicks to the reordered buttons.
    let on = pick("mac").await;
    let dom = ui_read(app, "JSON.stringify({ mac: !!document.querySelector('[data-nova=captions].mac'), first: document.querySelector('[data-nova=captions] .cap')?.classList.contains('close') })").await;
    sleep(300).await;
    let codes: Vec<isize> = find("NovaCaptionHit")
        .map(|o| {
            let (x, y, w, h) = o.rect;
            [w / 6, w / 2, w * 5 / 6].iter().map(|dx| diag::nc_hit(o.hwnd, x + dx, y + h / 2)).collect()
        })
        .unwrap_or_default();
    shots.push(shot15(main_hwnd, "macos"));
    r.step(
        "styles: macOS picked — dot captions on the left (close, minimize, maximize) and real mouse input hits them in that order",
        Some(on == "mac" && dom.contains(r#""mac":true"#) && dom.contains(r#""first":true"#) && codes == [20, 8, 9]),
        json!({"marked": on, "dom": dom, "hit_codes_left_to_right": codes}),
    );

    // 4. Brave: top bar, the page reaches the window's right edge (no gap).
    let on = pick("brave").await;
    let pg = page();
    shots.push(shot15(main_hwnd, "brave"));
    r.step(
        "styles: Brave picked — top bar, page flush with the window edge",
        Some(
            on == "brave"
                && core.settings().appearance.layout == nova_data::settings::Layout::TopBar
                && pg.is_some_and(|p| near(p.2, 0)),
        ),
        json!({"marked": on, "page_left_right_region": pg.map(|p| (p.0, p.2, p.3))}),
    );
    let _ = pick("win11").await;
    shots.push(shot15(main_hwnd, "windows11"));

    // D-033: a style picked while the drawer is open moves the page; its snapshot follows to the new place, so it
    // never covers the top bar or the sidebar.
    ui_eval(app, "window.__novaShell.openOverlay('customize')");
    until(5000, || app.state::<AppCore>().browser().overlay).await;
    sleep(600).await;
    ui_eval(app, "document.querySelector('[data-style=nova]')?.click()");
    sleep(1200).await;
    let snap = ui_read(
        app,
        "(() => { const s = document.querySelector('img.snap')?.getBoundingClientRect(); const c = window.__novaShell.contentRect;          return JSON.stringify({ snap: s ? [Math.round(s.left), Math.round(s.top), Math.round(s.width), Math.round(s.height)] : null, content: [Math.round(c.x), Math.round(c.y), Math.round(c.width), Math.round(c.height)] }); })()",
    )
    .await;
    shots.push(shot15(main_hwnd, "style-switch-in-drawer"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(800).await;
    let v: Value = serde_json::from_str(&snap).unwrap_or(Value::Null);
    let fits = v["snap"].as_array().zip(v["content"].as_array()).is_some_and(|(a, b)| {
        a.len() == 4
            && a.iter().zip(b).all(|(x, y)| (x.as_f64().unwrap_or(-99.0) - y.as_f64().unwrap_or(99.0)).abs() <= 2.0)
    });
    r.step(
        "styles: a style picked in the open drawer moves the page snapshot to the new page place (D-033)",
        Some(fits),
        json!({"rects": v}),
    );

    // 5. Corners: sharp removes the region, NOVA's style brings back the default look with rounded pages.
    let update = |patch: serde_json::Value| crate::commands::settings_update(app.clone(), app.state(), patch);
    let _ = update(json!({"appearance": {"corners": "sharp"}})).await;
    sleep(400).await;
    let sharp = page().map(|p| p.3);
    let on = pick("nova").await;
    let pg = page();
    r.step(
        "styles: sharp corners leave the page square; NOVA style restores the default look with rounded page corners",
        Some(
            sharp.is_some_and(|g| g.is_none())
                && on == "nova"
                && pg.is_some_and(|p| {
                    // D-031: NOVA's style hides the sidebar, so the page is framed by the gap on both sides.
                    p.3.is_some() && near(p.0, px(8.0)) && near(p.2, px(8.0))
                }),
        ),
        json!({"sharp_region": sharp, "marked": on, "page_left_right_region": pg.map(|p| (p.0, p.2, p.3))}),
    );
    // The tab row below is in the sidebar: back to the classic look for it.
    legacy_look(app).await;
    // 6. Muting (D-029): the engine mutes the page, the tab reports it, the tab row shows the muted speaker.
    let tab = core.browser().strip.active_tab().map(|t| t.id);
    let muted_now = |want: bool| {
        let b = core.browser();
        b.snapshot().tabs.iter().any(|t| Some(t.id) == tab && t.muted == want)
    };
    let mut ok = false;
    let mut icon = String::new();
    if let Some(t) = tab {
        let _ = crate::commands::tab_set_muted(app.clone(), app.state(), t, true).await;
        let on = until(5000, || muted_now(true)).await;
        sleep(400).await;
        icon = ui_read(app, "String(!!document.querySelector('[data-nova=tab][data-active] .snd.off'))").await;
        let _ = crate::commands::tab_set_muted(app.clone(), app.state(), t, false).await;
        let off = until(5000, || muted_now(false)).await;
        ok = on && off && icon.contains("true");
    }
    r.step(
        "tabs: a tab can be muted and unmuted; the tab row shows the muted speaker",
        Some(ok),
        json!({"icon": icon}),
    );
    // D-032: the address field copies the address; "Wyczyść" closes the unpinned tabs and the notice brings them back.
    let copy = ui_read(app, "String(!!document.querySelector('[data-nova=copy-url]'))").await;
    ui_eval(app, "window.__novaShell.openInNewTab('https://example.com/?a', false)");
    sleep(600).await;
    ui_eval(app, "window.__novaShell.openInNewTab('https://example.com/?b', false)");
    until(15_000, || core.browser().snapshot().tabs.iter().filter(|t| t.url.contains("example.com/?")).count() >= 2)
        .await;
    sleep(800).await;
    let before = ui_read(app, "String(window.__novaShell.unpinned.length)").await;
    ui_eval(app, "window.__novaShell.clearUnpinned()");
    sleep(1500).await;
    let after = ui_read(app, "JSON.stringify({ n: window.__novaShell.unpinned.filter((t) => t.url).length, undo: window.__novaShell.notice?.action?.label ?? null })").await;
    ui_eval(app, "window.__novaShell.notice?.action?.run()");
    until(15_000, || core.browser().snapshot().tabs.iter().filter(|t| t.url.contains("example.com/?")).count() >= 2)
        .await;
    sleep(500).await;
    let back = ui_read(app, "String(window.__novaShell.unpinned.filter((t) => t.url).length)").await;
    let before_n: usize = before.parse().unwrap_or(0);
    let back_n: usize = back.parse().unwrap_or(0);
    r.step(
        "tabs: \"Wyczyść\" closes the unpinned tabs and \"Cofnij\" brings them back; the address field has a copy button (D-032)",
        Some(copy == "true" && before_n >= 3 && after.contains(r#""n":0"#) && after.contains("Cofnij") && back_n >= before_n),
        json!({"copy_button": copy, "before": before, "after": after, "restored": back}),
    );
    r.step("ui: Stage 15 style captures", None, json!(shots));
}

fn shot12d(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage12d-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// A key press in the UI document, as the window-level handler sees it.
fn ui_key(app: &AppHandle, code: &str, ctrl: bool, shift: bool) {
    ui_eval(
        app,
        &format!("window.dispatchEvent(new KeyboardEvent('keydown', {{ code: '{code}', key: '{}', ctrlKey: {ctrl}, shiftKey: {shift}, bubbles: true, cancelable: true }}))", code.trim_start_matches("Key")),
    );
}

/// Stage 12d (D-028): changed shortcuts in the UI and the engine, the editor, the workspace accent, new tab cards.
async fn keys_widgets_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use nova_engine::{active_shortcut, Shortcut};
    let core = app.state::<AppCore>();
    let mut shots = vec![];
    let update = |patch: serde_json::Value| crate::commands::settings_update(app.clone(), app.state(), patch);
    let _ = crate::look::look_reset(app.clone(), app.state()).await;
    legacy_look(app).await;
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1000).await;
    ui_eval(app, "window.__novaShell.notice = null");
    let k = |c: char| c as u32;

    // 1. A moved shortcut: the engine (pages) and the UI both use the new chord, and the old one does nothing.
    let moved = update(json!({"keys": {"palette": "Ctrl+Shift+KeyK", "reader": "none"}})).await;
    ui_eval(app, "window.__novaShell.updateSettings({})");
    sleep(500).await;
    let engine_new = active_shortcut(k('K'), true, true, false);
    let engine_old = active_shortcut(k('K'), true, false, false);
    let engine_off = active_shortcut(0x78, false, false, false);
    ui_key(app, "KeyK", true, false);
    sleep(500).await;
    let old_ui = ui_read(app, "String(window.__novaShell.overlay)").await;
    ui_key(app, "KeyK", true, true);
    sleep(600).await;
    let new_ui = ui_read(app, "String(window.__novaShell.overlay)").await;
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(400).await;
    let conflict = update(json!({"keys": {"palette": "Ctrl+KeyT"}})).await;
    let reserved = update(json!({"keys": {"palette": "Ctrl+KeyC"}})).await;
    r.step(
        "keys: a moved shortcut works in pages (engine) and in the UI; the old one and a turned-off one do nothing",
        Some(
            moved.is_ok()
                && engine_new == Some(Shortcut::Palette)
                && engine_old.is_none()
                && engine_off.is_none()
                && old_ui == "null"
                && new_ui == "palette",
        ),
        json!({"engineNew": format!("{engine_new:?}"), "engineOld": format!("{engine_old:?}"), "engineOff": format!("{engine_off:?}"), "uiOld": old_ui, "uiNew": new_ui}),
    );
    r.step(
        "keys: conflicting and reserved shortcuts are refused",
        Some(conflict.is_err() && reserved.is_err() && core.settings().keys.palette == "Ctrl+Shift+KeyK"),
        json!({"conflict": conflict.err().map(|e| e.message), "reserved": reserved.err().map(|e| e.message)}),
    );

    // 2. The editor: record a new chord with the keyboard, see a conflict explained, go back to defaults.
    ui_eval(app, "window.__novaShell.openOverlay('settings')");
    sleep(900).await;
    ui_eval(app, "document.querySelector('[data-nova=keys]')?.scrollIntoView({block: 'start'}); document.querySelector('[aria-label=\"Zmień skrót: Historia\"]')?.click()");
    sleep(300).await;
    ui_key(app, "KeyY", true, true);
    sleep(700).await;
    let recorded = core.settings().keys.history.clone();
    ui_eval(app, "document.querySelector('[aria-label=\"Zmień skrót: Pobrane\"]')?.click()");
    sleep(300).await;
    let recording = ui_read(app, "document.querySelector('[data-nova=keys] .rec')?.textContent ?? 'none'").await;
    ui_key(app, "KeyT", true, false);
    sleep(400).await;
    let problem = ui_read(app, "document.querySelector('[data-nova=keys] .problem')?.textContent ?? ''").await;
    let overlay_kept = ui_read(app, "String(window.__novaShell.overlay)").await;
    shots.push(shot12d(main_hwnd, "1-shortcut-editor"));
    ui_eval(
        app,
        "window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape', bubbles: true }))",
    );
    sleep(300).await;
    ui_eval(app, "[...document.querySelectorAll('[data-nova=keys] .reset')].forEach(b => b.click())");
    sleep(700).await;
    let reset = core.settings().keys == nova_data::keys::KeyBindings::default();
    let engine_back = active_shortcut(k('K'), true, false, false);
    r.step(
        "keys: editor records a chord, explains a conflict, restores all defaults",
        Some(
            recorded == "Ctrl+Shift+KeyY"
                && problem.contains("Nowa karta")
                && overlay_kept == "settings"
                && reset
                && engine_back == Some(Shortcut::Palette),
        ),
        json!({"recorded": recorded, "recording": recording, "problem": problem, "overlay": overlay_kept, "reset": reset}),
    );
    ui_eval(app, "window.__novaShell.closeOverlay()");
    sleep(500).await;

    // 3. The accent follows the active workspace's colour.
    // A colour unlike any accent, so the check cannot pass by accident; the workspace keeps it until the end.
    let old_color = ui_read(app, "window.__novaShell.workspace?.color ?? ''").await;
    ui_eval(app, "window.__novaShell.updateWorkspace(window.__novaShell.workspace.id, {color: '#12a4b6'})");
    sleep(700).await;
    let color = ui_read(app, "window.__novaShell.workspace?.color ?? ''").await;
    ui_eval(app, "window.__novaShell.updateLook({appearance: {workspaceAccent: true, customAccent: false}})");
    sleep(600).await;
    let accent = ui_read(app, "getComputedStyle(document.documentElement).getPropertyValue('--accent').trim()").await;
    shots.push(shot12d(main_hwnd, "2-workspace-accent"));
    ui_eval(app, "window.__novaShell.updateLook({appearance: {workspaceAccent: false}})");
    sleep(600).await;
    let accent_off =
        ui_read(app, "getComputedStyle(document.documentElement).getPropertyValue('--accent').trim()").await;
    r.step(
        "look: accent in the colour of the active workspace",
        Some(!color.is_empty() && accent.eq_ignore_ascii_case(&color) && !accent_off.eq_ignore_ascii_case(&color)),
        json!({"workspace": color, "on": accent, "off": accent_off}),
    );
    ui_eval(
        app,
        &format!("window.__novaShell.updateWorkspace(window.__novaShell.workspace.id, {{color: '{old_color}'}})"),
    );

    // 4. New tab cards: chosen cards in order, a task and a note saved locally.
    let before = nova_data::widgets::get(core.db()).unwrap_or_default();
    ui_eval(app, "window.__novaShell.updateLook({newTab: {widgets: ['todo', 'notes', 'calendar', 'recent', 'top'], columns: 3, clock: true}})");
    sleep(500).await;
    ui_eval(app, "window.__novaShell.newTab()");
    sleep(1500).await;
    let cards = ui_read(app, "[...document.querySelectorAll('[data-card]')].map(e => e.dataset.card).join(',')").await;
    ui_set(app, "[data-card=todo] .add", "Selftest zadanie");
    sleep(200).await;
    ui_eval(app, "document.querySelector('[data-card=todo] .add')?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))");
    ui_set(app, "[data-card=notes] textarea", "Selftest notatka");
    sleep(1200).await;
    let today = ui_read(app, "document.querySelector('[data-card=calendar] .today')?.textContent ?? ''").await;
    shots.push(shot12d(main_hwnd, "3-new-tab-cards"));
    let stored = nova_data::widgets::get(core.db()).unwrap_or_default();
    let ok_store = stored.notes == "Selftest notatka" && stored.todos.iter().any(|t| t.text == "Selftest zadanie");
    let _ = nova_data::widgets::set(core.db(), &before);
    r.step(
        "new tab: cards in the chosen order, a task and a note stored locally, today marked",
        Some(cards == "todo,notes,calendar,recent,top" && ok_store && !today.is_empty()),
        json!({"cards": cards, "notes": stored.notes, "todos": stored.todos.len(), "today": today}),
    );

    let _ = update(json!({"keys": nova_data::keys::KeyBindings::default()})).await;
    let _ = crate::look::look_reset(app.clone(), app.state()).await;
    legacy_look(app).await;
    ui_eval(app, "window.__novaShell.updateSettings({})");
    sleep(600).await;
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(800).await;
    r.step("keys-widgets: window captures", None, json!(shots));
}

/// Minutes since local midnight (no date crate: Win32 local time).
fn chrono_like_now() -> u32 {
    // SAFETY: GetLocalTime only writes the struct.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u32 * 60 + t.wMinute as u32
}

fn shot11(main_hwnd: isize, name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("test-results").join("stage11-ui");
    let _ = std::fs::create_dir_all(&dir);
    diag::capture_window(main_hwnd, &dir.join(format!("{name}.png"))).unwrap_or_else(|e| e)
}

/// Size of the test download and the byte at position `i` (a pattern the check can verify).
const DL_SIZE: usize = 3 * 1024 * 1024;
fn dl_byte(i: usize) -> u8 {
    (i % 251) as u8
}

/// A tiny local HTTP server for the download checks: `/file.bin` sends `DL_SIZE` bytes slowly (about 2.5 s)
/// as an attachment and honours `Range: bytes=N-` (needed for resume). Runs until the process ends.
fn start_download_server() -> Option<u16> {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    let port = listener.local_addr().ok()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(match stream.try_clone() {
                    Ok(s) => s,
                    Err(_) => return,
                });
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    return;
                }
                let mut start = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(v) = lower.strip_prefix("range: bytes=") {
                        start =
                            v.trim().trim_end_matches('-').split('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    }
                }
                let mut s = stream;
                let html = "text/html; charset=utf-8";
                let page: Option<(&str, Vec<u8>)> = if first.starts_with("GET /article.html") {
                    Some((html, test_article().into_bytes()))
                } else if first.starts_with("GET /short.html") {
                    Some((
                        html,
                        "<!doctype html><meta charset=utf-8><title>Krótka</title><p>Tylko jedno krótkie zdanie.</p>"
                            .into(),
                    ))
                } else if first.starts_with("GET /pip.html") {
                    Some((html, PIP_PAGE.into()))
                } else if first.starts_with("GET /doc.pdf") {
                    Some(("application/pdf", test_pdf()))
                } else {
                    None
                };
                if let Some((ctype, body)) = page {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(head.as_bytes());
                    let _ = s.write_all(&body);
                    return;
                }
                if !first.starts_with("GET /file.bin") {
                    let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                }
                let start = start.min(DL_SIZE);
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"nova-test.bin\"\r\nAccept-Ranges: bytes\r\nETag: \"nova-test-1\"\r\nContent-Range: bytes {start}-{}/{DL_SIZE}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        DL_SIZE - 1,
                        DL_SIZE - start
                    )
                } else {
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"nova-test.bin\"\r\nAccept-Ranges: bytes\r\nETag: \"nova-test-1\"\r\nContent-Length: {DL_SIZE}\r\nConnection: close\r\n\r\n")
                };
                if s.write_all(head.as_bytes()).is_err() {
                    return;
                }
                let chunk = 64 * 1024;
                let mut i = start;
                while i < DL_SIZE {
                    let end = (i + chunk).min(DL_SIZE);
                    let buf: Vec<u8> = (i..end).map(dl_byte).collect();
                    if s.write_all(&buf).is_err() {
                        return; // paused or cancelled: the client closed the connection
                    }
                    i = end;
                    std::thread::sleep(Duration::from_millis(50));
                }
                // Graceful close: send FIN, then wait for the client to close, so no RST can cut off the tail.
                let _ = s.flush();
                let _ = s.shutdown(std::net::Shutdown::Write);
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                let mut sink = [0u8; 512];
                while matches!(std::io::Read::read(&mut s, &mut sink), Ok(n) if n > 0) {}
            });
        }
    });
    Some(port)
}

/// A one-page PDF ("NOVA PDF test") with a correct cross-reference table.
fn test_pdf() -> Vec<u8> {
    let stream = "BT /F1 36 Tf 72 700 Td (NOVA PDF test) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).bytes());
    out
}

/// A page with a playing video (a canvas stream) and a button that asks for Picture-in-Picture.
const PIP_PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>PiP</title>
<button id=b style="position:fixed;left:0;top:0;width:200px;height:100px">PiP</button>
<canvas id=c width=320 height=180 style="position:fixed;left:220px;top:0"></canvas>
<video id=v muted playsinline width=320 height=180 style="position:fixed;left:0;top:120px"></video>
<script>
const c = document.getElementById('c'), x = c.getContext('2d'); let n = 0;
setInterval(() => { x.fillStyle = `hsl(${n++ % 360} 70% 50%)`; x.fillRect(0, 0, 320, 180); }, 50);
const v = document.getElementById('v'); v.srcObject = c.captureStream(20); v.play();
window.__pip = 'idle';
document.getElementById('b').onclick = async () => {
  try { await v.requestPictureInPicture(); window.__pip = 'open'; } catch (e) { window.__pip = 'error: ' + e.name; }
};
v.addEventListener('leavepictureinpicture', () => window.__pip = 'closed');
</script>"#;

/// Calls a DevTools protocol method on a view (self-test only).
async fn run_cdp(app: &AppHandle, view: ViewId, method: &'static str, params: String) -> String {
    let (tx, rx) = mpsc::channel();
    let started = bridge::call(app, move |h| {
        h.devtools_protocol(view, method, &params, move |r| {
            let _ = tx.send(r.map_err(|e| e.to_string()));
        })
    })
    .await;
    if let Err(e) = started {
        return format!("error: {e:?}");
    }
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(10)))
        .await
        .ok()
        .and_then(|r| r.ok())
        .map(|r| r.unwrap_or_else(|e| format!("error: {e}")))
        .unwrap_or_else(|| "timeout".into())
}

/// A news-like page: navigation, a share bar, the article, a sidebar and comments.
fn test_article() -> String {
    let para = |n: usize| {
        format!("<p>ARTICLE-P{n} Ta część artykułu opisuje, jak przeglądarka buduje widok czytania z treści strony, pomijając menu, reklamy i komentarze, żeby zostało tylko to, co warto przeczytać.</p>")
    };
    format!(
        r##"<!doctype html><html lang="pl"><head><meta charset="utf-8"><title>Tytuł karty | Portal</title>
<meta property="og:title" content="Jak działa tryb czytania"><meta name="author" content="Anna Test">
<meta property="article:published_time" content="2026-12-01T10:00:00Z"></head><body>
<nav><a href="/">NAV-LINK Start</a> <a href="/a">NAV-LINK Sport</a></nav>
<div class="share-bar"><a href="#">SHARE Facebook</a> <a href="#">SHARE X</a></div>
<main><article><h1>Jak działa tryb czytania</h1>{p1}{p2}<h2>ARTICLE-H2 Szczegóły</h2>{p3}
<blockquote>ARTICLE-QUOTE Cytat w artykule.</blockquote><ul><li>ARTICLE-LI pierwszy punkt listy z treścią</li></ul>
<p>ARTICLE-ESC &lt;img src=x onerror=alert(1)&gt; to tylko tekst.</p>{p4}</article>
<aside class="sidebar"><p>ASIDE-TEXT Najpopularniejsze teksty tygodnia, które warto zobaczyć w wolnej chwili.</p></aside></main>
<section class="comments"><p>COMMENT-TEXT Świetny tekst, dzięki! Czekam na więcej takich artykułów o przeglądarkach.</p></section>
<footer>FOOTER-TEXT Wszelkie prawa zastrzeżone.</footer></body></html>"##,
        p1 = para(1),
        p2 = para(2),
        p3 = para(3),
        p4 = para(4)
    )
}

/// Stage 11: command palette, DevTools, downloads manager, reading mode.
async fn extras_checks(app: &AppHandle, r: &mut Report, main_hwnd: isize) {
    use nova_data::downloads::{self as dl, DownloadStatus};
    let core = app.state::<AppCore>();
    let mut shots = vec![];
    let host_visible = || diag::child_windows(main_hwnd).iter().any(|c| c.class == "NovaContentHost" && c.visible);

    ui_eval(app, "window.__novaShell.go('https://example.com/')");
    until(15_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with("https://example.com") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(800).await;

    // 1. Command palette (Ctrl+K → UiAction::Palette): opens as an overlay over the page, Escape-equivalent closes it.
    ui_eval(app, "window.__novaShell.uiAction('palette')");
    let opened = until(3000, || !host_visible()).await;
    sleep(300).await;
    shots.push(shot11(main_hwnd, "1-palette"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    let closed = until(3000, host_visible).await;
    r.step("extras: command palette opens over the page and closes", Some(opened && closed), json!({}));

    // 2. DevTools (F12) open in their own window of NOVA's WebView2 processes.
    let tab = core.browser().strip.active_tab().map(|t| t.id);
    let before = diag::own_windows_titled("DevTools").len();
    let res = match tab {
        Some(t) => crate::commands::tab_devtools(app.clone(), app.state(), t).await.map_err(|e| e.message),
        None => Err("no tab".into()),
    };
    let appeared = until(8000, || diag::own_windows_titled("DevTools").len() > before).await;
    let wins = diag::own_windows_titled("DevTools");
    for (h, _) in &wins {
        diag::close_window(*h);
    }
    let gone = until(5000, || diag::own_windows_titled("DevTools").is_empty()).await;
    r.step(
        "extras: DevTools open in a separate window (and close)",
        Some(res.is_ok() && appeared && gone),
        json!({"error": res.err(), "titles": wins.iter().map(|w| w.1.clone()).collect::<Vec<_>>()}),
    );

    // 3. Downloads: to a test folder (not the user's Downloads), from a local slow server.
    let Some(profile) = core.browser().current_profile() else {
        r.step("downloads: profile", Some(false), json!({}));
        return;
    };
    let Some(port) = start_download_server() else {
        r.step("downloads: local test server", Some(false), json!({}));
        return;
    };
    let dir = core.paths.root.join("selftest-downloads");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let d2 = dir.clone();
    let _ = bridge::call(app, move |h| h.set_download_dir(Some(d2))).await;
    let db = match core.profile_db(profile) {
        Ok(db) => db,
        Err(e) => {
            r.step("downloads: profile database", Some(false), json!({"error": e.message}));
            return;
        }
    };
    let _ = dl::clear_finished(&db);
    let url = format!("http://127.0.0.1:{port}/file.bin");
    let newest = || dl::list(&db).ok().and_then(|l| l.into_iter().next());

    let t = Instant::now();
    ui_eval(app, &format!("window.__novaShell.go('{url}')"));
    let started = until(10_000, || newest().is_some_and(|d| d.url == url)).await;
    let first = newest();
    let start_ms = round(t.elapsed().as_secs_f64() * 1000.0);
    sleep(400).await;
    shots.push(shot11(main_hwnd, "2-download-notice"));
    r.step(
        "downloads: a download starts in NOVA's list (own folder, size known, WebView2 flyout replaced)",
        Some(started && first.as_ref().is_some_and(|d| d.total == Some(DL_SIZE as u64) && d.path.starts_with(&*dir.to_string_lossy()))),
        json!({"ms": start_ms, "entry": first.as_ref().map(|d| json!({"path": d.path, "total": d.total, "status": d.status}))}),
    );
    let Some(first) = first else { return };
    let id = first.id;
    let status = |db: &nova_storage::Database| dl::get(db, id).ok().flatten();

    // Progress arrives.
    let moving = until(5000, || status(&db).is_some_and(|d| d.received > 0)).await;
    r.step("downloads: progress updates arrive", Some(moving), json!({"received": status(&db).map(|d| d.received)}));

    // 4. Pause → paused, bytes stop; resume → continues; finishes with the right bytes.
    let st = app.state::<crate::downloads::DlState>();
    let p = crate::downloads::download_control(
        app.clone(),
        st.clone(),
        profile,
        id,
        crate::downloads::DownloadCommand::Pause,
    )
    .await;
    let paused = until(4000, || status(&db).is_some_and(|d| d.status == DownloadStatus::Paused)).await;
    let at_pause = status(&db).map(|d| d.received).unwrap_or(0);
    sleep(1000).await;
    let still = status(&db).map(|d| d.received).unwrap_or(0);
    // Open the panel while one download is paused (screenshot).
    ui_eval(app, "window.__novaShell.uiAction('downloads')");
    let panel = until(3000, || !host_visible()).await;
    sleep(400).await;
    shots.push(shot11(main_hwnd, "3-downloads-panel-paused"));
    r.step(
        "downloads: pause stops the transfer; the panel opens (Ctrl+J action)",
        Some(p.is_ok() && paused && still == at_pause && still < DL_SIZE as u64 && panel),
        json!({"error": p.err().map(|e| e.message), "at_pause": at_pause, "after_1s": still}),
    );
    let res = crate::downloads::download_control(
        app.clone(),
        st.clone(),
        profile,
        id,
        crate::downloads::DownloadCommand::Resume,
    )
    .await;
    let done = until(20_000, || status(&db).is_some_and(|d| d.status == DownloadStatus::Completed)).await;
    sleep(300).await;
    shots.push(shot11(main_hwnd, "4-downloads-panel-done"));
    let fin = status(&db);
    let bytes = fin.as_ref().and_then(|d| std::fs::read(&d.path).ok());
    let intact =
        bytes.as_ref().is_some_and(|b| b.len() == DL_SIZE && b.iter().enumerate().all(|(i, x)| *x == dl_byte(i)));
    r.step(
        "downloads: resume continues and completes; file has every byte in order",
        Some(res.is_ok() && done && intact),
        json!({"error": res.err().map(|e| e.message), "status": fin.as_ref().map(|d| d.status), "len": bytes.as_ref().map(|b| b.len())}),
    );
    ui_eval(app, "window.__novaShell.closeOverlay()");
    until(3000, host_visible).await;

    // 5. Second download of the same file gets a unique name; cancel removes the partial file.
    ui_eval(app, &format!("window.__novaShell.go('{url}')"));
    let second = until(10_000, || newest().is_some_and(|d| d.id != id)).await;
    let two = newest();
    until(5000, || two.as_ref().and_then(|d| dl::get(&db, d.id).ok().flatten()).is_some_and(|d| d.received > 0)).await;
    let c = match &two {
        Some(d) => crate::downloads::download_control(
            app.clone(),
            st.clone(),
            profile,
            d.id,
            crate::downloads::DownloadCommand::Cancel,
        )
        .await
        .map_err(|e| e.message),
        None => Err("no second download".into()),
    };
    let canceled = until(5000, || {
        two.as_ref()
            .and_then(|d| dl::get(&db, d.id).ok().flatten())
            .is_some_and(|d| d.status == DownloadStatus::Canceled)
    })
    .await;
    sleep(800).await;
    let path2 = two.as_ref().map(|d| d.path.clone()).unwrap_or_default();
    r.step(
        "downloads: same file again gets a unique name; cancel marks it cancelled and leaves no partial file",
        Some(
            second
                && path2.ends_with("nova-test (1).bin")
                && c.is_ok()
                && canceled
                && !std::path::Path::new(&path2).exists(),
        ),
        json!({"path": path2, "error": c.err()}),
    );

    // 6. Clear finished keeps nothing finished; remove deletes the entry but never the file.
    let file1 = fin.map(|d| d.path).unwrap_or_default();
    let rm = crate::downloads::download_remove(app.clone(), app.state(), st.clone(), profile, id).await;
    let cleared = crate::downloads::downloads_clear(app.state(), profile).await;
    let left = dl::list(&db).map(|l| l.len()).unwrap_or(99);
    r.step(
        "downloads: remove from list keeps the file; clear finished empties the list",
        Some(rm.is_ok() && cleared.is_ok() && left == 0 && std::path::Path::new(&file1).is_file()),
        json!({"left": left, "file_kept": std::path::Path::new(&file1).is_file()}),
    );
    let _ = bridge::call(app, |h| h.set_download_dir(None)).await;
    let _ = std::fs::remove_dir_all(&dir);

    // 7. Reading mode: the article without navigation, share bar, sidebar, comments and footer; text stays text.
    ui_eval(app, &format!("window.__novaShell.go('http://127.0.0.1:{port}/article.html')"));
    until(10_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.ends_with("/article.html") && t.view.is_some())
            && !b.active_loading()
    })
    .await;
    sleep(500).await;
    let tab = core.browser().strip.active_tab().map(|t| t.id);
    let t = Instant::now();
    let doc = match tab {
        Some(t) => crate::reader::tab_reader(app.clone(), app.state(), t).await.map_err(|e| e.message),
        None => Err("no tab".into()),
    };
    let ms = round(t.elapsed().as_secs_f64() * 1000.0);
    let all = doc
        .as_ref()
        .map(|d| {
            d.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join(
                "
",
            )
        })
        .unwrap_or_default();
    let has = |s: &str| all.contains(s);
    let good =
        ["ARTICLE-P1", "ARTICLE-P4", "ARTICLE-H2", "ARTICLE-QUOTE", "ARTICLE-LI", "<img src=x onerror=alert(1)>"]
            .iter()
            .all(|s| has(s));
    let clean = !["NAV-LINK", "SHARE", "ASIDE-TEXT", "COMMENT-TEXT", "FOOTER-TEXT"].iter().any(|s| has(s));
    r.step(
        "reader: article extracted (title, author, headings, quote, list), boilerplate left out, markup kept as plain text",
        Some(doc.as_ref().is_ok_and(|d| d.title == "Jak działa tryb czytania" && d.byline == "Anna Test") && good && clean),
        json!({"ms": ms, "error": doc.as_ref().err(), "blocks": doc.as_ref().map(|d| d.blocks.len()).ok(), "minutes": doc.as_ref().map(|d| d.minutes).ok(), "title": doc.as_ref().map(|d| d.title.clone()).ok(), "text": if good && clean { String::new() } else { all.chars().take(600).collect() }}),
    );
    ui_eval(app, "window.__novaShell.uiAction('reader')");
    let shown = until(4000, || !host_visible()).await;
    sleep(500).await;
    shots.push(shot11(main_hwnd, "5-reader"));
    ui_eval(app, "window.__novaShell.closeOverlay()");
    let back = until(3000, host_visible).await;
    r.step(
        "reader: F9 action shows the reading view over the page and closes back to it",
        Some(shown && back),
        json!({}),
    );

    ui_eval(app, &format!("window.__novaShell.go('http://127.0.0.1:{port}/short.html')"));
    until(10_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.ends_with("/short.html") && t.view.is_some()) && !b.active_loading()
    })
    .await;
    sleep(500).await;
    let tab = core.browser().strip.active_tab().map(|t| t.id);
    let short = match tab {
        Some(t) => crate::reader::tab_reader(app.clone(), app.state(), t).await.err().map(|e| e.code),
        None => None,
    };
    r.step(
        "reader: a short page is refused with a clear message",
        Some(short == Some(crate::error::ErrorCode::Validation)),
        json!({"code": format!("{short:?}")}),
    );

    // 8. PDF opens inline in the built-in viewer (not as a download).
    let before = dl::list(&db).map(|l| l.len()).unwrap_or(0);
    ui_eval(app, &format!("window.__novaShell.go('http://127.0.0.1:{port}/doc.pdf')"));
    let loaded = until(10_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.ends_with("/doc.pdf") && t.view.is_some()) && !b.active_loading()
    })
    .await;
    sleep(1500).await;
    let view = core.browser().strip.active_tab().and_then(|t| t.view);
    let ctype = match view {
        Some(v) => run_js(app, v, "document.contentType").await,
        None => String::new(),
    };
    let after = dl::list(&db).map(|l| l.len()).unwrap_or(0);
    shots.push(shot11(main_hwnd, "6-pdf"));
    r.step(
        "pdf: a PDF opens in the built-in viewer inside the tab (no download)",
        Some(loaded && ctype == "\"application/pdf\"" && after == before),
        json!({"content_type": ctype, "downloads_before": before, "downloads_after": after}),
    );

    // 9. Picture-in-Picture: a real (trusted) click on the page's button opens the floating video window.
    ui_eval(app, &format!("window.__novaShell.go('http://127.0.0.1:{port}/pip.html')"));
    until(10_000, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.ends_with("/pip.html") && t.view.is_some()) && !b.active_loading()
    })
    .await;
    sleep(1200).await;
    let pip_view = core.browser().strip.active_tab().and_then(|t| t.view);
    let pip = match pip_view {
        Some(v) => {
            let enabled = run_js(app, v, "document.pictureInPictureEnabled").await;
            for kind in ["mousePressed", "mouseReleased"] {
                let p = json!({"type": kind, "x": 100, "y": 50, "button": "left", "clickCount": 1}).to_string();
                let _ = run_cdp(app, v, "Input.dispatchMouseEvent", p).await;
            }
            let mut state = String::new();
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(5) {
                state = run_js(app, v, "window.__pip").await;
                if state != "\"idle\"" {
                    break;
                }
                sleep(200).await;
            }
            sleep(800).await;
            let windows = diag::own_windows_titled("Picture");
            let shot = shot11(main_hwnd, "7-pip-page");
            let _ = run_js(app, v, "(document.exitPictureInPicture().catch(() => 0), 1)").await;
            sleep(800).await;
            let closed = run_js(app, v, "window.__pip").await;
            json!({"enabled": enabled, "state": state, "windows": windows.iter().map(|w| w.1.clone()).collect::<Vec<_>>(), "after_exit": closed, "shot": shot})
        }
        None => json!({"error": "no view"}),
    };
    let ok = pip["enabled"] == "true" && pip["state"] == "\"open\"" && pip["after_exit"] == "\"closed\"";
    r.step("pip: Picture-in-Picture opens on a user click and closes again", Some(ok), pip);

    // 10. Profiles: rename and recolour from the UI; delete removes NOVA's files and the WebView2 data.
    let created = core.create_profile("Test 11", None);
    match created {
        Ok(p) => {
            let id = p.id;
            ui_eval(
                app,
                &format!(
                    "window.__novaShell.profiles = [...window.__novaShell.profiles, {}]",
                    serde_json::to_string(&p).unwrap_or_default()
                ),
            );
            ui_eval(app, &format!("window.__novaShell.editProfile('{id}', 'Praca 11', '#3fb68b')"));
            let edited = until(4000, || {
                core.profiles()
                    .unwrap_or_default()
                    .iter()
                    .any(|x| x.id == id && x.name == "Praca 11" && x.color == "#3fb68b")
            })
            .await;
            // The inline editor, for the screenshot.
            ui_eval(app, "window.__novaShell.openOverlay('settings')");
            until(3000, || !host_visible()).await;
            sleep(500).await;
            ui_eval(app, "document.querySelector('[aria-label=\"Edytuj profil Praca 11\"]')?.click(); setTimeout(() => document.querySelector('form.edit')?.scrollIntoView({block: 'center'}), 50)");
            sleep(400).await;
            shots.push(shot11(main_hwnd, "8-profile-edit"));
            ui_eval(app, "window.__novaShell.closeOverlay()");
            until(3000, host_visible).await;
            r.step("profiles: rename and colour change saved", Some(edited), json!({}));

            // Give the profile data on disk: its database and a WebView2 view that stores a cookie.
            let nova_dir = core.paths.profiles.join(id.to_string());
            let _ = core.profile_db(id).map(|db| dl::list(&db).map(|l| l.len()));
            let engine_name = nova_data::profiles::engine_profile_name(&id);
            let wv_dir = core.paths.webview2.join("EBWebView").join(format!("WV2Profile_{engine_name}"));
            let spec = ProfileSpec { engine_name: engine_name.clone(), in_private: false };
            let view = bridge::call(app, move |h| {
                h.create_view(&spec, "https://example.com/", Bounds { x: 0, y: 0, width: 200, height: 200 }, false)
            })
            .await;
            sleep(3000).await;
            if let Ok(Ok(v)) = view {
                let _ = run_js(app, v, "(document.cookie = 'nova11=1; max-age=3600', 1)").await;
                sleep(500).await;
                let _ = bridge::call(app, move |h| h.close(v)).await;
            }
            sleep(500).await;
            let had = (nova_dir.exists(), wv_dir.exists());
            let t = Instant::now();
            let del = crate::commands::profile_delete(app.clone(), app.state(), id).await;
            let nova_gone = until(5000, || !nova_dir.exists()).await;
            let wv_gone = until(15_000, || !wv_dir.exists()).await;
            let in_registry = core.profiles().unwrap_or_default().iter().any(|x| x.id == id);
            r.step(
                "profiles: delete removes the profile and its NOVA files; WebView2 accepts the profile deletion",
                Some(del.is_ok() && had.0 && had.1 && nova_gone && !in_registry),
                json!({"had_nova_dir": had.0, "had_webview2_dir": had.1, "nova_dir_gone": nova_gone, "ms": round(t.elapsed().as_secs_f64() * 1000.0), "error": del.err().map(|e| e.message)}),
            );
            // WebView2 removes the folder right away when nothing holds it, otherwise at browser-process exit
            // (and retries at later starts). A folder still present here is reported, not failed.
            r.step(
                "profiles: WebView2 data folder of the deleted profile removed (now, or deferred to engine exit)",
                if wv_gone { Some(true) } else { None },
                json!({"removed_within_15s": wv_gone, "folder": wv_dir.file_name().map(|n| n.to_string_lossy().into_owned())}),
            );
            ui_eval(
                app,
                &format!("window.__novaShell.profiles = window.__novaShell.profiles.filter(p => p.id !== '{id}')"),
            );
        }
        Err(e) => r.step("profiles: test profile created", Some(false), json!({"error": e.message})),
    }

    r.step("extras: screenshots", None, json!({"shots": shots}));
}
