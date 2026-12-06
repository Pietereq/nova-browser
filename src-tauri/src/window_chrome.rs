//! Frameless main window with our own caption buttons that still behave like native ones on Windows 11:
//! Snap Layouts on hovering maximize, system hover/press semantics, double-click and drag on the title area.
//!
//! How it works:
//! - The top-level window (tao) is subclassed. `WM_NCHITTEST` returns `HTMINBUTTON` / `HTMAXBUTTON` / `HTCLOSE` inside
//!   the button rectangles reported by the UI. Windows shows the Snap Layouts flyout for `HTMAXBUTTON`.
//! - The UI webview's windows belong to the WebView2 browser process, so a hit test can never be passed down through
//!   them to our window. An invisible layered child window of ours sits above the buttons and answers the same button
//!   codes itself, handling hover, press and click like the top-level window does (D-029: an earlier version answered
//!   `HTTRANSPARENT` there, which sent real mouse input into the webview, so the buttons did nothing).
//! - The buttons are drawn in HTML. Hover/pressed/maximized state is pushed to the UI as `window://caption` events;
//!   clicks are performed natively (`WM_SYSCOMMAND`).

use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use ts_rs::TS;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetStockObject, ScreenToClient, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::core::CssRect;

pub const CAPTION_EVENT: &str = "window://caption";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CaptionButton {
    Minimize,
    Maximize,
    Close,
}

/// Button rectangles in CSS pixels of the UI webview (which fills the window's client area).
#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[ts(export)]
pub struct CaptionRects {
    pub minimize: CssRect,
    pub maximize: CssRect,
    pub close: CssRect,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CaptionState {
    pub hover: Option<CaptionButton>,
    pub pressed: Option<CaptionButton>,
    pub maximized: bool,
}

/// Physical client-area rectangles, or `None` when the current layout shows no caption buttons.
#[derive(Default)]
struct Shared {
    buttons: Option<[(CaptionButton, RECT); 3]>,
    hover: Option<CaptionButton>,
    pressed: Option<CaptionButton>,
    tracking: bool,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { buttons: None, hover: None, pressed: None, tracking: false });
static APP: OnceLock<AppHandle> = OnceLock::new();
/// (top-level, hit overlay) as raw handles; set once on the UI thread.
static HWNDS: OnceLock<(isize, isize)> = OnceLock::new();

const SUBCLASS_TOP: usize = 0x4E4F_5641; // "NOVA"
const SUBCLASS_WRY: usize = 0x4E4F_5642;
const OVERLAY_CLASS: PCWSTR = w!("NovaCaptionHit");

fn hwnd(raw: isize) -> HWND {
    HWND(raw as _)
}

fn is_maximized(top: HWND) -> bool {
    // SAFETY: read-only query.
    unsafe { IsZoomed(top).as_bool() }
}

fn emit(top: HWND) {
    let (hover, pressed) = {
        let s = SHARED.lock().unwrap();
        (s.hover, s.pressed)
    };
    if let Some(app) = APP.get() {
        let _ = app.emit_to("main", CAPTION_EVENT, CaptionState { hover, pressed, maximized: is_maximized(top) });
    }
}

/// Which button (if any) contains a point given in screen coordinates.
fn button_at(top: HWND, lparam: LPARAM) -> Option<CaptionButton> {
    let mut p = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
    // SAFETY: converting a point for our own window.
    unsafe {
        let _ = ScreenToClient(top, &mut p);
    }
    let s = SHARED.lock().unwrap();
    s.buttons?.iter().find(|(_, r)| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom).map(|(b, _)| *b)
}

fn hit_code(b: CaptionButton) -> u32 {
    match b {
        CaptionButton::Minimize => HTMINBUTTON,
        CaptionButton::Maximize => HTMAXBUTTON,
        CaptionButton::Close => HTCLOSE,
    }
}

fn from_hit(code: usize) -> Option<CaptionButton> {
    match code as u32 {
        HTMINBUTTON => Some(CaptionButton::Minimize),
        HTMAXBUTTON => Some(CaptionButton::Maximize),
        HTCLOSE => Some(CaptionButton::Close),
        _ => None,
    }
}

/// Caption-button handling shared by the top-level window and the overlay above the buttons. `top` is the main
/// window, `own` the window that received the message. Returns None for messages that are not about the buttons.
fn caption_message(top: HWND, own: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    let h = top;
    match msg {
        WM_NCHITTEST => {
            if let Some(b) = button_at(h, lparam) {
                return Some(LRESULT(hit_code(b) as isize));
            }
        }
        WM_NCMOUSEMOVE => {
            let hover = from_hit(wparam.0);
            let changed = {
                let mut s = SHARED.lock().unwrap();
                if hover.is_some() && !s.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE | TME_NONCLIENT,
                        hwndTrack: own,
                        dwHoverTime: 0,
                    };
                    // SAFETY: valid struct for our own window.
                    s.tracking = unsafe { TrackMouseEvent(&mut t).is_ok() };
                }
                let changed = s.hover != hover;
                s.hover = hover;
                if hover.is_none() {
                    s.pressed = None;
                }
                changed
            };
            if changed {
                emit(h);
            }
            if hover.is_some() {
                return Some(LRESULT(0));
            }
        }
        WM_NCMOUSELEAVE => {
            {
                let mut s = SHARED.lock().unwrap();
                s.tracking = false;
                s.hover = None;
                s.pressed = None;
            }
            emit(h);
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
            if let Some(b) = from_hit(wparam.0) {
                SHARED.lock().unwrap().pressed = Some(b);
                emit(h);
                // Swallowed: the default handler would draw classic buttons and run its own modal loop.
                return Some(LRESULT(0));
            }
        }
        WM_NCLBUTTONUP => {
            if let Some(b) = from_hit(wparam.0) {
                let was = SHARED.lock().unwrap().pressed.take();
                emit(h);
                if was == Some(b) {
                    let cmd = match b {
                        CaptionButton::Minimize => SC_MINIMIZE,
                        CaptionButton::Maximize if is_maximized(h) => SC_RESTORE,
                        CaptionButton::Maximize => SC_MAXIMIZE,
                        CaptionButton::Close => SC_CLOSE,
                    };
                    // SAFETY: posting a standard command to our own window.
                    unsafe {
                        let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                    }
                }
                return Some(LRESULT(0));
            }
        }
        WM_SIZE => emit(h),
        _ => {}
    }
    None
}

