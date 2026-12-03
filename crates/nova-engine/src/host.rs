use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::mpsc;

use nova_security::{check_navigation, url_for_log, NavigationDecision};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{E_POINTER, HWND, RECT};
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

use crate::util::take_pwstr;
use crate::{Bounds, EngineError, EngineEvent, ProfileSpec, Result, ViewId};

pub struct EnvironmentConfig<'a> {
    /// WebView2 user data folder; all profiles live inside it.
    pub user_data_dir: &'a Path,
    pub extensions_enabled: bool,
}

/// Creates the single shared WebView2 environment. Blocks while pumping messages; call on the UI thread
/// before the event loop needs to process other work (e.g. in Tauri `setup`).
///
/// No extra browser arguments are passed: Chromium/SmartScreen protections stay at their defaults.
pub fn create_environment(cfg: EnvironmentConfig<'_>) -> Result<ICoreWebView2Environment> {
    let (tx, rx) = mpsc::channel();
    // WebView2 needs a single-threaded apartment on the UI thread. Tauri's `setup` runs before wry has
    // initialised COM, so do it here. S_FALSE (already initialised as STA) is fine; a thread already in
    // the multi-threaded apartment is a real error because WebView2 cannot work there.
    // SAFETY: called on the UI thread; the matching CoUninitialize is left to process exit on purpose.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(|e| EngineError::WebView2(format!("UI thread COM init failed: {e}")))?;
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: plain COM calls on the UI thread with valid arguments.
    unsafe {
        options.set_are_browser_extensions_enabled(cfg.extensions_enabled);
        let lcid = GetUserDefaultUILanguage();
        let mut lang = [0u16; 85];
        let n = LCIDToLocaleName(lcid as u32, Some(&mut lang), LOCALE_ALLOW_NEUTRAL_NAMES);
        if n > 1 {
            options.set_language(String::from_utf16_lossy(&lang[..(n as usize - 1)]));
        }
        CreateCoreWebView2EnvironmentWithOptions(
            windows::core::PCWSTR::null(),
            &HSTRING::from(cfg.user_data_dir.as_os_str()),
            &ICoreWebView2EnvironmentOptions::from(options),
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
                let r = hr.and_then(|_| env.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                let _ = tx.send(r);
                Ok(())
            })),
        )?;
    }
    let env = webview2_com::wait_with_pump(rx)??;
    tracing::info!("WebView2 environment created");
    Ok(env)
}

enum ViewState {
    Creating,
    Ready(ICoreWebView2Controller),
}

struct View {
    state: ViewState,
    bounds: Bounds,
    visible: bool,
    pending_url: Option<String>,
}

struct Inner {
    env: ICoreWebView2Environment,
    parent: HWND,
    views: HashMap<ViewId, View>,
    next_id: ViewId,
    sink: Rc<dyn Fn(EngineEvent)>,
}

/// Owns all content views of one parent window. `!Send`: lives on the UI thread.
pub struct EngineHost {
    inner: Rc<RefCell<Inner>>,
}

fn rect(b: Bounds) -> RECT {
    RECT { left: b.x, top: b.y, right: b.x + b.width.max(0), bottom: b.y + b.height.max(0) }
}

