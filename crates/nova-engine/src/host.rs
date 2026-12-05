use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::mpsc;

use nova_security::{check_navigation, url_for_log, NavigationDecision};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{w, PCWSTR};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Foundation::{E_POINTER, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{
    CoInitializeEx, IStream, COINIT_APARTMENTTHREADED, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::util::{take_pwstr, take_pwstr_secret};
use crate::{
    active_shortcut, Bounds, ColorScheme, EngineError, EngineEvent, HistoryAction, ProfileSpec, Result, ViewId,
};
use crate::{DocumentScript, FilterStats, RequestFilter, RequestInfo, ResourceKind};

mod downloads;
mod extensions;
pub use downloads::DownloadAction;
pub use extensions::ExtensionInfo;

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
    /// Our own child window holding the controller. We own its z-order, bounds and visibility.
    host: HWND,
    bounds: Bounds,
    visible: bool,
    pending_url: Option<String>,
    /// When the view was last hidden (`None` while shown); background sleep counts from here (D-025).
    hidden_since: Option<std::time::Instant>,
    /// Engine profile name (also for InPrivate views).
    profile: Rc<str>,
    /// The installed document script (D-029).
    doc_script: DocScriptSlot,
}

/// Which document script a view has: a generation (bumped on every change) and the id WebView2 gave it.
type DocScriptSlot = Rc<RefCell<(u64, Option<String>)>>;

struct Inner {
    env: ICoreWebView2Environment,
    parent: HWND,
    views: HashMap<ViewId, View>,
    next_id: ViewId,
    sink: Rc<dyn Fn(EngineEvent)>,
    color_scheme: ColorScheme,
    /// Content blocking (D-021); shared with every view's request handler, so it can be set or cleared any time.
    filter: Rc<RefCell<Option<RequestFilter>>>,
    filter_stats: Rc<RefCell<FilterStats>>,
    /// Profile name of each non-InPrivate view (D-022). A profile object is taken fresh from a live view for
    /// every extension call: one kept from a view that later closed stops working.
    view_profiles: HashMap<ViewId, String>,
    /// Extension operations waiting for a profile's first view.
    profile_waiting: HashMap<String, Vec<extensions::ProfileOp>>,
    /// Hidden views opened only to reach a profile.
    profile_helpers: Vec<ViewId>,
    /// Running downloads of every view (Stage 11).
    downloads: downloads::Downloads,
    /// Document script chooser for all views (D-029).
    doc_script: Option<DocumentScript>,
    /// Rounded page corners, physical pixels (D-029); 0 = square.
    corner_radius: i32,
}

/// Owns all content views of one parent window. `!Send`: lives on the UI thread.
pub struct EngineHost {
    inner: Rc<RefCell<Inner>>,
}

const HOST_CLASS: PCWSTR = w!("NovaContentHost");

unsafe extern "system" fn host_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // The controller paints the whole client area; skipping erase avoids a white flash on resize/show.
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    // SAFETY: forwarding the unmodified message to the default procedure.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Creates the child window that hosts one controller, placed on top of its siblings (the UI webview).
fn create_host_window(parent: HWND, b: Bounds, visible: bool) -> Result<HWND> {
    thread_local! { static REGISTERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
    // SAFETY: Win32 calls on the UI thread with valid arguments; the class name is a static string.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        if !REGISTERED.get() {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(host_wndproc),
                hInstance: instance.into(),
                lpszClassName: HOST_CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(windows::core::Error::from_thread().into());
            }
            REGISTERED.set(true);
        }
        let mut style = WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
        if visible {
            style |= WS_VISIBLE;
        }
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            HOST_CLASS,
            PCWSTR::null(),
            style,
            b.x,
            b.y,
            b.width.max(0),
            b.height.max(0),
            Some(parent),
            None,
            Some(instance.into()),
            None,
        )?;
        raise(hwnd);
        Ok(hwnd)
    }
}

/// Clips a host window (and the page inside it) to a rounded rectangle; radius 0 removes the clip.
fn round_corners(hwnd: HWND, b: Bounds, radius: i32) {
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn, HRGN};
    // SAFETY: our own window, UI thread. The system owns the region after SetWindowRgn succeeds.
    unsafe {
        if radius <= 0 {
            SetWindowRgn(hwnd, Some(HRGN::default()), true);
            return;
        }
        let rgn = CreateRoundRectRgn(0, 0, b.width.max(0) + 1, b.height.max(0) + 1, radius * 2, radius * 2);
        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(rgn.into());
        }
    }
}