unsafe extern "system" fn top_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if let Some(r) = caption_message(h, h, msg, wparam, lparam) {
        return r;
    }
    // Windows swaps Mica and Acrylic for a flat colour when the frame turns inactive. The owner wants the window to
    // keep its look while another window is in front (D-036), so the frame is always drawn as active; the window
    // still deactivates normally (keyboard focus, z-order). NOVA draws its own caption, so nothing else changes.
    if msg == WM_NCACTIVATE && wparam.0 == 0 {
        // SAFETY: the same message to the next handler, with "active" as its state.
        unsafe {
            DefSubclassProc(h, msg, WPARAM(1), lparam);
        }
        return LRESULT(1);
    }
    // SAFETY: unmodified message to the next handler in the chain.
    unsafe { DefSubclassProc(h, msg, wparam, lparam) }
}

unsafe extern "system" fn wry_proc(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        if let Some(&(top, _)) = HWNDS.get() {
            if button_at(hwnd(top), lparam).is_some() {
                return LRESULT(HTTRANSPARENT as isize);
            }
        }
    }
    // SAFETY: unmodified message to the next handler in the chain.
    unsafe { DefSubclassProc(h, msg, wparam, lparam) }
}

unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // The overlay sits above the UI webview, whose windows belong to the WebView2 browser process. A hit test the
    // overlay passes on (HTTRANSPARENT) would end in those windows, never in our top-level window, so the overlay
    // answers the button codes and handles the clicks itself (D-029).
    if let Some(&(top, _)) = HWNDS.get() {
        if let Some(r) = caption_message(hwnd(top), h, msg, wparam, lparam) {
            return r;
        }
    }
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    // SAFETY: unmodified message to the default handler.
    unsafe { DefWindowProcW(h, msg, wparam, lparam) }
}

/// Installs the caption machinery on the main window. UI thread only (Tauri `setup`).
/// The taskbar and Alt+Tab icons from the program's own icon resource (D-035), each loaded at the size Windows asks
/// for, instead of one bitmap scaled by Windows.
fn set_window_icons(top: HWND) {
    // Tauri stores the app icon under this resource id (`WINDOWS_APP_ICON_RESOURCE_ID`).
    const APP_ICON: u16 = 32512;
    // SAFETY: loading an icon resource of our own module and handing it to our own window on the UI thread.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetrics(metric);
            if let Ok(h) = LoadImageW(
                Some(module.into()),
                PCWSTR(APP_ICON as usize as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            ) {
                SendMessageW(top, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(h.0 as isize)));
            }
        }
    }
}

