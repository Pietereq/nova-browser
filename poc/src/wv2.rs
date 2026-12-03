//! Direct WebView2 COM access through Tauri's `with_webview` escape hatch.
//! Everything here runs on the main (UI) thread; results go back over mpsc channels.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::webview::PlatformWebview;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, HSTRING, PWSTR};
use windows::Win32::System::Com::{CoTaskMemFree, IStream};

/// Converts a COM-allocated wide string to `String` and frees it.
unsafe fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

fn core(pw: &PlatformWebview) -> windows::core::Result<ICoreWebView2> {
    unsafe { pw.controller().CoreWebView2() }
}

/// `ICoreWebView2_3::TrySuspend` — webview must already be hidden.
pub fn try_suspend(pw: PlatformWebview, tx: Sender<std::result::Result<bool, String>>) {
    let tx2 = tx.clone();
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let wv: ICoreWebView2_3 = core(&pw)?.cast()?;
            wv.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(move |hr, ok| {
                let _ = tx2.send(hr.map(|_| ok).map_err(|e| e.to_string()));
                Ok(())
            })))
        })()
    };
    if let Err(e) = r {
        let _ = tx.send(Err(e.to_string()));
    }
}

/// `ICoreWebView2_19::MemoryUsageTargetLevel = Low` (hint for background tabs).
pub fn set_memory_low(pw: PlatformWebview, tx: Sender<std::result::Result<(), String>>) {
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let wv: ICoreWebView2_19 = core(&pw)?.cast()?;
            wv.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)
        })()
    };
    let _ = tx.send(r.map_err(|e| e.to_string()));
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ExtInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

unsafe fn ext_info(ext: &ICoreWebView2BrowserExtension) -> windows::core::Result<ExtInfo> {
    let mut id = PWSTR::null();
    ext.Id(&mut id)?;
    let mut name = PWSTR::null();
    ext.Name(&mut name)?;
    let mut enabled = windows::core::BOOL(0);
    ext.IsEnabled(&mut enabled)?;
    Ok(ExtInfo { id: take_pwstr(id), name: take_pwstr(name), enabled: enabled.as_bool() })
}

/// `ICoreWebView2Profile7::AddBrowserExtension` with an unpacked extension folder.
pub fn add_extension(pw: PlatformWebview, folder: String, tx: Sender<std::result::Result<ExtInfo, String>>) {
    let tx2 = tx.clone();
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let wv: ICoreWebView2_13 = core(&pw)?.cast()?;
            let profile: ICoreWebView2Profile7 = wv.Profile()?.cast()?;
            profile.AddBrowserExtension(
                &HSTRING::from(folder),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
                    let res = match (hr, ext) {
                        (Ok(()), Some(ext)) => ext_info(&ext).map_err(|e| e.to_string()),
                        (Ok(()), None) => Err("no extension returned".into()),
                        (Err(e), _) => Err(e.to_string()),
                    };
                    let _ = tx2.send(res);
                    Ok(())
                })),
            )
        })()
    };
    if let Err(e) = r {
        let _ = tx.send(Err(e.to_string()));
    }
}

/// `ICoreWebView2Profile7::GetBrowserExtensions`.
pub fn list_extensions(pw: PlatformWebview, tx: Sender<std::result::Result<Vec<ExtInfo>, String>>) {
    let tx2 = tx.clone();
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let wv: ICoreWebView2_13 = core(&pw)?.cast()?;
            let profile: ICoreWebView2Profile7 = wv.Profile()?.cast()?;
            profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
                Box::new(move |hr, list| {
                    let res = (|| -> windows::core::Result<Vec<ExtInfo>> {
                        hr?;
                        let mut out = vec![];
                        if let Some(list) = list {
                            let mut n = 0u32;
                            list.Count(&mut n)?;
                            for i in 0..n {
                                out.push(ext_info(&list.GetValueAtIndex(i)?)?);
                            }
                        }
                        Ok(out)
                    })();
                    let _ = tx2.send(res.map_err(|e| e.to_string()));
                    Ok(())
                }),
            ))
        })()
    };
    if let Err(e) = r {
        let _ = tx.send(Err(e.to_string()));
    }
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct InterceptStats {
    pub calls: u64,
    pub blocked: u64,
    pub total_us: f64,
    pub max_us: f64,
}

fn host_blocked(uri: &str, blocklist: &[&str]) -> bool {
    match tauri::Url::parse(uri).ok().and_then(|u| u.host_str().map(str::to_owned)) {
        Some(h) => blocklist.iter().any(|b| h == *b || h.ends_with(&format!(".{b}"))),
        None => false,
    }
}

pub const TEST_BLOCKLIST: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "google-analytics.com",
    "googletagmanager.com",
    "googletagservices.com",
    "adnxs.com",
    "scorecardresearch.com",
    "chartbeat.com",
    "taboola.com",
    "outbrain.com",
];

/// Intercepts every request of this webview (all contexts, all source kinds incl. workers)
/// and answers blocked hosts with 403. Measures time spent in our handler.
pub fn install_blocker(
    pw: PlatformWebview,
    stats: Arc<Mutex<InterceptStats>>,
    tx: Sender<std::result::Result<(), String>>,
) {
    let r: windows::core::Result<()> = unsafe {
        (|| {
            let core = core(&pw)?;
            let env = pw.environment();
            let wv22: ICoreWebView2_22 = core.cast()?;
            wv22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &HSTRING::from("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
            let mut token = 0i64;
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let t = Instant::now();
                    let mut blocked = false;
                    if let Some(args) = args {
                        let req = args.Request()?;
                        let mut uri = PWSTR::null();
                        req.Uri(&mut uri)?;
                        let uri = take_pwstr(uri);
                        if host_blocked(&uri, TEST_BLOCKLIST) {
                            blocked = true;
                            let resp = env.CreateWebResourceResponse(
                                None::<&IStream>,
                                403,
                                &HSTRING::from("Blocked by NOVA"),
                                &HSTRING::from(""),
                            )?;
                            args.SetResponse(&resp)?;
                        }
                    }
                    let us = t.elapsed().as_secs_f64() * 1e6;
                    if let Ok(mut s) = stats.lock() {
                        s.calls += 1;
                        s.blocked += blocked as u64;
                        s.total_us += us;
                        s.max_us = s.max_us.max(us);
                    }
                    Ok(())
                })),
                &mut token,
            )
        })()
    };
    let _ = tx.send(r.map_err(|e| e.to_string()));
}

#[allow(dead_code)]
pub const TIMEOUT: Duration = Duration::from_secs(30);
