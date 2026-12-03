//! Debug-only automated self-test of the real app (`nova-browser --selftest`).
//! Uses a throwaway data folder; writes `test-results/stage2-selftest.json`; exits the app.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nova_engine::{Bounds, EngineEvent, ProfileSpec, ViewId};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::bridge;
use crate::core::AppCore;
use crate::diag;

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

pub async fn run(app: AppHandle) {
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
        return finish(&app, r, started).await;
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

    finish(&app, r, started).await;
}

/// Runs JS in the UI webview (fire and forget). Results are verified through native window state.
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

    // Fresh profile: vertical layout, captions above the page, sidebar 260 px.
    sleep(400).await;
    let caps = caps_rect();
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

async fn finish(app: &AppHandle, r: Report, started: Instant) {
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
    let _ = std::fs::write(dir.join("stage2-selftest.json"), serde_json::to_string_pretty(&out).unwrap_or_default());
    println!("SELFTEST DONE: {pass} pass, {fail} fail");
    app.exit(if fail == 0 { 0 } else { 1 });
}
