//! Benchmarks (Stage 12, D-025). Compiled into debug builds and into release builds with `--features bench`;
//! a shipped build never contains it. Driven by `scripts/bench.ps1`, which repeats runs and computes medians.
//!
//! - `--bench=startup`: time from process creation to "UI ready" and to the first page loaded, then exit.
//! - `--bench=tabs`: for 5 / 10 / 20 / 30 tabs from `bench/urls.txt`: per-tab load time, memory (app vs engine)
//!   after settling, idle CPU over 10 s, switching to a live and to a discarded tab, opening a new tab.
//!
//! Options: `--bench-dir=<data folder>` (throwaway; required), `--bench-out=<file.json>`,
//! `--bench-live=<n>` (override the live-tab budget for this run), `--bench-sizes=5,10`,
//! `--bench-sleep=<s>` (put background tabs to sleep after s seconds instead of the setting).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Manager};

use crate::bridge;
use crate::core::AppCore;
use crate::diag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Startup,
    Tabs,
}

#[derive(Debug, Clone)]
pub struct Mode {
    pub kind: Kind,
    pub dir: PathBuf,
    pub out: PathBuf,
    pub live: Option<usize>,
    pub sizes: Vec<usize>,
    pub sleep_secs: Option<u64>,
}

impl Mode {
    pub fn from_args() -> Option<Mode> {
        let (mut kind, mut dir, mut out, mut live, mut sizes) = (None, None, None, None, vec![5, 10, 20, 30]);
        let mut sleep_secs = None;
        for a in std::env::args() {
            if let Some(k) = a.strip_prefix("--bench=") {
                kind = match k {
                    "startup" => Some(Kind::Startup),
                    "tabs" => Some(Kind::Tabs),
                    _ => None,
                };
            } else if let Some(d) = a.strip_prefix("--bench-dir=") {
                dir = Some(PathBuf::from(d));
            } else if let Some(o) = a.strip_prefix("--bench-out=") {
                out = Some(PathBuf::from(o));
            } else if let Some(n) = a.strip_prefix("--bench-live=") {
                live = n.parse().ok();
            } else if let Some(s) = a.strip_prefix("--bench-sleep=") {
                sleep_secs = s.parse().ok();
            } else if let Some(s) = a.strip_prefix("--bench-sizes=") {
                sizes = s.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            }
        }
        // A data folder is required: benchmarks never run on the user's real profile.
        let dir = dir?;
        let out = out.unwrap_or_else(|| dir.join("bench.json"));
        kind.map(|kind| Mode { kind, dir, out, live, sizes, sleep_secs })
    }
}

/// Milliseconds since this process was created (Windows process creation time).
fn since_process_start_ms() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // SAFETY: plain Win32 queries on our own process.
    unsafe {
        let (mut created, mut a, mut b, mut c) = Default::default();
        if GetProcessTimes(GetCurrentProcess(), &mut created, &mut a, &mut b, &mut c).is_err() {
            return f64::NAN;
        }
        let now = GetSystemTimeAsFileTime();
        (ft(now).saturating_sub(ft(created))) as f64 / 10_000.0
    }
}

async fn sleep(ms: u64) {
    tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await.ok();
}

/// Polls `cond` every `step` ms; returns the elapsed milliseconds when it became true, or None on timeout.
async fn poll(timeout_ms: u64, step: u64, mut cond: impl FnMut() -> bool) -> Option<f64> {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(timeout_ms) {
        if cond() {
            return Some(t.elapsed().as_secs_f64() * 1000.0);
        }
        sleep(step).await;
    }
    None
}

fn ui_eval(app: &AppHandle, js: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval(js);
    }
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let m = v.len() / 2;
    Some(if v.len().is_multiple_of(2) { (v[m - 1] + v[m]) / 2.0 } else { v[m] })
}

fn urls() -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("bench").join("urls.txt");
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("https://"))
        .map(String::from)
        .collect()
}

