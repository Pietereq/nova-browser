//! Automated PoC test suite. Every number written to results/ comes from this run.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, LogicalPosition, LogicalSize};

use crate::{
    activate_tab_inner, close_tab_inner, eval, mem, on_webview, open_tab, poc_dir, state, suspend_inner, webview,
    wv2, START, TEST_EXTENSIONS,
};

struct Report {
    steps: Vec<Value>,
}

impl Report {
    fn step(&mut self, name: &str, pass: Option<bool>, detail: Value) {
        let mark = match pass {
            Some(true) => "PASS",
            Some(false) => "FAIL",
            None => "INFO",
        };
        println!("[{mark}] {name}: {detail}");
        self.steps.push(json!({"name": name, "result": mark, "detail": detail}));
    }
}

async fn sleep(ms: u64) {
    tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await.ok();
}

fn loads(app: &AppHandle, label: &str) -> u64 {
    state(app).tabs.lock().unwrap().iter().find(|t| t.label == label).map(|t| t.loads).unwrap_or(0)
}

/// Waits until the tab finished at least `n` page loads.
async fn wait_loads(app: &AppHandle, label: &str, n: u64, timeout_s: u64) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(timeout_s) {
        if loads(app, label) >= n {
            return true;
        }
        sleep(50).await;
    }
    false
}

fn last_load_ms(app: &AppHandle, label: &str) -> Option<f64> {
    state(app).last_load_ms.lock().unwrap().get(label).copied()
}

async fn snapshot_settled(settle_ms: u64) -> mem::Snapshot {
    sleep(settle_ms).await;
    mem::snapshot()
}

