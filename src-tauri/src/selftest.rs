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
    tab_checks(&app, &mut r, main_hwnd).await;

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
        ("window.__novaShell.openMenu(window.__novaShell.tabs[2].id, 120, 160)", "4-tab-menu"),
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