fn mem(s: &diag::Snapshot) -> Value {
    json!({
        "app_private_mb": r1(s.app_private_mb),
        "engine_private_mb": r1(s.engine_private_mb),
        "total_private_mb": r1(s.total_private_mb),
        "app_working_set_mb": r1(s.app_working_set_mb),
        "engine_working_set_mb": r1(s.engine_working_set_mb),
        "engine_processes": s.engine_process_count,
    })
}

fn write(mode: &Mode, v: &Value) {
    if let Some(d) = mode.out.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&mode.out, serde_json::to_string_pretty(v).unwrap_or_default());
}

pub async fn run(app: AppHandle, mode: Mode) {
    match mode.kind {
        Kind::Startup => startup(&app, &mode).await,
        Kind::Tabs => tabs(&app, &mode).await,
    }
    app.exit(0);
}

async fn startup(app: &AppHandle, mode: &Mode) {
    let core = app.state::<AppCore>();
    let ui = poll(30_000, 5, || core.is_ui_ready()).await.map(|_| since_process_start_ms());
    let url = "https://example.com/";
    ui_eval(app, &format!("window.__novaShell.go('{url}')"));
    let t = Instant::now();
    let loaded = poll(30_000, 5, || {
        let b = core.browser();
        b.strip.active_tab().is_some_and(|t| t.url.starts_with(url) && t.view.is_some()) && !b.active_loading()
    })
    .await;
    let first_page = loaded.map(|_| since_process_start_ms());
    let snap = diag::snapshot();
    write(
        mode,
        &json!({
            "kind": "startup",
            "build": if cfg!(debug_assertions) { "debug" } else { "release" },
            "ui_ready_ms": ui.map(r1),
            "first_page_ms": first_page.map(r1),
            "page_load_ms": loaded.map(|_| r1(t.elapsed().as_secs_f64() * 1000.0)),
            "memory": mem(&snap),
        }),
    );
    // Leave an empty session so the next (warm) start does not restore this page.
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(800).await;
}