fn mem_json(s: &mem::Snapshot) -> Value {
    json!({
        "app_private_mb": round(s.app_private_mb),
        "engine_private_mb": round(s.engine_private_mb),
        "total_private_mb": round(s.total_private_mb),
        "app_working_set_mb": round(s.app_working_set_mb),
        "engine_working_set_mb": round(s.engine_working_set_mb),
        "engine_processes": s.engine_process_count,
    })
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Opens an extension's action popup page in a small child webview of the same profile.
pub async fn open_popup(app: &AppHandle, id: &str, profile: &str) -> Result<(String, String), String> {
    let manifest_path = poc_dir().join("extensions").join(id).join("manifest.json");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let popup = manifest["action"]["default_popup"]
        .as_str()
        .or(manifest["browser_action"]["default_popup"].as_str())
        .ok_or("extension has no action popup")?
        .to_string();
    let url = format!("chrome-extension://{id}/{}", popup.trim_start_matches('/'));
    let label = open_tab(app, &url, profile, false).await?;
    let wv = webview(app, &label)?;
    let (pos, size) = crate::content_rect(app);
    wv.set_position(LogicalPosition::new(size.width - 380.0, pos.y)).ok();
    wv.set_size(LogicalSize::new(370.0, 560.0)).ok();
    wv.show().ok();
    Ok((label, url))
}

pub async fn run(app: AppHandle) {
    let mut r = Report { steps: vec![] };
    // Clean profile data from earlier runs so results are reproducible.
    let _ = std::fs::remove_dir_all(poc_dir().join("data"));

    // Wait for the UI webview.
    for _ in 0..200 {
        if state(&app).ui_loaded_ms.lock().unwrap().is_some() {
            break;
        }
        sleep(50).await;
    }
    let ui_ms = *state(&app).ui_loaded_ms.lock().unwrap();
    r.step("startup: process start → UI webview loaded (cold profile)", ui_ms.map(|_| true), json!({"ms": ui_ms.map(round)}));
    let base = snapshot_settled(1500).await;
    r.step("memory: UI only, 0 tabs", None, mem_json(&base));

    // ---------- Navigation ----------
    let t = Instant::now();
    let a = open_tab(&app, "https://example.com/", "alpha", true).await;
    let a = match a {
        Ok(l) => l,
        Err(e) => {
            r.step("open first tab", Some(false), json!({"error": e}));
            finish(&app, r).await;
            return;
        }
    };
    let ok = wait_loads(&app, &a, 1, 30).await;
    r.step(
        "tab: create + first load example.com (new environment, cold)",
        Some(ok),
        json!({"wall_ms": round(t.elapsed().as_secs_f64()*1000.0), "nav_ms": last_load_ms(&app,&a).map(round)}),
    );

    let wv = webview(&app, &a).unwrap();
    wv.navigate("https://www.wikipedia.org/".parse().unwrap()).ok();
    let ok = wait_loads(&app, &a, 2, 30).await;
    let href = eval(&app, &a, "location.href").await.unwrap_or_default();
    r.step("nav: navigate to wikipedia.org", Some(ok && href.contains("wikipedia.org")), json!({"href": href}));

    wv.eval("history.back()").ok();
    let ok = wait_loads(&app, &a, 3, 30).await;
    let href = eval(&app, &a, "location.href").await.unwrap_or_default();
    r.step("nav: history.back()", Some(ok && href.contains("example.com")), json!({"href": href}));

    wv.eval("history.forward()").ok();
    let ok = wait_loads(&app, &a, 4, 30).await;
    let href = eval(&app, &a, "location.href").await.unwrap_or_default();
    r.step("nav: history.forward()", Some(ok && href.contains("wikipedia.org")), json!({"href": href}));

    wv.reload().ok();
    let ok = wait_loads(&app, &a, 5, 30).await;
    r.step("nav: reload", Some(ok), json!({}));

    // window.open → becomes a new tab via on_new_window
    let before = state(&app).tabs.lock().unwrap().len();
    eval(&app, &a, "window.open('https://example.org/', '_blank'); 'ok'").await.ok();
    sleep(3000).await;
    let after = state(&app).tabs.lock().unwrap().len();
    r.step("nav: window.open intercepted → new tab", Some(after == before + 1), json!({"tabs_before": before, "tabs_after": after}));
    let popup_tab = state(&app).tabs.lock().unwrap().last().map(|t| t.label.clone());
    if let Some(p) = popup_tab.filter(|_| after == before + 1) {
        close_tab_inner(&app, &p).ok();
    }
    activate_tab_inner(&app, &a).ok();

    // ---------- IPC isolation ----------
    eval(&app, &a, r#"(function(){
        window.__novaIpc = 'pending';
        try {
          const i = window.__TAURI_INTERNALS__;
          if (!i) { window.__novaIpc = 'no __TAURI_INTERNALS__ object'; return 'started'; }
          i.invoke('list_tabs').then(v => window.__novaIpc = 'LEAK: ' + JSON.stringify(v).slice(0,200))
                               .catch(e => window.__novaIpc = 'rejected: ' + String(e));
        } catch (e) { window.__novaIpc = 'threw: ' + String(e); }
        return 'started';
    })()"#).await.ok();
    sleep(2000).await;
    let ipc = eval(&app, &a, "String(window.__novaIpc) + ' | __TAURI__ global: ' + (typeof window.__TAURI__)").await.unwrap_or_default();
    r.step("security: content webview cannot call Rust commands", Some(!ipc.contains("LEAK") && !ipc.contains("pending")), json!({"observed": ipc}));

    // ---------- Profile isolation ----------
    wv.navigate("https://example.com/".parse().unwrap()).ok();
    wait_loads(&app, &a, 6, 30).await;
    eval(&app, &a, "document.cookie = 'nova_profile=alpha; max-age=3600; path=/'; localStorage.setItem('nova','alpha'); 'set'").await.ok();
    let b = open_tab(&app, "https://example.com/", "beta", true).await.unwrap_or_default();
    wait_loads(&app, &b, 1, 30).await;
    let beta_sees = eval(&app, &b, "document.cookie + '|' + localStorage.getItem('nova')").await.unwrap_or_default();
    let c = open_tab(&app, "https://example.com/", "alpha", true).await.unwrap_or_default();
    wait_loads(&app, &c, 1, 30).await;
    let alpha2_sees = eval(&app, &c, "document.cookie + '|' + localStorage.getItem('nova')").await.unwrap_or_default();
    r.step(
        "profiles: cookie+localStorage isolated between profiles, shared within a profile",
        Some(!beta_sees.contains("alpha") && alpha2_sees.contains("nova_profile=alpha") && alpha2_sees.contains("|alpha")),
        json!({"beta_sees": beta_sees, "second_alpha_tab_sees": alpha2_sees}),
    );
    close_tab_inner(&app, &b).ok();
    close_tab_inner(&app, &c).ok();
    activate_tab_inner(&app, &a).ok();

    // ---------- 1 tab / 5 tab memory ----------
    let one = snapshot_settled(4000).await;
    r.step("memory: 1 tab (wikipedia/example), profile alpha", None, mem_json(&one));

    let urls = [
        "https://en.wikipedia.org/wiki/Web_browser",
        "https://github.com/tauri-apps/tauri",
        "https://developer.mozilla.org/en-US/docs/Web/JavaScript",
        "https://news.ycombinator.com/",
    ];
    let mut labels = vec![a.clone()];
    let mut new_tab_ms = vec![];
    for u in urls {
        let t = Instant::now();
        if let Ok(l) = open_tab(&app, u, "alpha", true).await {
            let ok = wait_loads(&app, &l, 1, 45).await;
            new_tab_ms.push(json!({"url": u, "loaded": ok, "wall_ms": round(t.elapsed().as_secs_f64()*1000.0)}));
            labels.push(l);
        }
    }
    r.step("tab: open 4 more tabs (same profile, warm environment)", Some(labels.len() == 5), json!(new_tab_ms));
    let five = snapshot_settled(5000).await;
    r.step("memory: 5 tabs, all loaded, 1 visible", None, mem_json(&five));

    // Tab switching (API wall time — does not include compositor paint)
    let mut sw = vec![];
    for round_i in 0..3 {
        for l in &labels {
            let t = Instant::now();
            activate_tab_inner(&app, l).ok();
            sw.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let _ = round_i;
    }
    sw.sort_by(|x, y| x.partial_cmp(y).unwrap());
    r.step(
        "tab: switch (hide+bounds+show) API time, 15 switches",
        Some(true),
        json!({"median_ms": round(sw[sw.len()/2]), "max_ms": round(*sw.last().unwrap())}),
    );

    // CPU while idle with 5 tabs
    let c0 = mem::snapshot();
    sleep(10_000).await;
    let c1 = mem::snapshot();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    r.step(
        "cpu: 10 s idle with 5 tabs (percent of one core / of all cores)",
        None,
        json!({
            "app_pct_one_core": round((c1.app_cpu_ms - c0.app_cpu_ms) / 100.0),
            "engine_pct_one_core": round((c1.engine_cpu_ms - c0.engine_cpu_ms) / 100.0),
            "engine_pct_all_cores": round((c1.engine_cpu_ms - c0.engine_cpu_ms) / 100.0 / cores),
            "logical_cores": cores
        }),
    );

    // ---------- Suspend ----------
    activate_tab_inner(&app, &labels[0]).ok();
    let mut sus = vec![];
    for l in labels.iter().skip(1) {
        let t = Instant::now();
        let res = suspend_inner(&app, l).await;
        sus.push(json!({"tab": l, "result": format!("{res:?}"), "ms": round(t.elapsed().as_secs_f64()*1000.0)}));
    }
    let all_ok = sus.iter().all(|s| s["result"].as_str().unwrap_or("").contains("Ok(true)"));
    r.step("suspend: TrySuspend on 4 hidden tabs (+ MemoryUsageTargetLevel=Low)", Some(all_ok), json!(sus));
    let suspended = snapshot_settled(8000).await;
    r.step("memory: 5 tabs, 4 suspended", None, mem_json(&suspended));

    // Resume one suspended tab: is the page state intact (no reload)?
    let l1 = labels[1].clone();
    let loads_before = loads(&app, &l1);
    let t = Instant::now();
    activate_tab_inner(&app, &l1).ok();
    let alive = eval(&app, &l1, "document.readyState + '|' + location.href").await.unwrap_or_default();
    r.step(
        "suspend: resume by activating (no reload expected)",
        Some(alive.contains("complete") && loads(&app, &l1) == loads_before),
        json!({"eval_roundtrip_ms": round(t.elapsed().as_secs_f64()*1000.0), "state": alive, "reloaded": loads(&app,&l1) != loads_before}),
    );
    activate_tab_inner(&app, &labels[0]).ok();

    // ---------- Discard (destroy webview, keep metadata) ----------
    for l in labels.iter().skip(1) {
        close_tab_inner(&app, l).ok();
    }
    let discarded = snapshot_settled(8000).await;
    r.step("memory: 1 tab live, 4 discarded (webviews destroyed)", None, mem_json(&discarded));

    // ---------- Request interception overhead ----------
    intercept_test(&app, &mut r).await;

    // ---------- Extensions ----------
    extensions_test(&app, &mut r).await;

    // ---------- Store page behaviour ----------
    if let Ok(s) = open_tab(&app, "https://chromewebstore.google.com/detail/dark-reader/eimadpbcbfnmbkopoojfekhnkhdbieeh", "ext", true).await {
        wait_loads(&app, &s, 1, 45).await;
        sleep(5000).await;
        let probe = eval(&app, &s, r#"(function(){
            const btn = [...document.querySelectorAll('button')].map(b => b.innerText.trim()).filter(t => /chrome|add|edge|switch|get/i.test(t)).slice(0,5);
            return JSON.stringify({ webstorePrivate: typeof (window.chrome && chrome.webstorePrivate), buttons: btn, ua: navigator.userAgent });
        })()"#).await.unwrap_or_default();
        r.step("store: Chrome Web Store page inside WebView2 (install button / private API)", None, json!({"probe": probe}));
        close_tab_inner(&app, &s).ok();
    }

    finish(&app, r).await;
}

