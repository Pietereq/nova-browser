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
