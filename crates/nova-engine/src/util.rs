use windows::core::PWSTR;
use windows::Win32::System::Com::CoTaskMemFree;

/// Takes ownership of a COM-allocated wide string, converts it, frees it.
pub(crate) fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: WebView2 returns NUL-terminated CoTaskMem strings; we free each exactly once.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Like `take_pwstr`, but zeroes the COM buffer before freeing it (for strings that may hold a password).
pub(crate) fn take_pwstr_secret(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: as above; the buffer is NUL-terminated and owned by us until freed.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        let len = (0..).take_while(|&i| *p.0.add(i) != 0).count();
        std::ptr::write_bytes(p.0, 0, len);
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}