/// Second launch: profile "ext" keeps the extensions installed by the previous run.
pub async fn run_ext_only(app: AppHandle) {
    let mut r = Report { steps: vec![] };
    for _ in 0..200 {
        if state(&app).ui_loaded_ms.lock().unwrap().is_some() {
            break;
        }
        sleep(50).await;
    }
    r.step("relaunch: extension-only run, profile data kept from previous run", None, json!({}));
    extensions_test(&app, &mut r).await;
    finish_as(&app, r, "selftest-ext-relaunch.json").await;
}

async fn intercept_test(app: &AppHandle, r: &mut Report) {
    // Heavy, ad-laden page. Loads are compared in a dedicated profile; cache is warmed once first.
    let page = "https://www.theverge.com/";
    let mut plain = vec![];
    let mut blocked = vec![];
    let stats = Arc::new(Mutex::new(wv2::InterceptStats::default()));
    // warm-up (fills HTTP cache for both variants equally)
    if let Ok(w) = open_tab(app, page, "perf", true).await {
        wait_loads(app, &w, 1, 60).await;
        close_tab_inner(app, &w).ok();
    }
    for i in 0..3 {
        for with_block in [false, true] {
            let Ok(l) = open_tab(app, "about:blank", "perf", true).await else { continue };
            // about:blank fires no page-load event; wait for the real navigation instead.
            sleep(1500).await;
            let before = loads(app, &l);
            let wv = webview(app, &l).unwrap();
            if with_block {
                let st = stats.clone();
                let res = on_webview(&wv, move |pw, tx| wv2::install_blocker(pw, st, tx)).await;
                if i == 0 {
                    r.step("adblock: WebResourceRequested filter (all contexts, all source kinds) installed", Some(matches!(res, Ok(Ok(())))), json!({"res": format!("{res:?}")}));
                }
            }
            wv.navigate(page.parse().unwrap()).ok();
            let ok = wait_loads(app, &l, before + 1, 60).await;
            let ms = last_load_ms(app, &l).unwrap_or(f64::NAN);
            if ok {
                if with_block { blocked.push(ms) } else { plain.push(ms) }
            }
            close_tab_inner(app, &l).ok();
        }
    }
    let s = stats.lock().unwrap().clone();
    let med = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v.get(v.len() / 2).copied().map(round)
    };
    r.step(
        "adblock: interception cost on theverge.com (3 runs each, warm cache)",
        Some(s.calls > 0 && s.blocked > 0),
        json!({
            "load_ms_without": plain.clone(), "load_ms_with_blocker": blocked.clone(),
            "median_without": med(&mut plain), "median_with": med(&mut blocked),
            "handler_calls": s.calls, "requests_blocked": s.blocked,
            "handler_avg_us": if s.calls>0 { round(s.total_us / s.calls as f64) } else { 0.0 },
            "handler_max_us": round(s.max_us)
        }),
    );
}