pub fn install(app: AppHandle, top: HWND) -> windows::core::Result<()> {
    let _ = APP.set(app);
    set_window_icons(top);
    // SAFETY: Win32 calls on the UI thread for windows owned by this process.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_proc),
            hInstance: instance.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: OVERLAY_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&class);
        // Layered child at alpha 1/255: invisible, but still receives hit tests (alpha 0 would be click-through).
        let overlay = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE,
            OVERLAY_CLASS,
            PCWSTR::null(),
            WS_CHILD,
            0,
            0,
            0,
            0,
            Some(top),
            None,
            Some(instance.into()),
            None,
        )?;
        SetLayeredWindowAttributes(overlay, COLORREF(0), 1, LWA_ALPHA)?;
        let _ = HWNDS.set((top.0 as isize, overlay.0 as isize));

        if !SetWindowSubclass(top, Some(top_proc), SUBCLASS_TOP, 0).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        let wry = FindWindowExW(Some(top), None, w!("WRY_WEBVIEW"), PCWSTR::null())?;
        if !SetWindowSubclass(wry, Some(wry_proc), SUBCLASS_WRY, 0).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
    }
    tracing::info!("custom caption buttons installed");
    Ok(())
}

fn union(rs: &[RECT]) -> RECT {
    let mut u = rs[0];
    for r in &rs[1..] {
        u.left = u.left.min(r.left);
        u.top = u.top.min(r.top);
        u.right = u.right.max(r.right);
        u.bottom = u.bottom.max(r.bottom);
    }
    u
}

/// Updates the button rectangles (or removes them). UI thread only.
pub fn set_buttons(rects: Option<CaptionRects>, scale: f64) -> crate::error::AppResult<()> {
    let Some(&(_, overlay)) = HWNDS.get() else { return Ok(()) };
    let to_rect = |r: CssRect| -> crate::error::AppResult<RECT> {
        let b = r.to_physical(scale)?;
        Ok(RECT { left: b.x, top: b.y, right: b.x + b.width, bottom: b.y + b.height })
    };
    let buttons = match rects {
        Some(r) => Some([
            (CaptionButton::Minimize, to_rect(r.minimize)?),
            (CaptionButton::Maximize, to_rect(r.maximize)?),
            (CaptionButton::Close, to_rect(r.close)?),
        ]),
        None => None,
    };
    SHARED.lock().unwrap().buttons = buttons;
    let overlay = hwnd(overlay);
    // SAFETY: our own child window, UI thread.
    unsafe {
        match buttons {
            Some(b) => {
                let u = union(&[b[0].1, b[1].1, b[2].1]);
                let _ = SetWindowPos(
                    overlay,
                    Some(HWND_TOP),
                    u.left,
                    u.top,
                    u.right - u.left,
                    u.bottom - u.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            None => {
                let _ = ShowWindow(overlay, SW_HIDE);
            }
        }
    }
    Ok(())
}

/// Window backdrop from the settings (D-015 trial, kept; D-023 adds Mica Alt and Acrylic). The window is always
/// created transparent; with `Solid` the UI paints the opaque theme colour, otherwise it paints a translucent tint
/// (`appearance.tint`) over the backdrop. The variant follows the effective NOVA theme (`System`: Windows decides).
pub fn apply_backdrop(window: &tauri::WebviewWindow, appearance: &nova_data::settings::Appearance) {
    use nova_data::settings::{Backdrop, Theme};
    use tauri::window::{Effect, EffectsBuilder};
    let theme = appearance.effective_theme();
    let pick = |dark: Effect, light: Effect, system: Effect| match theme {
        Theme::Dark => dark,
        Theme::Light => light,
        Theme::System => system,
    };
    let effect = match appearance.backdrop {
        Backdrop::Solid => None,
        Backdrop::Mica => Some(pick(Effect::MicaDark, Effect::MicaLight, Effect::Mica)),
        Backdrop::MicaAlt => Some(pick(Effect::TabbedDark, Effect::TabbedLight, Effect::Tabbed)),
        Backdrop::Acrylic => Some(Effect::Acrylic),
    };
    // Acrylic has no light/dark variant of its own: it follows the window's dark-mode attribute.
    if appearance.backdrop == Backdrop::Acrylic && theme != Theme::System {
        set_dark_mode(window, theme == Theme::Dark);
    }
    // Errors are logged, not fatal: without the backdrop the window still works with the colour tint.
    match window.set_effects(effect.map(|e| EffectsBuilder::new().effect(e).build())) {
        Ok(()) => tracing::info!(backdrop = ?appearance.backdrop, theme = ?theme, "window backdrop applied"),
        Err(e) => tracing::error!(error = %e, "window backdrop could not be applied"),
    }
}

fn set_dark_mode(window: &tauri::WebviewWindow, dark: bool) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let Ok(hwnd) = window.hwnd() else { return };
    let v = windows::core::BOOL::from(dark);
    // SAFETY: valid top-level window of this process, attribute value is a BOOL on the stack.
    let r = unsafe {
        DwmSetWindowAttribute(
            windows::Win32::Foundation::HWND(hwnd.0),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&v).cast(),
            std::mem::size_of::<windows::core::BOOL>() as u32,
        )
    };
    if let Err(e) = r {
        tracing::warn!(error = %e, "dark mode attribute not set");
    }
}
