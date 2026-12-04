//! Small Windows helpers for the password vault (D-020): a clipboard that stays out of clipboard history,
//! native open/save dialogs, user idle time, and Windows lock/sleep notifications.
//! Clipboard and dialog functions must run on the main (UI) thread.

use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, ERROR_CANCELLED, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DefSubclassProc, FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, SetWindowSubclass,
    FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

/// Puts `text` on the clipboard, marked so Windows keeps it out of clipboard history, cloud clipboard and
/// clipboard monitors. Returns the clipboard sequence number after the change (for a later conditional clear).
pub fn clipboard_set_secret(owner: HWND, text: &str) -> windows::core::Result<u32> {
    let mut units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: standard clipboard protocol on the UI thread; every handle given to SetClipboardData is owned by
    // the system afterwards, and handles that were not given are freed.
    let result = unsafe {
        OpenClipboard(Some(owner))?;
        let r = (|| {
            EmptyClipboard()?;
            set_global(CF_UNICODETEXT.0 as u32, bytes_of(&units))?;
            let zero = 0u32.to_le_bytes();
            for name in [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ] {
                let fmt = RegisterClipboardFormatW(name);
                if fmt != 0 {
                    set_global(fmt, &zero)?;
                }
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        // Read after closing: the number may change on close (e.g. synthesized formats).
        r.map(|()| GetClipboardSequenceNumber())
    };
    units.iter_mut().for_each(|u| *u = 0);
    result
}

/// Empties the clipboard if it still holds what `clipboard_set_secret` put there (same sequence number).
/// Returns true when it was cleared.
pub fn clipboard_clear_if(owner: HWND, seq: u32) -> bool {
    // SAFETY: as above.
    unsafe {
        if GetClipboardSequenceNumber() != seq || OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok();
        let _ = CloseClipboard();
        ok
    }
}

fn bytes_of(units: &[u16]) -> &[u8] {
    // SAFETY: u16 has no padding; the slice covers exactly the same memory.
    unsafe { std::slice::from_raw_parts(units.as_ptr().cast::<u8>(), units.len() * 2) }
}

/// SAFETY: the clipboard must be open and owned by the caller.
unsafe fn set_global(format: u32, data: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1))?;
        let p = GlobalLock(h);
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast::<u8>(), data.len());
        let _ = GlobalUnlock(h);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(h.0))) {
            let _ = GlobalFree(Some(h));
            return Err(e);
        }
        Ok(())
    }
}

/// Debug self-test: the clipboard text and whether the history-exclusion format is present.
#[cfg(debug_assertions)]
pub fn clipboard_probe(owner: HWND) -> (Option<String>, bool) {
    use windows::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};
    // SAFETY: read-only clipboard access on the UI thread.
    unsafe {
        let excluded = IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"))).is_ok();
        if OpenClipboard(Some(owner)).is_err() {
            return (None, excluded);
        }
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|h| {
            let p = GlobalLock(windows::Win32::Foundation::HGLOBAL(h.0)) as *const u16;
            if p.is_null() {
                return None;
            }
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(h.0));
            Some(s)
        });
        let _ = CloseClipboard();
        (text, excluded)
    }
}

/// Debug self-test: puts plain text back on the clipboard (restores what the user had copied).
#[cfg(debug_assertions)]
pub fn clipboard_restore(owner: HWND, text: &str) {
    let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: as in `clipboard_set_secret`.
    unsafe {
        if OpenClipboard(Some(owner)).is_ok() {
            let _ = EmptyClipboard();
            let _ = set_global(CF_UNICODETEXT.0 as u32, bytes_of(&units));
            let _ = CloseClipboard();
        }
    }
}

/// Milliseconds since the last keyboard or mouse input anywhere in this Windows session.
pub fn idle_ms() -> u64 {
    let mut lii = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: plain query with a correctly sized struct.
    unsafe {
        if !GetLastInputInfo(&mut lii).as_bool() {
            return 0;
        }
        GetTickCount().wrapping_sub(lii.dwTime) as u64
    }
}

pub struct FileFilter {
    pub name: &'static str,
    pub pattern: &'static str,
}

/// The native "Open" dialog. `None` when cancelled.
pub fn pick_open_file(owner: HWND, title: &str, filter: &FileFilter) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: COM on the UI thread (STA, initialized by the window toolkit); returned strings are freed once.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
        let (name, spec) = (HSTRING::from(filter.name), HSTRING::from(filter.pattern));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
        d.SetTitle(&HSTRING::from(title))?;
        if let Err(e) = d.Show(Some(owner)) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e) };
        }
        let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(Some(PathBuf::from(s)))
    }
}