async fn extensions_test(app: &AppHandle, r: &mut Report) {
    let ext_dir = poc_dir().join("extensions");
    let present: Vec<(&str, &str)> = TEST_EXTENSIONS.iter().copied().filter(|(id, _)| ext_dir.join(id).join("manifest.json").exists()).collect();
    if present.is_empty() {
        r.step("extensions: none unpacked in poc/extensions (run --fetch-extensions)", Some(false), json!({}));
        return;
    }
    let Ok(host) = open_tab(app, "https://example.com/", "ext", true).await else { return };
    wait_loads(app, &host, 1, 30).await;
    let wv = webview(app, &host).unwrap();
    let mut installed = vec![];
    for (id, name) in &present {
        let folder = ext_dir.join(id).to_string_lossy().to_string();
        let t = Instant::now();
        let res = on_webview(&wv, move |pw, tx| wv2::add_extension(pw, folder, tx)).await;
        let flat = res.and_then(|x| x);
        r.step(
            &format!("extensions: AddBrowserExtension {name}"),
            Some(flat.as_ref().map(|e| e.id == *id).unwrap_or(false)),
            json!({"result": format!("{flat:?}"), "ms": round(t.elapsed().as_secs_f64()*1000.0)}),
        );
        if flat.is_ok() {
            installed.push((*id, *name));
        }
    }
    let list = on_webview(&wv, wv2::list_extensions).await;
    r.step("extensions: GetBrowserExtensions", None, json!({"list": format!("{list:?}")}));

    // Fresh page so content scripts / DNR rules apply from document start.
    sleep(3000).await;
    let Ok(page) = open_tab(app, "https://example.com/", "ext", true).await else { return };
    wait_loads(app, &page, 1, 30).await;
    sleep(4000).await;

    // Dark Reader skips pages that already have a dark theme (example.com honours prefers-color-scheme),
    // so its effect is checked on a light-only page. Its content script also writes a session flag.
    if installed.iter().any(|(n, _)| *n == "eimadpbcbfnmbkopoojfekhnkhdbieeh") {
        let dr_on_example = eval(app, &page, "String(sessionStorage.getItem('__darkreader__wasEnabledForHost'))").await.unwrap_or_default();
        if let Ok(light) = open_tab(app, "https://www.w3.org/History/19921103-hypertext/hypertext/WWW/TheProject.html", "ext", true).await {
            wait_loads(app, &light, 1, 30).await;
            sleep(3000).await;
            let dr = eval(app, &light, "JSON.stringify({darkreaderNodes: document.querySelectorAll('.darkreader').length, bg: getComputedStyle(document.body).backgroundColor, drSessionFlag: sessionStorage.getItem('__darkreader__wasEnabledForHost')})").await.unwrap_or_default();
            r.step(
                "extensions: Dark Reader darkens a light page (manifest content scripts, ISOLATED+MAIN world)",
                Some(!dr.contains("darkreaderNodes\\\":0") && dr.contains("drSessionFlag\\\":\\\"true")),
                json!({"light_page": dr, "example_com_flag (already dark → skipped)": dr_on_example}),
            );
            close_tab_inner(app, &light).ok();
        }
    }

    // Content scripts registered dynamically via chrome.scripting (React DevTools hook, MAIN world).
    if installed.iter().any(|(n, _)| *n == "fmkadmapgofadopljbjfkapdkoienihi") {
        let hook = eval(app, &page, "typeof window.__REACT_DEVTOOLS_GLOBAL_HOOK__").await.unwrap_or_default();
        r.step("extensions: React DevTools injects its hook (chrome.scripting.registerContentScripts)", Some(hook.contains("object")), json!({"hook": hook}));
    }

    // Network blocking: same tracker URLs from a page in the extension profile vs a control profile.
    // (uBO redirects some ad scripts, e.g. gpt.js, to harmless stubs — those count as "loaded".)
    let multi = r#"(async function(){ window.__multi='pending'; const urls = ['https://ad.doubleclick.net/ddm/ad/', 'https://static.ads-twitter.com/uwt.js', 'https://connect.facebook.net/en_US/fbevents.js', 'https://www.googletagmanager.com/gtm.js?id=GTM-XXXX', 'https://bat.bing.com/bat.js', 'https://securepubads.g.doubleclick.net/tag/js/gpt.js'];
        const out = {}; for (const u of urls) { try { await fetch(u, {mode:'no-cors', cache:'no-store'}); out[u] = 'loaded'; } catch(e) { out[u] = 'blocked'; } }
        window.__multi = JSON.stringify(out); })(); 'ok'"#;
    let Ok(ctrl) = open_tab(app, "https://example.com/", "alpha", false).await else { return };
    wait_loads(app, &ctrl, 1, 30).await;
    eval(app, &page, multi).await.ok();
    eval(app, &ctrl, multi).await.ok();
    sleep(6000).await;
    let with_ext = eval(app, &page, "window.__multi").await.unwrap_or_default();
    let control = eval(app, &ctrl, "window.__multi").await.unwrap_or_default();
    if installed.iter().any(|(n, _)| *n == "ddkjiahejlhfcafbddmgiahcphecmpfh") {
        let blocked_ext = with_ext.matches("blocked").count();
        let blocked_ctrl = control.matches("blocked").count();
        r.step(
            "extensions: uBlock Origin Lite blocks tracker requests (declarativeNetRequest)",
            Some(blocked_ext >= 3 && blocked_ctrl == 0),
            json!({"blocked_with_extension": blocked_ext, "blocked_control": blocked_ctrl, "ext_profile": with_ext, "control_profile": control}),
        );
    }
    close_tab_inner(app, &ctrl).ok();

    // Popups + chrome.* API visibility from the extension page
    for (id, name) in &installed {
        match open_popup(app, id, "ext").await {
            Ok((label, url)) => {
                let ok = wait_loads(app, &label, 1, 20).await;
                sleep(2500).await;
                eval(app, &label, r#"(function(){ window.__diag='pending';
                    try {
                      const dnr = chrome.declarativeNetRequest;
                      Promise.all([
                        chrome.permissions.getAll(),
                        dnr ? dnr.getEnabledRulesets() : Promise.resolve(null),
                        dnr && dnr.getDynamicRules ? dnr.getDynamicRules().then(r => r.length) : Promise.resolve(null),
                        chrome.scripting && chrome.scripting.getRegisteredContentScripts ? chrome.scripting.getRegisteredContentScripts().then(r => r.map(x => x.id)) : Promise.resolve(null),
                        chrome.permissions.contains({origins: ['https://example.com/*']}),
                      ]).then(([p, rs, dyn, cs, ex]) => window.__diag = JSON.stringify({origins: p.origins, perms: p.permissions, enabledRulesets: rs, dynamicRules: dyn, registeredScripts: cs, hasExampleCom: ex}))
                        .catch(e => window.__diag = 'err: ' + e.message);
                    } catch (e) { window.__diag = 'threw: ' + e.message }
                    return 'ok'; })()"#).await.ok();
                eval(app, &label, r#"(function(){ window.__tabsProbe='pending';
                    try { chrome.tabs.query({}, t => window.__tabsProbe = 'tabs.query → ' + t.length + ' tab(s): ' + t.map(x=>x.url).join(', ').slice(0,200)); }
                    catch(e){ window.__tabsProbe='threw: '+e.message }
                    return 'ok'; })()"#).await.ok();
                sleep(1500).await;
                let probe = eval(app, &label, "JSON.stringify({title: document.title, textLen: (document.body && document.body.innerText.length) || 0, elements: document.querySelectorAll('*').length, runtimeId: (window.chrome && chrome.runtime && chrome.runtime.id) || null, tabs: window.__tabsProbe, diag: window.__diag})").await.unwrap_or_default();
                let rendered = !probe.contains("runtimeId\\\":null") && !probe.contains("\\\"elements\\\":0");
                r.step(&format!("extensions: popup page renders — {name}"), Some(ok && rendered), json!({"url": url, "probe": probe}));
                close_tab_inner(app, &label).ok();
            }
            Err(e) => r.step(&format!("extensions: popup — {name}"), None, json!({"note": e})),
        }
    }

    // Extension processes (service workers live in --extension-process renderers)
    let pids: Vec<String> = mem::snapshot().processes.iter().map(|p| p.pid.to_string()).collect();
    let ps = format!(
        "Get-CimInstance Win32_Process | Where-Object {{ @({}) -contains $_.ProcessId }} | ForEach-Object {{ if ($_.CommandLine -match '--extension-process') {{ 'ext' }} elseif ($_.CommandLine -match '--type=(\\S+)') {{ $matches[1] }} else {{ 'browser/app' }} }} | Group-Object | ForEach-Object {{ \"$($_.Name)=$($_.Count)\" }}",
        pids.join(",")
    );
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).output();
    let kinds = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().replace("\r\n", ", ")).unwrap_or_default();
    r.step("extensions: process kinds (extension renderers host MV3 service workers)", Some(kinds.contains("ext=")), json!({"process_kinds": kinds}));

    let _ = close_tab_inner(app, &page);
    let _ = close_tab_inner(app, &host);
}

async fn finish(app: &AppHandle, r: Report) {
    finish_as(app, r, "selftest.json").await
}

async fn finish_as(app: &AppHandle, r: Report, file: &str) {
    let total = START.get().unwrap().elapsed().as_secs_f64();
    let pass = r.steps.iter().filter(|s| s["result"] == "PASS").count();
    let fail = r.steps.iter().filter(|s| s["result"] == "FAIL").count();
    let out = json!({
        "generated_by": "nova-poc --selftest",
        "webview2_version": tauri::webview_version().unwrap_or_default(),
        "logical_cores": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
        "duration_s": round(total),
        "pass": pass, "fail": fail,
        "steps": r.steps,
    });
    let dir = poc_dir().join("results");
    std::fs::create_dir_all(&dir).ok();
    std::fs::write(dir.join(file), serde_json::to_string_pretty(&out).unwrap()).ok();
    println!("SELFTEST DONE: {pass} pass, {fail} fail → results/{file}");
    app.exit(0);
}