/// Puts a host window above its siblings (the UI webview) without activating it.
fn raise(hwnd: HWND) {
    // SAFETY: plain Win32 call; a stale handle only makes it fail.
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Replaces a view's document script. WebView2 hands out the id asynchronously; an id that arrives after a
/// newer change (the generation moved on) is removed again, so a view never keeps two scripts.
fn install_document_script(controller: &ICoreWebView2Controller, slot: &DocScriptSlot, script: Option<String>) {
    // SAFETY: COM calls on the UI thread on a live controller; the handler only touches the shared slot.
    unsafe {
        let Ok(core) = controller.CoreWebView2() else { return };
        let gen = {
            let mut s = slot.borrow_mut();
            s.0 += 1;
            if let Some(old) = s.1.take() {
                let _ = core.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(old));
            }
            s.0
        };
        let Some(script) = script else { return };
        let slot = slot.clone();
        let core2 = core.clone();
        let r = core.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(script),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |hr, id| {
                if let Err(e) = hr {
                    tracing::warn!(error = %e, "document script not installed");
                    return Ok(());
                }
                let mut s = slot.borrow_mut();
                if s.0 == gen {
                    s.1 = Some(id);
                } else {
                    let _ = core2.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
                }
                Ok(())
            })),
        );
        if let Err(e) = r {
            tracing::warn!(error = %e, "document script not installed");
        }
    }
}

/// Controller bounds inside its host window.
fn inner_rect(b: Bounds) -> RECT {
    RECT { left: 0, top: 0, right: b.width.max(0), bottom: b.height.max(0) }
}