impl EngineHost {
    pub fn new(env: ICoreWebView2Environment, parent: HWND, sink: impl Fn(EngineEvent) + 'static) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner { env, parent, views: HashMap::new(), next_id: 1, sink: Rc::new(sink) })),
        }
    }

    pub fn environment(&self) -> ICoreWebView2Environment {
        self.inner.borrow().env.clone()
    }

    pub fn view_ids(&self) -> Vec<ViewId> {
        self.inner.borrow().views.keys().copied().collect()
    }

    /// Starts creating a content view. Returns immediately; `EngineEvent::Ready` follows.
    /// Operations issued before it is ready (bounds, visibility, navigation) are applied on creation.
    pub fn create_view(&self, profile: &ProfileSpec, url: &str, bounds: Bounds, visible: bool) -> Result<ViewId> {
        if let NavigationDecision::Block(r) = check_navigation(url) {
            return Err(EngineError::Blocked(r.code()));
        }
        let (env, parent, id) = {
            let mut inner = self.inner.borrow_mut();
            let id = inner.next_id;
            inner.next_id += 1;
            inner
                .views
                .insert(id, View { state: ViewState::Creating, bounds, visible, pending_url: Some(url.to_string()) });
            (inner.env.clone(), inner.parent, id)
        };
        let weak: Weak<RefCell<Inner>> = Rc::downgrade(&self.inner);
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, controller| {
            let Some(inner_rc) = weak.upgrade() else { return Ok(()) };
            let sink = inner_rc.borrow().sink.clone();
            let controller = match hr.and_then(|_| controller.ok_or_else(|| windows::core::Error::from(E_POINTER))) {
                Ok(c) => c,
                Err(e) => {
                    inner_rc.borrow_mut().views.remove(&id);
                    tracing::error!(view = id, error = %e.message(), "content view creation failed");
                    sink(EngineEvent::CreateFailed { view: id, error: e.message().to_string() });
                    return Ok(());
                }
            };
            // The view may have been closed while it was being created.
            let pending = {
                let mut inner = inner_rc.borrow_mut();
                match inner.views.get_mut(&id) {
                    None => None,
                    Some(v) => {
                        v.state = ViewState::Ready(controller.clone());
                        Some((v.bounds, v.visible, v.pending_url.take()))
                    }
                }
            };
            let Some((bounds, visible, url)) = pending else {
                // SAFETY: valid controller, UI thread.
                unsafe {
                    let _ = controller.Close();
                }
                return Ok(());
            };
            if let Err(e) = configure(&controller, id, sink.clone()) {
                tracing::error!(view = id, error = %e, "configuring content view failed");
            }
            // SAFETY: valid controller, UI thread.
            unsafe {
                let _ = controller.SetBounds(rect(bounds));
                let _ = controller.SetIsVisible(visible);
                if let Some(url) = url {
                    if let Ok(core) = controller.CoreWebView2() {
                        let _ = core.Navigate(&HSTRING::from(url));
                    }
                }
            }
            sink(EngineEvent::Ready { view: id });
            Ok(())
        }));

        // SAFETY: COM calls on the UI thread; options object is fully initialized before use.
        unsafe {
            let env10: ICoreWebView2Environment10 =
                env.cast().map_err(|_| EngineError::Unsupported("controller options / profiles"))?;
            let opts = env10.CreateCoreWebView2ControllerOptions()?;
            opts.SetProfileName(&HSTRING::from(profile.engine_name.as_str()))?;
            opts.SetIsInPrivateModeEnabled(profile.in_private)?;
            if let Err(e) = env10.CreateCoreWebView2ControllerWithOptions(parent, &opts, &handler) {
                self.inner.borrow_mut().views.remove(&id);
                return Err(e.into());
            }
        }
        tracing::debug!(view = id, profile = %profile.engine_name, "content view creation started");
        Ok(id)
    }

    fn with_controller<R>(&self, id: ViewId, f: impl FnOnce(&ICoreWebView2Controller) -> R) -> Result<Option<R>> {
        let inner = self.inner.borrow();
        let v = inner.views.get(&id).ok_or(EngineError::NoSuchView(id))?;
        Ok(match &v.state {
            ViewState::Ready(c) => Some(f(c)),
            ViewState::Creating => None,
        })
    }

    pub fn set_bounds(&self, id: ViewId, bounds: Bounds) -> Result<()> {
        if let Some(v) = self.inner.borrow_mut().views.get_mut(&id) {
            v.bounds = bounds;
        }
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { c.SetBounds(rect(bounds)) })?.transpose()?;
        Ok(())
    }

    pub fn set_visible(&self, id: ViewId, visible: bool) -> Result<()> {
        if let Some(v) = self.inner.borrow_mut().views.get_mut(&id) {
            v.visible = visible;
        }
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { c.SetIsVisible(visible) })?.transpose()?;
        Ok(())
    }

    pub fn navigate(&self, id: ViewId, url: &str) -> Result<()> {
        if let NavigationDecision::Block(r) = check_navigation(url) {
            return Err(EngineError::Blocked(r.code()));
        }
        let done = self
            .with_controller(id, |c| {
                // SAFETY: valid controller, UI thread.
                unsafe { c.CoreWebView2().and_then(|core| core.Navigate(&HSTRING::from(url))) }
            })?
            .transpose()?;
        if done.is_none() {
            if let Some(v) = self.inner.borrow_mut().views.get_mut(&id) {
                v.pending_url = Some(url.to_string());
            }
        }
        Ok(())
    }

    /// Must be called when the parent window moves, so popups (selects, menus) open at the right place.
    pub fn notify_parent_moved(&self) {
        for v in self.inner.borrow().views.values() {
            if let ViewState::Ready(c) = &v.state {
                // SAFETY: valid controller, UI thread.
                unsafe {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
            }
        }
    }

    pub fn close(&self, id: ViewId) -> Result<()> {
        let v = self.inner.borrow_mut().views.remove(&id).ok_or(EngineError::NoSuchView(id))?;
        if let ViewState::Ready(c) = v.state {
            // SAFETY: valid controller, UI thread. A view still being created is closed by its callback.
            unsafe { c.Close()? };
        }
        Ok(())
    }

    pub fn close_all(&self) {
        for id in self.view_ids() {
            let _ = self.close(id);
        }
    }

    /// Runs a script in the view's main frame and returns its JSON result. Diagnostics/tests only;
    /// never called with page- or user-provided code.
    pub fn execute_script(&self, id: ViewId, script: &str, done: impl FnOnce(Result<String>) + 'static) -> Result<()> {
        let script = HSTRING::from(script);
        let mut done = Some(done);
        let res = self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread.
            unsafe {
                let core = c.CoreWebView2()?;
                let cb = done.take().expect("callback");
                core.ExecuteScript(
                    &script,
                    &ExecuteScriptCompletedHandler::create(Box::new(move |hr, json| {
                        cb(hr.map(|_| json).map_err(EngineError::from));
                        Ok(())
                    })),
                )
            }
        })?;
        match res {
            Some(r) => r.map_err(EngineError::from),
            None => {
                if let Some(cb) = done.take() {
                    cb(Err(EngineError::WebView2("view not ready".into())));
                }
                Ok(())
            }
        }
    }
}

