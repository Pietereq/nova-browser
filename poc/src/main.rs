//! NOVA Browser — Stage 1 proof of concept. Throwaway code; not the production architecture.
//!
//! Usage:
//!   nova-poc                      interactive PoC window
//!   nova-poc --selftest           run the automated PoC test suite, write results/, exit
//!   nova-poc --fetch-extensions   download + verify + unpack the test extensions (CRX3), exit

mod crx;
mod mem;
mod selftest;
mod wv2;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::webview::{NewWindowResponse, PageLoadEvent, PlatformWebview, WebviewBuilder};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl};

pub const UI_HEIGHT: f64 = 92.0;
pub static START: OnceLock<Instant> = OnceLock::new();

pub const TEST_EXTENSIONS: &[(&str, &str)] = &[
    ("ddkjiahejlhfcafbddmgiahcphecmpfh", "uBlock Origin Lite"),
    ("eimadpbcbfnmbkopoojfekhnkhdbieeh", "Dark Reader"),
    ("nngceckbapebfimnlniiiahkandclblb", "Bitwarden"),
    ("fmkadmapgofadopljbjfkapdkoienihi", "React Developer Tools"),
];

pub fn poc_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TabInfo {
    pub label: String,
    pub profile: String,
    pub url: String,
    pub title: String,
    pub loads: u64,
    pub suspended: bool,
}

#[derive(Default)]
pub struct State {
    pub tabs: Mutex<Vec<TabInfo>>,
    pub active: Mutex<Option<String>>,
    pub next_id: Mutex<u32>,
    pub load_started: Mutex<HashMap<String, Instant>>,
    pub last_load_ms: Mutex<HashMap<String, f64>>,
    pub ui_loaded_ms: Mutex<Option<f64>>,
}

fn state(app: &AppHandle) -> tauri::State<'_, State> {
    app.state::<State>()
}

pub fn content_rect(app: &AppHandle) -> (LogicalPosition<f64>, LogicalSize<f64>) {
    let win = app.get_window("main").expect("main window");
    let scale = win.scale_factor().unwrap_or(1.0);
    let size = win.inner_size().map(|s| s.to_logical::<f64>(scale)).unwrap_or(LogicalSize::new(1280.0, 800.0));
    (LogicalPosition::new(0.0, UI_HEIGHT), LogicalSize::new(size.width, (size.height - UI_HEIGHT).max(1.0)))
}

pub fn profile_dir(profile: &str) -> PathBuf {
    poc_dir().join("data").join("profiles").join(profile)
}

/// Runs a closure against the raw WebView2 objects and waits for its result.
pub async fn on_webview<T: Send + 'static>(
    wv: &Webview,
    f: impl FnOnce(PlatformWebview, mpsc::Sender<T>) + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    wv.with_webview(move |pw| f(pw, tx)).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(30)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "timed out waiting for WebView2".to_string())
}

pub fn webview(app: &AppHandle, label: &str) -> Result<Webview, String> {
    app.get_webview(label).ok_or_else(|| format!("no webview {label}"))
}

/// Creates a content tab. Content webviews: external URL, per-profile data dir, no IPC grant.
pub async fn open_tab(app: &AppHandle, url: &str, profile: &str, activate: bool) -> Result<String, String> {
    let url = tauri::Url::parse(url).map_err(|e| e.to_string())?;
    let label = {
        let st = state(app);
        let mut n = st.next_id.lock().unwrap();
        *n += 1;
        format!("tab-{}", *n)
    };
    let (pos, size) = content_rect(app);
    let a1 = app.clone();
    let a2 = app.clone();
    let a3 = app.clone();
    let profile_for_popups = profile.to_string();
    let builder = WebviewBuilder::new(&label, WebviewUrl::External(url.clone()))
        .data_directory(profile_dir(profile))
        .browser_extensions_enabled(true)
        .on_page_load(move |wv, payload| {
            let st = state(&a1);
            let label = wv.label().to_string();
            match payload.event() {
                PageLoadEvent::Started => {
                    st.load_started.lock().unwrap().insert(label, Instant::now());
                }
                PageLoadEvent::Finished => {
                    if let Some(t) = st.load_started.lock().unwrap().remove(&label) {
                        st.last_load_ms.lock().unwrap().insert(label.clone(), t.elapsed().as_secs_f64() * 1000.0);
                    }
                    if let Some(t) = st.tabs.lock().unwrap().iter_mut().find(|t| t.label == label) {
                        t.loads += 1;
                        t.url = payload.url().to_string();
                    }
                }
            }
        })
        .on_document_title_changed(move |wv, title| {
            if let Some(t) = state(&a2).tabs.lock().unwrap().iter_mut().find(|t| t.label == wv.label()) {
                t.title = title;
            }
        })
        .on_new_window(move |url, _features| {
            // window.open / target=_blank → open as a new tab in the same profile.
            let app = a3.clone();
            let profile_owned = profile_for_popups.clone();
            tauri::async_runtime::spawn(async move {
                let _ = open_tab_boxed(app, url.to_string(), profile_owned).await;
            });
            NewWindowResponse::Deny
        });
    let window = app.get_window("main").ok_or("no main window")?;
    let wv = window.add_child(builder, pos, size).map_err(|e| e.to_string())?;
    state(app).tabs.lock().unwrap().push(TabInfo {
        label: label.clone(),
        profile: profile.to_string(),
        url: url.to_string(),
        title: String::new(),
        loads: 0,
        suspended: false,
    });
    if activate {
        activate_tab_inner(app, &label)?;
    } else {
        let _ = wv.hide();
    }
    Ok(label)
}