async fn tabs(app: &AppHandle, mode: &Mode) {
    let core = app.state::<AppCore>();
    let main_hwnd = app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0);
    let _ = poll(30_000, 20, || core.is_ui_ready()).await;
    if let Some(n) = mode.live {
        crate::browser::set_live_budget(n);
    }
    if let Some(s) = mode.sleep_secs {
        crate::browser::set_sleep_after_secs(s);
    }
    sleep(1500).await;
    let list = urls();
    if list.is_empty() {
        write(mode, &json!({"error": "bench/urls.txt is empty or missing"}));
        return;
    }
    let mut scenarios = vec![];
    let idle = diag::snapshot();
    for &n in &mode.sizes {
        ui_eval(app, "window.__novaShell.startFresh()");
        sleep(3000).await;
        let mut loads = vec![];
        let mut timeouts = 0;
        let opened = Instant::now();
        for i in 0..n {
            let url = &list[i % list.len()];
            // Each occurrence gets its own address so cycled URLs are separate pages (no shared tab state).
            let addr = if i < list.len() {
                url.clone()
            } else {
                format!("{url}{}nova_bench={i}", if url.contains('?') { '&' } else { '?' })
            };
            let prefix: String = addr.chars().take(20).collect();
            let before = core.browser().strip.tabs().len();
            ui_eval(
                app,
                &format!("window.__novaShell.openInNewTab({})", serde_json::to_string(&addr).unwrap_or_default()),
            );
            // Until the new active tab's first navigation has completed.
            let t = poll(30_000, 10, || {
                let b = core.browser();
                b.strip.tabs().len() > before
                    && b.strip.active_tab().is_some_and(|t| t.url.starts_with(&prefix) && b.loads_of(t.id) > 0)
            })
            .await;
            match t {
                Some(ms) => loads.push(ms),
                None => timeouts += 1,
            }
        }
        let open_all_s = opened.elapsed().as_secs_f64();
        sleep(8000).await;
        let settled = diag::snapshot();
        sleep(10_000).await;
        let after = diag::snapshot();
        let asleep = bridge::call(app, |h| h.suspended_views()).await.unwrap_or(0);
        let cpu = |s: &diag::Snapshot, me: bool| -> f64 {
            s.processes.iter().filter(|p| (p.pid == std::process::id()) == me).map(|p| p.cpu_ms).sum()
        };
        let idle_cpu_app = (cpu(&after, true) - cpu(&settled, true)) / 10_000.0 * 100.0;
        let idle_cpu_engine = (cpu(&after, false) - cpu(&settled, false)) / 10_000.0 * 100.0;
        let (tab_ids, live): (Vec<_>, usize) = {
            let b = core.browser();
            let ids: Vec<_> = b.strip.tabs().iter().map(|t| t.id).collect();
            let live = b.strip.tabs().iter().filter(|t| t.view.is_some()).count();
            (ids, live)
        };

        // Switch to the previous tab (still live): until its page window is visible.
        let prev = tab_ids.iter().rev().nth(1).copied();
        let prev_view = prev.and_then(|id| core.browser().strip.get(id).and_then(|t| t.view));
        let prev_host = match prev_view {
            Some(v) => bridge::call(app, move |h| h.host_window(v).map(|w| w.0 as isize)).await.ok().flatten(),
            None => None,
        };
        let live_switch = match (prev, prev_host) {
            (Some(id), Some(host)) => {
                ui_eval(app, &format!("window.__novaShell.activate({id})"));
                poll(5000, 5, || host_visible(main_hwnd, host)).await
            }
            _ => None,
        };
        sleep(1000).await;
        // Switch to a discarded tab (exists when n > budget): until its page has loaded again.
        let target = {
            let b = core.browser();
            b.strip.tabs().iter().find(|t| t.view.is_none() && !t.url.is_empty()).map(|t| t.id)
        };
        let discarded = target.is_some();
        let cold_switch = match target {
            Some(id) => {
                ui_eval(app, &format!("window.__novaShell.activate({id})"));
                // A recreated view starts with fresh runtime state (loading, 0 loads).
                poll(30_000, 10, || {
                    let b = core.browser();
                    b.strip.active() == Some(id)
                        && b.strip.get(id).is_some_and(|t| t.view.is_some())
                        && b.loads_of(id) > 0
                        && !b.active_loading()
                })
                .await
            }
            None => None,
        };
        sleep(1000).await;
        // New tab (blank start page, drawn by the UI).
        let before = core.browser().strip.tabs().len();
        ui_eval(app, "window.__novaShell.newTab()");
        let new_tab = poll(5000, 5, || core.browser().strip.tabs().len() > before).await;

        let mut l = loads.clone();
        scenarios.push(json!({
            "tabs": n,
            "live_views": live,
            "asleep_views": asleep,
            "load_ms_median": median(&mut l).map(r1),
            "load_ms_max": loads.iter().copied().fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x)))).map(r1),
            "load_timeouts": timeouts,
            "open_all_s": r1(open_all_s),
            "memory": mem(&settled),
            "idle_cpu_percent_app": r1(idle_cpu_app),
            "idle_cpu_percent_engine": r1(idle_cpu_engine),
            "switch_live_ms": live_switch.map(r1),
            "switch_discarded_ms": cold_switch.map(r1),
            "switch_target_was_discarded": discarded,
            "new_tab_ms": new_tab.map(r1),
        }));
        println!("[BENCH] {}", scenarios.last().map(|v| v.to_string()).unwrap_or_default());
    }
    ui_eval(app, "window.__novaShell.startFresh()");
    sleep(1000).await;
    write(
        mode,
        &json!({
            "kind": "tabs",
            "build": if cfg!(debug_assertions) { "debug" } else { "release" },
            "webview2_version": tauri::webview_version().unwrap_or_default(),
            "live_budget": crate::browser::live_budget(),
            "sleep_after_s": mode.sleep_secs,
            "urls": list,
            "idle_before": mem(&idle),
            "scenarios": scenarios,
        }),
    );
}

/// Is this page window (a direct child of the main window) visible?
fn host_visible(main_hwnd: isize, host: isize) -> bool {
    diag::child_windows(main_hwnd).iter().any(|c| c.hwnd == host && c.visible)
}