impl Drop for EngineHost {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// Hardens a fresh controller and wires its events to the sink.
fn configure(controller: &ICoreWebView2Controller, id: ViewId, sink: Rc<dyn Fn(EngineEvent)>) -> Result<()> {
    // SAFETY: COM calls on the UI thread on a just-created controller; handlers only capture
    // `id` and `sink` (no borrow of the host), so re-entrancy cannot double-borrow the RefCell.
    unsafe {
        let core = controller.CoreWebView2()?;
        let settings = core.Settings()?;
        settings.SetIsWebMessageEnabled(false)?; // no window.chrome.webview.postMessage channel to the app
        settings.SetAreHostObjectsAllowed(false)?; // no host objects
        settings.SetAreDevToolsEnabled(true)?; // user-facing DevTools (F12) — a browser feature
        settings.SetIsStatusBarEnabled(true)?;
        let mut token = 0i64;

        // Top-level and frame navigations go through the same policy.
        let make_nav_handler = |top_level: bool| {
            let sink = sink.clone();
            NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                match check_navigation(&uri) {
                    NavigationDecision::Allow => {
                        if top_level {
                            sink(EngineEvent::NavigationStarting { view: id, url: uri });
                        }
                    }
                    NavigationDecision::Block(r) => {
                        args.SetCancel(true)?;
                        tracing::info!(view = id, url = %url_for_log(&uri), reason = r.code(), "navigation blocked");
                        sink(EngineEvent::NavigationBlocked { view: id, url: uri, reason: r.code() });
                    }
                }
                Ok(())
            }))
        };
        core.add_NavigationStarting(&make_nav_handler(true), &mut token)?;
        core.add_FrameNavigationStarting(&make_nav_handler(false), &mut token)?;

        let s = sink.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut ok = BOOL(0);
                args.IsSuccess(&mut ok)?;
                let mut status = 0i32;
                if let Ok(a2) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                    let _ = a2.HttpStatusCode(&mut status);
                }
                s(EngineEvent::NavigationCompleted { view: id, success: ok.as_bool(), http_status: status });
                Ok(())
            })),
            &mut token,
        )?;

        let s = sink.clone();
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let mut p = PWSTR::null();
                    wv.Source(&mut p)?;
                    s(EngineEvent::SourceChanged { view: id, url: take_pwstr(p) });
                }
                Ok(())
            })),
            &mut token,
        )?;

        let s = sink.clone();
        core.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let mut p = PWSTR::null();
                    wv.DocumentTitle(&mut p)?;
                    s(EngineEvent::TitleChanged { view: id, title: take_pwstr(p) });
                }
                Ok(())
            })),
            &mut token,
        )?;

        // Web messaging is disabled in settings, so this must never fire. It is registered anyway as a
        // tripwire: if a future WebView2 change re-enabled the channel, messages are dropped and reported.
        let s = sink.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, _| {
                tracing::warn!(view = id, "unexpected web message from page dropped");
                s(EngineEvent::WebMessageDropped { view: id });
                Ok(())
            })),
            &mut token,
        )?;

        let s = sink.clone();
        core.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut p = PWSTR::null();
                args.Uri(&mut p)?;
                args.SetHandled(true)?; // no unmanaged popup windows
                s(EngineEvent::NewWindowRequested { view: id, url: take_pwstr(p) });
                Ok(())
            })),
            &mut token,
        )?;

        if let Ok(core18) = core.cast::<ICoreWebView2_18>() {
            let s = sink.clone();
            core18.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut p = PWSTR::null();
                    args.Uri(&mut p)?;
                    let uri = take_pwstr(p);
                    // Launching other apps needs an explicit user prompt (later stage); refuse for now.
                    args.SetCancel(true)?;
                    tracing::info!(view = id, url = %url_for_log(&uri), "external protocol launch refused");
                    s(EngineEvent::NavigationBlocked { view: id, url: uri, reason: "external-protocol" });
                    Ok(())
                })),
                &mut token,
            )?;
        }

        let s = sink;
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                if let Some(args) = args {
                    let _ = args.ProcessFailedKind(&mut kind);
                }
                tracing::warn!(view = id, kind = kind.0, "browser process failed");
                s(EngineEvent::ProcessFailed { view: id, kind: kind.0 });
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