/// The native folder picker. `None` when cancelled.
pub fn pick_folder(owner: HWND, title: &str) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: as above.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
        d.SetTitle(&HSTRING::from(title))?;
        if let Err(e) = d.Show(Some(owner)) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e) };
        }
        let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(Some(PathBuf::from(s)))
    }
}

/// The native "Save as" dialog. `None` when cancelled.
pub fn pick_save_file(
    owner: HWND,
    title: &str,
    filter: &FileFilter,
    file_name: &str,
    extension: &str,
) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: as above.
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
        let (name, spec) = (HSTRING::from(filter.name), HSTRING::from(filter.pattern));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }])?;
        d.SetTitle(&HSTRING::from(title))?;
        d.SetFileName(&HSTRING::from(file_name))?;
        d.SetDefaultExtension(&HSTRING::from(extension))?;
        if let Err(e) = d.Show(Some(owner)) {
            return if e.code() == ERROR_CANCELLED.to_hresult() { Ok(None) } else { Err(e) };
        }
        let p = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(Some(PathBuf::from(s)))
    }
}

const SUBCLASS_SESSION: usize = 0x4E4F_5643;
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WTS_SESSION_LOCK: usize = 0x7;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMSUSPEND: usize = 0x4;

static ON_AWAY: OnceLock<Box<dyn Fn(&'static str) + Send + Sync>> = OnceLock::new();

/// Calls `on_away("windows-lock" | "sleep")` when Windows is locked or goes to sleep. Main thread, once.
pub fn watch_session(top: HWND, on_away: impl Fn(&'static str) + Send + Sync + 'static) -> windows::core::Result<()> {
    let _ = ON_AWAY.set(Box::new(on_away));
    // SAFETY: subclassing our own top-level window on its thread; the proc only reads static state.
    unsafe {
        if !SetWindowSubclass(top, Some(session_proc), SUBCLASS_SESSION, 0).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        WTSRegisterSessionNotification(top, NOTIFY_FOR_THIS_SESSION)
    }
}

unsafe extern "system" fn session_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let reason = match (msg, wp.0) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some("windows-lock"),
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some("sleep"),
        _ => None,
    };
    if let (Some(r), Some(f)) = (reason, ON_AWAY.get()) {
        f(r);
    }
    // SAFETY: unmodified message to the next handler.
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

/// Today's local date as YYYY-MM-DD (daily ad-blocking totals).
pub fn local_date() -> String {
    // SAFETY: plain query.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// HTTPS GET with Windows WinHTTP (system proxy settings, TLS by Windows). Used only for filter lists (D-021).
/// No cookies, no credentials; a generic user agent. Fails above `max` bytes or on a non-200 status.
pub fn https_get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    use windows::Win32::Networking::WinHttp::*;
    let u = url::Url::parse(url).map_err(|e| e.to_string())?;
    if u.scheme() != "https" {
        return Err("only https".into());
    }
    let host = HSTRING::from(u.host_str().ok_or("no host")?);
    let mut path = u.path().to_string();
    if let Some(q) = u.query() {
        path.push('?');
        path.push_str(q);
    }
    let path = HSTRING::from(path);
    let port = u.port().unwrap_or(443);
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle we opened, closed once.
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    let err = |what: &str| format!("{what}: {}", windows::core::Error::from_thread().message());
    // SAFETY: WinHTTP calls with handles kept alive by the guards above until the end of this function.
    unsafe {
        let session =
            H(WinHttpOpen(w!("NOVA"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() {
            return Err(err("open"));
        }
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        let conn = H(WinHttpConnect(session.0, &host, port, 0));
        if conn.0.is_null() {
            return Err(err("connect"));
        }
        let req = H(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(err("request"));
        }
        // No cookies or stored credentials are sent with list downloads.
        let off: u32 = WINHTTP_DISABLE_COOKIES;
        let _ = WinHttpSetOption(Some(req.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes()));
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(|e| format!("send: {}", e.message()))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("receive: {}", e.message()))?;
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("status: {}", e.message()))?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
                .map_err(|e| format!("read: {}", e.message()))?;
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() > max {
                return Err("too large".into());
            }
        }
        Ok(out)
    }
}