pub fn activate_tab_inner(app: &AppHandle, label: &str) -> Result<(), String> {
    let st = state(app);
    let prev = st.active.lock().unwrap().replace(label.to_string());
    if let Some(prev) = prev.filter(|p| p != label) {
        if let Some(w) = app.get_webview(&prev) {
            w.hide().map_err(|e| e.to_string())?;
        }
    }
    let wv = webview(app, label)?;
    let (pos, size) = content_rect(app);
    wv.set_position(pos).map_err(|e| e.to_string())?;
    wv.set_size(size).map_err(|e| e.to_string())?;
    wv.show().map_err(|e| e.to_string())?;
    if let Some(t) = st.tabs.lock().unwrap().iter_mut().find(|t| t.label == label) {
        t.suspended = false;
    }
    Ok(())
}

pub fn close_tab_inner(app: &AppHandle, label: &str) -> Result<(), String> {
    webview(app, label)?.close().map_err(|e| e.to_string())?;
    let st = state(app);
    st.tabs.lock().unwrap().retain(|t| t.label != label);
    let mut active = st.active.lock().unwrap();
    if active.as_deref() == Some(label) {
        *active = None;
    }
    Ok(())
}

pub async fn suspend_inner(app: &AppHandle, label: &str) -> Result<bool, String> {
    let wv = webview(app, label)?;
    wv.hide().map_err(|e| e.to_string())?;
    on_webview(&wv, wv2::set_memory_low).await??;
    let ok = on_webview(&wv, wv2::try_suspend).await??;
    if let Some(t) = state(app).tabs.lock().unwrap().iter_mut().find(|t| t.label == label) {
        t.suspended = ok;
    }
    Ok(ok)
}

/// Evaluates JS in a webview and returns the JSON-serialized result.
/// Only ever called with fixed test scripts authored in this crate (never page/user input).
pub async fn eval(app: &AppHandle, label: &str, js: &str) -> Result<String, String> {
    let wv = webview(app, label)?;
    let (tx, rx) = mpsc::channel();
    wv.eval_with_callback(js.to_string(), move |r| {
        let _ = tx.send(r);
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(20)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|_| "eval timed out".to_string())
}

/// Type-erased wrapper: breaks the open_tab → on_new_window → open_tab type cycle.
fn open_tab_boxed(
    app: AppHandle,
    url: String,
    profile: String,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>> {
    Box::pin(async move { open_tab(&app, &url, &profile, true).await })
}

// ---------------- IPC commands (UI webview only, see capabilities/ui.json) ----------------

#[tauri::command]
async fn new_tab(app: AppHandle, url: String, profile: String) -> Result<String, String> {
    open_tab(&app, &url, &profile, true).await
}
#[tauri::command]
async fn activate_tab(app: AppHandle, label: String) -> Result<(), String> {
    activate_tab_inner(&app, &label)
}
#[tauri::command]
async fn close_tab(app: AppHandle, label: String) -> Result<(), String> {
    close_tab_inner(&app, &label)
}
#[tauri::command]
async fn navigate(app: AppHandle, label: String, url: String) -> Result<(), String> {
    let url = tauri::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("scheme {} not allowed in PoC", url.scheme()));
    }
    webview(&app, &label)?.navigate(url).map_err(|e| e.to_string())
}
#[tauri::command]
async fn go_back(app: AppHandle, label: String) -> Result<(), String> {
    webview(&app, &label)?.eval("history.back()").map_err(|e| e.to_string())
}
#[tauri::command]
async fn go_forward(app: AppHandle, label: String) -> Result<(), String> {
    webview(&app, &label)?.eval("history.forward()").map_err(|e| e.to_string())
}
#[tauri::command]
async fn reload(app: AppHandle, label: String) -> Result<(), String> {
    webview(&app, &label)?.reload().map_err(|e| e.to_string())
}
#[tauri::command]
async fn list_tabs(app: AppHandle) -> Result<(Vec<TabInfo>, Option<String>), String> {
    let st = state(&app);
    let tabs = st.tabs.lock().unwrap().clone();
    let active = st.active.lock().unwrap().clone();
    Ok((tabs, active))
}
#[tauri::command]
async fn suspend_tab(app: AppHandle, label: String) -> Result<bool, String> {
    suspend_inner(&app, &label).await
}
#[tauri::command]
async fn memory_snapshot() -> Result<mem::Snapshot, String> {
    Ok(mem::snapshot())
}
#[tauri::command]
async fn list_extensions(app: AppHandle, label: String) -> Result<Vec<wv2::ExtInfo>, String> {
    let wv = webview(&app, &label)?;
    on_webview(&wv, wv2::list_extensions).await?
}
#[tauri::command]
async fn open_extension_popup(app: AppHandle, id: String, profile: String) -> Result<String, String> {
    selftest::open_popup(&app, &id, &profile).await.map(|(label, _)| label)
}