impl EngineHost {
    pub fn new(env: ICoreWebView2Environment, parent: HWND, sink: impl Fn(EngineEvent) + 'static) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                env,
                parent,
                views: HashMap::new(),
                next_id: 1,
                sink: Rc::new(sink),
                color_scheme: ColorScheme::Auto,
                filter: Rc::new(RefCell::new(None)),
                filter_stats: Rc::new(RefCell::new(FilterStats::default())),
                view_profiles: HashMap::new(),
                profile_waiting: HashMap::new(),
                profile_helpers: Vec::new(),
                downloads: Default::default(),
                doc_script: None,
                corner_radius: 0,
            })),
        }
    }

    /// Sets (or clears) the request filter used by all views, current and future.
    pub fn set_request_filter(&self, filter: Option<RequestFilter>) {
        *self.inner.borrow().filter.borrow_mut() = filter;
    }

    /// Sets (or clears) the document script chooser and applies it to every view; pages get the new script
    /// from their next document on.
    pub fn set_document_script(&self, chooser: Option<DocumentScript>) {
        self.inner.borrow_mut().doc_script = chooser.clone();
        let views: Vec<(ICoreWebView2Controller, Rc<str>, DocScriptSlot)> = self
            .inner
            .borrow()
            .views
            .values()
            .filter_map(|v| match &v.state {
                ViewState::Ready(c) => Some((c.clone(), v.profile.clone(), v.doc_script.clone())),
                ViewState::Creating => None,
            })
            .collect();
        for (c, profile, slot) in views {
            let script = chooser.as_ref().and_then(|f| f(&profile));
            install_document_script(&c, &slot, script);
        }
    }

    /// Rounds the corners of every page (physical pixels; 0 = square). Pages are native windows above the
    /// interface, so CSS cannot round them: their host windows get a rounded window region instead.
    pub fn set_corner_radius(&self, radius: i32) {
        let views: Vec<(HWND, Bounds)> = {
            let mut inner = self.inner.borrow_mut();
            inner.corner_radius = radius.max(0);
            inner.views.values().map(|v| (v.host, v.bounds)).collect()
        };
        for (host, b) in views {
            round_corners(host, b, radius);
        }
    }

    /// Handler timing since the last reset (measurements).
    pub fn take_filter_stats(&self) -> FilterStats {
        std::mem::take(&mut *self.inner.borrow().filter_stats.borrow_mut())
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
        let (parent, radius) = {
            let i = self.inner.borrow();
            (i.parent, i.corner_radius)
        };
        let host = create_host_window(parent, bounds, visible)?;
        round_corners(host, bounds, radius);
        let (env, id) = {
            let mut inner = self.inner.borrow_mut();
            let id = inner.next_id;
            inner.next_id += 1;
            inner.views.insert(
                id,
                View {
                    state: ViewState::Creating,
                    host,
                    bounds,
                    visible,
                    pending_url: Some(url.to_string()),
                    hidden_since: (!visible).then(std::time::Instant::now),
                    profile: Rc::from(profile.engine_name.as_str()),
                    doc_script: Rc::new(RefCell::new((0, None))),
                },
            );
            (inner.env.clone(), id)
        };
        let weak: Weak<RefCell<Inner>> = Rc::downgrade(&self.inner);
        let profile_name: Rc<str> = Rc::from(profile.engine_name.as_str());
        let in_private = profile.in_private;
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, controller| {
            let Some(inner_rc) = weak.upgrade() else { return Ok(()) };
            let sink = inner_rc.borrow().sink.clone();
            let controller = match hr.and_then(|_| controller.ok_or_else(|| windows::core::Error::from(E_POINTER))) {
                Ok(c) => c,
                Err(e) => {
                    let Some(v) = inner_rc.borrow_mut().views.remove(&id) else {
                        return Ok(()); // closed while being created; its host window is already gone
                    };
                    // SAFETY: our own window, UI thread.
                    unsafe {
                        let _ = DestroyWindow(v.host);
                    }
                    tracing::error!(view = id, error = %e.message(), "content view creation failed");
                    sink(EngineEvent::CreateFailed { view: id, error: e.message().to_string() });
                    return Ok(());
                }
            };
            // The view may have been closed while it was being created.
            let pending = {
                let mut inner = inner_rc.borrow_mut();
                let chooser = inner.doc_script.clone();
                match inner.views.get_mut(&id) {
                    None => None,
                    Some(v) => {
                        v.state = ViewState::Ready(controller.clone());
                        let script = chooser.and_then(|f| f(&v.profile));
                        Some((v.bounds, v.visible, v.pending_url.take(), v.doc_script.clone(), script))
                    }
                }
            };
            let Some((bounds, visible, url, slot, script)) = pending else {
                // SAFETY: valid controller, UI thread.
                unsafe {
                    let _ = controller.Close();
                }
                return Ok(());
            };
            let (scheme, blocking) = {
                let i = inner_rc.borrow();
                let b = Blocking {
                    downloads: i.downloads.clone(),
                    env: i.env.clone(),
                    filter: i.filter.clone(),
                    stats: i.filter_stats.clone(),
                    profile: profile_name.clone(),
                };
                (i.color_scheme, b)
            };
            if let Err(e) = configure(&controller, id, sink.clone(), scheme, blocking) {
                tracing::error!(view = id, error = %e, "configuring content view failed");
            }
            // Before the first navigation, so the first page already has it.
            install_document_script(&controller, &slot, script);
            // SAFETY: valid controller, UI thread.
            unsafe {
                let _ = controller.SetBounds(inner_rect(bounds));
                let _ = controller.SetIsVisible(visible);
                if let Some(url) = url {
                    if let Ok(core) = controller.CoreWebView2() {
                        let _ = core.Navigate(&HSTRING::from(url));
                    }
                }
            }
            // Extension operations that waited for this profile can run now.
            if !in_private {
                let ops = inner_rc.borrow_mut().profile_ready(id, &profile_name, extensions::profile_of(&controller));
                for (op, p) in ops {
                    op(p);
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
            if let Err(e) = env10.CreateCoreWebView2ControllerWithOptions(host, &opts, &handler) {
                self.inner.borrow_mut().views.remove(&id);
                let _ = DestroyWindow(host);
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

    /// Mutes or unmutes a page (D-029). `EngineEvent::AudioChanged` follows.
    pub fn set_muted(&self, id: ViewId, muted: bool) -> Result<()> {
        self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread.
            unsafe {
                let core8: ICoreWebView2_8 = c
                    .CoreWebView2()?
                    .cast()
                    .map_err(|_| EngineError::Unsupported("muting (WebView2 runtime too old)"))?;
                core8.SetIsMuted(muted)?;
            }
            Ok::<(), EngineError>(())
        })?
        .transpose()?;
        Ok(())
    }

    pub fn set_bounds(&self, id: ViewId, bounds: Bounds) -> Result<()> {
        let (host, radius) = {
            let mut inner = self.inner.borrow_mut();
            let radius = inner.corner_radius;
            let v = inner.views.get_mut(&id).ok_or(EngineError::NoSuchView(id))?;
            let resized = (v.bounds.width, v.bounds.height) != (bounds.width, bounds.height);
            v.bounds = bounds;
            (v.host, resized.then_some(radius))
        };
        if let Some(r) = radius {
            round_corners(host, bounds, r);
        }
        // SAFETY: our own window, UI thread.
        unsafe {
            SetWindowPos(
                host,
                None,
                bounds.x,
                bounds.y,
                bounds.width.max(0),
                bounds.height.max(0),
                SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { c.SetBounds(inner_rect(bounds)) })?.transpose()?;
        Ok(())
    }

    pub fn set_visible(&self, id: ViewId, visible: bool) -> Result<()> {
        let host = {
            let mut inner = self.inner.borrow_mut();
            let v = inner.views.get_mut(&id).ok_or(EngineError::NoSuchView(id))?;
            v.visible = visible;
            v.hidden_since = if visible { None } else { v.hidden_since.or_else(|| Some(std::time::Instant::now())) };
            v.host
        };
        // SAFETY: our own window, UI thread.
        unsafe {
            let _ = ShowWindow(host, if visible { SW_SHOWNA } else { SW_HIDE });
        }
        if visible {
            raise(host);
        }
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe {
            c.SetIsVisible(visible)?;
            set_memory_target(c, visible);
            Ok::<_, windows::core::Error>(())
        })?
        .transpose()?;
        Ok(())
    }

    /// Puts views to sleep that have been hidden for at least `after` (WebView2 `TrySuspend`: scripts and timers
    /// stop, memory is trimmed). WebView2 refuses pages that play audio; a sleeping view wakes when shown or when
    /// NOVA navigates or scripts it. Helper views are skipped. Returns how many suspends were requested.
    pub fn suspend_hidden(&self, after: std::time::Duration) -> usize {
        let targets: Vec<(ViewId, ICoreWebView2Controller)> = {
            let inner = self.inner.borrow();
            inner
                .views
                .iter()
                .filter(|(id, v)| {
                    !v.visible
                        && v.hidden_since.is_some_and(|t| t.elapsed() >= after)
                        && !inner.profile_helpers.contains(id)
                })
                .filter_map(|(id, v)| match &v.state {
                    ViewState::Ready(c) => Some((*id, c.clone())),
                    ViewState::Creating => None,
                })
                .collect()
        };
        let mut n = 0;
        for (id, c) in targets {
            // SAFETY: valid controller, UI thread.
            unsafe {
                let Ok(core) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_3>()) else { continue };
                let mut suspended = BOOL(0);
                if core.IsSuspended(&mut suspended).is_err() || suspended.as_bool() {
                    continue;
                }
                let handler = TrySuspendCompletedHandler::create(Box::new(move |hr, ok| {
                    tracing::debug!(view = id, ok, hr = ?hr, "background sleep");
                    Ok(())
                }));
                if core.TrySuspend(&handler).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// Is this view asleep? `None` while it is being created or unknown (diagnostics and tests).
    pub fn is_view_suspended(&self, id: ViewId) -> Option<bool> {
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { is_suspended(c) }).ok().flatten()
    }

    /// Views currently asleep (diagnostics and benchmarks).
    pub fn suspended_views(&self) -> usize {
        let inner = self.inner.borrow();
        inner
            .views
            .values()
            .filter(|v| match &v.state {
                // SAFETY: valid controller, UI thread.
                ViewState::Ready(c) => unsafe { is_suspended(c) },
                ViewState::Creating => false,
            })
            .count()
    }

    /// Sets `prefers-color-scheme` for every profile in use now and for views created later.
    pub fn set_color_scheme(&self, scheme: ColorScheme) {
        let controllers: Vec<ICoreWebView2Controller> = {
            let mut inner = self.inner.borrow_mut();
            inner.color_scheme = scheme;
            inner
                .views
                .values()
                .filter_map(|v| match &v.state {
                    ViewState::Ready(c) => Some(c.clone()),
                    ViewState::Creating => None,
                })
                .collect()
        };
        for c in controllers {
            apply_color_scheme(&c, scheme);
        }
    }

    /// Gives keyboard focus to a view (e.g. after switching tabs with a shortcut from inside a page).
    pub fn focus(&self, id: ViewId) -> Result<()> {
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) })?
            .transpose()?;
        Ok(())
    }

    /// Opens the DevTools window of a view (F12 inside a page works natively; this is for the UI and the palette).
    pub fn open_devtools(&self, id: ViewId) -> Result<()> {
        // SAFETY: valid controller, UI thread.
        self.with_controller(id, |c| unsafe { c.CoreWebView2()?.OpenDevToolsWindow() })?.transpose()?;
        Ok(())
    }

    /// Native window hosting a view (diagnostics and tests).
    pub fn host_window(&self, id: ViewId) -> Option<HWND> {
        self.inner.borrow().views.get(&id).map(|v| v.host)
    }

    pub fn navigate(&self, id: ViewId, url: &str) -> Result<()> {
        if let NavigationDecision::Block(r) = check_navigation(url) {
            return Err(EngineError::Blocked(r.code()));
        }
        let done = self
            .with_controller(id, |c| {
                // SAFETY: valid controller, UI thread.
                unsafe {
                    wake(c);
                    c.CoreWebView2().and_then(|core| core.Navigate(&HSTRING::from(url)))
                }
            })?
            .transpose()?;
        if done.is_none() {
            if let Some(v) = self.inner.borrow_mut().views.get_mut(&id) {
                v.pending_url = Some(url.to_string());
            }
        }
        Ok(())
    }

    /// Back / forward / reload / stop. A no-op while the view is still being created.
    pub fn history(&self, id: ViewId, action: HistoryAction) -> Result<()> {
        self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread.
            unsafe {
                wake(c);
                let core = c.CoreWebView2()?;
                match action {
                    HistoryAction::Back => core.GoBack(),
                    HistoryAction::Forward => core.GoForward(),
                    HistoryAction::Reload => core.Reload(),
                    HistoryAction::Stop => core.Stop(),
                }
            }
        })?
        .transpose()?;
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
        let v = {
            let mut i = self.inner.borrow_mut();
            i.profile_helpers.retain(|h| *h != id);
            i.view_profiles.remove(&id);
            i.views.remove(&id).ok_or(EngineError::NoSuchView(id))?
        };
        // SAFETY: valid controller and our own window, UI thread. A view still being created fails its
        // creation once the host window is gone, and its callback cleans up.
        unsafe {
            let closed = match v.state {
                ViewState::Ready(c) => c.Close(),
                ViewState::Creating => Ok(()),
            };
            let _ = DestroyWindow(v.host);
            closed?;
        }
        Ok(())
    }

    pub fn close_all(&self) {
        for id in self.view_ids() {
            let _ = self.close(id);
        }
    }

    /// Runs a script in the view's main frame and returns its JSON result. Used by diagnostics, tests and
    /// NOVA's own fixed scripts (reading mode); never called with page- or user-provided code.
    pub fn execute_script(&self, id: ViewId, script: &str, done: impl FnOnce(Result<String>) + 'static) -> Result<()> {
        let script = HSTRING::from(script);
        let mut done = Some(done);
        let res = self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread.
            unsafe {
                wake(c);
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

    /// Calls a DevTools protocol method on the view (self-test only: e.g. a trusted click for checks that
    /// need user activation, like Picture-in-Picture). Never exposed to the UI or to pages.
    #[doc(hidden)]
    pub fn devtools_protocol(
        &self,
        id: ViewId,
        method: &str,
        params_json: &str,
        done: impl FnOnce(Result<String>) + 'static,
    ) -> Result<()> {
        let (method, params) = (HSTRING::from(method), HSTRING::from(params_json));
        let mut done = Some(done);
        let res = self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread.
            unsafe {
                wake(c);
                let core = c.CoreWebView2()?;
                let cb = done.take().expect("callback");
                core.CallDevToolsProtocolMethod(
                    &method,
                    &params,
                    &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, json| {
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

    /// Captures the currently visible area of a view (JPEG, or PNG when `png`) and hands the encoded bytes to `done`.
    pub fn capture_preview(&self, id: ViewId, png: bool, done: impl FnOnce(Result<Vec<u8>>) + 'static) -> Result<()> {
        let mut done = Some(done);
        let res = self.with_controller(id, |c| {
            // SAFETY: valid controller, UI thread; the stream is kept alive by the completion closure.
            unsafe {
                wake(c);
                let core = c.CoreWebView2()?;
                let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
                let format = if png {
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG
                } else {
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG
                };
                let cb = done.take().expect("callback");
                let kept = stream.clone();
                core.CapturePreview(
                    format,
                    &stream,
                    &CapturePreviewCompletedHandler::create(Box::new(move |hr| {
                        // SAFETY: the capture has completed, so the stream is no longer written to.
                        cb(hr.map_err(EngineError::from).and_then(|_| read_stream(&kept)));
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
/// Hidden views ask WebView2 to keep memory low (ICoreWebView2_19, best effort).
fn set_memory_target(c: &ICoreWebView2Controller, visible: bool) {
    let level = if visible {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    };
    // SAFETY: valid controller, UI thread.
    unsafe {
        if let Ok(core) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_19>()) {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    }
}

/// # Safety
/// Valid controller, UI thread.
unsafe fn is_suspended(c: &ICoreWebView2Controller) -> bool {
    let mut b = BOOL(0);
    unsafe {
        c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_3>()).and_then(|w| w.IsSuspended(&mut b)).is_ok()
            && b.as_bool()
    }
}

/// Resumes a sleeping view before NOVA navigates, scripts or captures it (D-025).
///
/// # Safety
/// Valid controller, UI thread.
unsafe fn wake(c: &ICoreWebView2Controller) {
    unsafe {
        if is_suspended(c) {
            if let Ok(w) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_3>()) {
                let _ = w.Resume();
            }
        }
    }
}

fn apply_color_scheme(c: &ICoreWebView2Controller, scheme: ColorScheme) {
    let value = match scheme {
        ColorScheme::Auto => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        ColorScheme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        ColorScheme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    };
    // SAFETY: valid controller, UI thread.
    unsafe {
        if let Ok(profile) = c.CoreWebView2().and_then(|w| w.cast::<ICoreWebView2_13>()).and_then(|w| w.Profile()) {
            if let Err(e) = profile.SetPreferredColorScheme(value) {
                tracing::warn!(error = %e.message(), "setting preferred colour scheme failed");
            }
        }
    }
}

struct Blocking {
    downloads: downloads::Downloads,
    env: ICoreWebView2Environment,
    filter: Rc<RefCell<Option<RequestFilter>>>,
    stats: Rc<RefCell<FilterStats>>,
    profile: Rc<str>,
}

fn resource_kind(c: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> ResourceKind {
    match c {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => ResourceKind::Subdocument,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => ResourceKind::Stylesheet,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => ResourceKind::Image,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_TEXT_TRACK => ResourceKind::Media,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => ResourceKind::Font,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => ResourceKind::Script,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH
        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_EVENT_SOURCE => ResourceKind::Xhr,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => ResourceKind::WebSocket,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => ResourceKind::Ping,
        _ => ResourceKind::Other,
    }
}

/// Request interception for content blocking (D-021). The page's own top-level document is never filtered.
unsafe fn install_blocking(core: &ICoreWebView2, id: ViewId, b: Blocking, top_nav: Rc<RefCell<String>>) -> Result<()> {
    unsafe {
        let added = match core.cast::<ICoreWebView2_22>() {
            Ok(c22) => c22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &HSTRING::from("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            ),
            Err(_) => core.AddWebResourceRequestedFilter(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
        };
        added?;
        let mut token = 0i64;
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |wv, args| {
                let filter = b.filter.borrow().clone();
                let (Some(filter), Some(args), Some(wv)) = (filter, args, wv) else { return Ok(()) };
                let t = std::time::Instant::now();
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER;
                args.ResourceContext(&mut ctx)?;
                let kind = resource_kind(ctx);
                let is_top = kind == ResourceKind::Subdocument && *top_nav.borrow() == uri;
                let mut blocked = false;
                if !is_top && (uri.starts_with("https://") || uri.starts_with("http://") || uri.starts_with("ws")) {
                    let mut src = PWSTR::null();
                    wv.Source(&mut src)?;
                    let page = take_pwstr(src);
                    blocked = filter(&RequestInfo { view: id, profile: &b.profile, url: &uri, page_url: &page, kind });
                    if blocked {
                        let resp = b.env.CreateWebResourceResponse(
                            None::<&windows::Win32::System::Com::IStream>,
                            403,
                            &HSTRING::from("Blocked by NOVA"),
                            &HSTRING::from(""),
                        )?;
                        args.SetResponse(&resp)?;
                    }
                }
                let us = t.elapsed().as_secs_f64() * 1e6;
                let mut s = b.stats.borrow_mut();
                s.calls += 1;
                s.blocked += blocked as u64;
                s.total_us += us;
                s.max_us = s.max_us.max(us);
                Ok(())
            })),
            &mut token,
        )?;
        Ok(())
    }
}

fn configure(
    controller: &ICoreWebView2Controller,
    id: ViewId,
    sink: Rc<dyn Fn(EngineEvent)>,
    scheme: ColorScheme,
    blocking: Blocking,
) -> Result<()> {
    apply_color_scheme(controller, scheme);
    // SAFETY: COM calls on the UI thread on a just-created controller; handlers only capture
    // `id` and `sink` (no borrow of the host), so re-entrancy cannot double-borrow the RefCell.
    unsafe {
        let core = controller.CoreWebView2()?;
        downloads::wire(&core, id, sink.clone(), blocking.downloads.clone())?;
        let settings = core.Settings()?;
        // Enabled only for the login-capture script, which hides the channel from page scripts (D-020).
        settings.SetIsWebMessageEnabled(true)?;
        settings.SetAreHostObjectsAllowed(false)?; // no host objects
        settings.SetAreDevToolsEnabled(true)?; // user-facing DevTools (F12) — a browser feature
        settings.SetIsStatusBarEnabled(true)?;
        // WebView2's own password saving stays off: logins are stored only in NOVA's vault (D-020).
        if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
            s4.SetIsPasswordAutosaveEnabled(false)?;
        }
        let mut token = 0i64;

        // The current top-level navigation (also after redirects): never filtered as a frame request.
        let top_nav = Rc::new(RefCell::new(String::new()));
        let (nav_filter, nav_profile) = (blocking.filter.clone(), blocking.profile.clone());
        if let Err(e) = install_blocking(&core, id, blocking, top_nav.clone()) {
            tracing::error!(view = id, error = %e, "request filter not installed");
        }

        // Top-level and frame navigations go through the same policy.
        let make_nav_handler = |top_level: bool| {
            let sink = sink.clone();
            let top_nav = top_nav.clone();
            let (nav_filter, nav_profile) = (nav_filter.clone(), nav_profile.clone());
            NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                match check_navigation(&uri) {
                    NavigationDecision::Allow => {
                        if top_level {
                            top_nav.borrow_mut().clone_from(&uri);
                            // Same thread and order as the page's requests: per-page counters reset before them.
                            let f = nav_filter.borrow().clone();
                            if let Some(f) = f {
                                let kind = ResourceKind::Document;
                                f(&RequestInfo { view: id, profile: &nav_profile, url: &uri, page_url: &uri, kind });
                            }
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

        if let Ok(core2) = core.cast::<ICoreWebView2_2>() {
            let s = sink.clone();
            core2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                    s(EngineEvent::DomContentLoaded { view: id });
                    Ok(())
                })),
                &mut token,
            )?;
        }

        let s = sink.clone();
        core.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                s(EngineEvent::CloseRequested { view: id });
                Ok(())
            })),
            &mut token,
        )?;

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
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |wv, _| {
                if let Some(wv) = wv {
                    let (mut back, mut fwd) = (BOOL::default(), BOOL::default());
                    wv.CanGoBack(&mut back)?;
                    wv.CanGoForward(&mut fwd)?;
                    s(EngineEvent::HistoryChanged {
                        view: id,
                        can_go_back: back.as_bool(),
                        can_go_forward: fwd.as_bool(),
                    });
                }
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

        // Sound (D-029): playing and muted state, both reported on either change.
        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            let report = {
                let s = sink.clone();
                move |wv: &ICoreWebView2_8| {
                    let (mut playing, mut muted) = (BOOL(0), BOOL(0));
                    let _ = wv.IsDocumentPlayingAudio(&mut playing);
                    let _ = wv.IsMuted(&mut muted);
                    s(EngineEvent::AudioChanged { view: id, playing: playing.as_bool(), muted: muted.as_bool() });
                }
            };
            let r1 = report.clone();
            core8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |wv, _| {
                    if let Some(wv) = wv.and_then(|w| w.cast::<ICoreWebView2_8>().ok()) {
                        r1(&wv);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core8.add_IsMutedChanged(
                &IsMutedChangedEventHandler::create(Box::new(move |wv, _| {
                    if let Some(wv) = wv.and_then(|w| w.cast::<ICoreWebView2_8>().ok()) {
                        report(&wv);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }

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

        // Registered before the first navigation, so it runs ahead of every page script.
        core.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(crate::login::CAPTURE_SCRIPT),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |hr, _| {
                if let Err(e) = hr {
                    tracing::error!(view = id, error = %e, "login capture script not installed");
                }
                Ok(())
            })),
        )?;

        // Top frame only (frames have their own event, which is not subscribed). The page address is taken
        // from WebView2; the message is untrusted and must parse as a login report.
        let s = sink.clone();
        core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut p = PWSTR::null();
                args.Source(&mut p)?;
                let url = take_pwstr(p);
                let mut m = PWSTR::null();
                let mut msg = match args.TryGetWebMessageAsString(&mut m) {
                    Ok(()) => take_pwstr_secret(m),
                    Err(_) => String::new(),
                };
                match crate::login::parse_message(&msg) {
                    Some((username, password)) => s(EngineEvent::LoginSubmitted { view: id, url, username, password }),
                    None => {
                        tracing::warn!(view = id, "unexpected web message from page dropped");
                        s(EngineEvent::WebMessageDropped { view: id });
                    }
                }
                zeroize::Zeroize::zeroize(&mut msg);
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
                let mut user = BOOL(0);
                let _ = args.IsUserInitiated(&mut user);
                args.SetHandled(true)?; // no unmanaged popup windows; the app opens a tab
                s(EngineEvent::NewWindowRequested { view: id, url: take_pwstr(p), user_initiated: user.as_bool() });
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

        // Favicons (ICoreWebView2_15, best effort): fetched as PNG whenever the page's icon changes.
        if let Ok(core15) = core.cast::<ICoreWebView2_15>() {
            let s = sink.clone();
            core15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |wv, _| {
                    let Some(wv) = wv.and_then(|w| w.cast::<ICoreWebView2_15>().ok()) else { return Ok(()) };
                    let s = s.clone();
                    let done = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                        let png = match (hr, stream) {
                            // SAFETY: the stream is owned by this callback and not written elsewhere.
                            (Ok(()), Some(st)) => read_stream(&st).unwrap_or_default(),
                            _ => vec![],
                        };
                        s(EngineEvent::FaviconChanged { view: id, png });
                        Ok(())
                    }));
                    wv.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done)?;
                    Ok(())
                })),
                &mut token,
            )?;
        }

        // The page got keyboard focus (click or tab into it): split view moves the focused half here.
        let s = sink.clone();
        controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                s(EngineEvent::Focused { view: id });
                Ok(())
            })),
            &mut token,
        )?;

        // App shortcuts must work while the page has focus. Only the keys of the keymap (`active_shortcut`) are taken;
        // everything else (including WebView2's own reload/back/find/zoom keys) passes through untouched.
        let s = sink.clone();
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN {
                    return Ok(());
                }
                let mut vk = 0u32;
                args.VirtualKey(&mut vk)?;
                let down = |k: u16| GetKeyState(k as i32) < 0;
                let (ctrl, shift, alt) = (down(0x11), down(0x10), down(0x12));
                // AltGr (right Alt, reported as Ctrl+Alt) types characters such as ą or @: never a shortcut.
                let alt_gr = down(0xA5);
                if let Some(shortcut) = active_shortcut(vk, ctrl, shift, alt).filter(|_| !alt_gr) {
                    args.SetHandled(true)?;
                    s(EngineEvent::Shortcut { view: id, shortcut });
                }
                Ok(())
            })),
            &mut token,
        )?;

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

/// Reads a whole COM stream from the start.
///
/// # Safety
/// `stream` must be a valid stream not concurrently written to.
unsafe fn read_stream(stream: &IStream) -> Result<Vec<u8>> {
    let mut stat = STATSTG::default();
    // SAFETY: per the function contract.
    unsafe {
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let len = usize::try_from(stat.cbSize).map_err(|_| EngineError::WebView2("capture too large".into()))?;
        let mut buf = vec![0u8; len];
        let mut read = 0u32;
        stream.Read(buf.as_mut_ptr().cast(), len as u32, Some(&mut read)).ok()?;
        buf.truncate(read as usize);
        Ok(buf)
    }
}