fn fetch_extensions() {
    let dir = poc_dir().join("extensions");
    let mut report = vec![];
    for (id, name) in TEST_EXTENSIONS {
        let t = Instant::now();
        let res = crx::download(id).and_then(|bytes| {
            let n = bytes.len();
            let (v, zip) = crx::verify(&bytes, id)?;
            crx::unpack(zip, &dir.join(id), &v.publisher_key)?;
            Ok((n, v))
        });
        let ms = t.elapsed().as_millis();
        let entry = match res {
            Ok((n, v)) => serde_json::json!({"id": id, "name": name, "ok": true, "crx_bytes": n, "verify": v, "ms": ms}),
            Err(e) => serde_json::json!({"id": id, "name": name, "ok": false, "error": e, "ms": ms}),
        };
        println!("{entry}");
        report.push(entry);
    }
    let out = poc_dir().join("results");
    std::fs::create_dir_all(&out).ok();
    std::fs::write(out.join("fetch-extensions.json"), serde_json::to_string_pretty(&report).unwrap()).ok();
}

fn main() {
    START.set(Instant::now()).ok();
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--fetch-extensions") {
        fetch_extensions();
        return;
    }
    let selftest_mode = args.iter().any(|a| a == "--selftest");
    let ext_only = args.iter().any(|a| a == "--selftest-ext-only");

    tauri::Builder::default()
        .manage(State::default())
        .invoke_handler(tauri::generate_handler![
            new_tab,
            activate_tab,
            close_tab,
            navigate,
            go_back,
            go_forward,
            reload,
            list_tabs,
            suspend_tab,
            memory_snapshot,
            list_extensions,
            open_extension_popup
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let window = tauri::window::WindowBuilder::new(app, "main")
                .title("NOVA PoC")
                .inner_size(1280.0, 800.0)
                .build()?;
            let h2 = handle.clone();
            window.add_child(
                WebviewBuilder::new("ui", WebviewUrl::App("index.html".into())).on_page_load(move |_, p| {
                    if matches!(p.event(), PageLoadEvent::Finished) {
                        let ms = START.get().unwrap().elapsed().as_secs_f64() * 1000.0;
                        state(&h2).ui_loaded_ms.lock().unwrap().get_or_insert(ms);
                    }
                }),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1280.0, UI_HEIGHT),
            )?;
            // Keep UI strip + active tab sized with the window.
            let h3 = handle.clone();
            window.on_window_event(move |e| {
                if let tauri::WindowEvent::Resized(_) = e {
                    let (pos, size) = content_rect(&h3);
                    if let Some(ui) = h3.get_webview("ui") {
                        let _ = ui.set_size(LogicalSize::new(size.width, UI_HEIGHT));
                    }
                    if let Some(active) = state(&h3).active.lock().unwrap().clone() {
                        if let Some(w) = h3.get_webview(&active) {
                            let _ = w.set_position(pos);
                            let _ = w.set_size(size);
                        }
                    }
                }
            });
            if selftest_mode || ext_only {
                tauri::async_runtime::spawn(async move {
                    if ext_only {
                        selftest::run_ext_only(handle).await;
                    } else {
                        selftest::run(handle).await;
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running NOVA PoC");
}
