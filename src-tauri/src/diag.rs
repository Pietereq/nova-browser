//! Debug-only diagnostics: process memory/CPU of our process vs. every descendant (WebView2 engine).
//! Ported from the Stage 1 PoC.

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

#[derive(Debug, Clone, serde::Serialize)]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    pub private_mb: f64,
    pub working_set_mb: f64,
    pub cpu_ms: f64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Snapshot {
    pub app_private_mb: f64,
    pub app_working_set_mb: f64,
    pub engine_private_mb: f64,
    pub engine_working_set_mb: f64,
    pub engine_process_count: usize,
    pub total_private_mb: f64,
    pub app_cpu_ms: f64,
    pub engine_cpu_ms: f64,
    pub processes: Vec<Proc>,
}

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Process creation time (FILETIME ticks), or None if the process cannot be opened.
fn created_at(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut c, mut e, mut k, mut u) = Default::default();
        let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| ft(c))
    }
}

fn sample(pid: u32, name: String) -> Option<Proc> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut c = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let ok = K32GetProcessMemoryInfo(h, &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb).as_bool();
        let (mut a, mut b, mut k, mut u) = Default::default();
        let t = GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        Some(Proc {
            pid,
            name,
            private_mb: c.PrivateUsage as f64 / 1048576.0,
            working_set_mb: c.WorkingSetSize as f64 / 1048576.0,
            cpu_ms: if t { (ft(k) + ft(u)) as f64 / 10_000.0 } else { 0.0 },
        })
    }
}

pub fn snapshot() -> Snapshot {
    let me = std::process::id();
    let mut all: Vec<(u32, u32, String)> = vec![];
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }
    // Collect descendants of our process (breadth-first). Windows reuses process ids and never updates a child's
    // parent id, so an unrelated process whose (dead) parent had the id we now have would look like our child: a
    // real child is always created after its parent (D-025: one benchmark run counted 80 foreign processes).
    let mut tree = vec![(me, created_at(me).unwrap_or(0))];
    let mut i = 0;
    while i < tree.len() {
        let (parent, parent_created) = tree[i];
        for (pid, ppid, _) in &all {
            if *ppid == parent && *pid != 0 && !tree.iter().any(|t| t.0 == *pid) {
                if let Some(c) = created_at(*pid).filter(|c| *c >= parent_created) {
                    tree.push((*pid, c));
                }
            }
        }
        i += 1;
    }
    let tree: Vec<u32> = tree.into_iter().map(|t| t.0).collect();
    let mut procs: Vec<Proc> = vec![];
    for pid in &tree {
        let name = all.iter().find(|p| p.0 == *pid).map(|p| p.2.clone()).unwrap_or_default();
        if let Some(p) = sample(*pid, name) {
            procs.push(p);
        }
    }
    let app = procs.iter().find(|p| p.pid == me).cloned();
    let engine: Vec<&Proc> = procs.iter().filter(|p| p.pid != me).collect();
    let (ap, aw, ac) = app.map(|a| (a.private_mb, a.working_set_mb, a.cpu_ms)).unwrap_or_default();
    let ep: f64 = engine.iter().map(|p| p.private_mb).sum();
    Snapshot {
        app_private_mb: ap,
        app_working_set_mb: aw,
        engine_private_mb: ep,
        engine_working_set_mb: engine.iter().map(|p| p.working_set_mb).sum(),
        engine_process_count: engine.len(),
        total_private_mb: ap + ep,
        app_cpu_ms: ac,
        engine_cpu_ms: engine.iter().map(|p| p.cpu_ms).sum(),
        processes: procs,
    }
}

/// Counts engine process kinds (browser / renderer / gpu / utility / extension) by command line.
pub fn process_kinds(pids: &[u32]) -> String {
    let list: Vec<String> = pids.iter().map(|p| p.to_string()).collect();
    let ps = format!(
        "Get-CimInstance Win32_Process | Where-Object {{ @({}) -contains $_.ProcessId -and $_.Name -eq 'msedgewebview2.exe' }} | ForEach-Object {{ if ($_.CommandLine -match '--extension-process') {{ 'extension' }} elseif ($_.CommandLine -match '--type=(\\S+)') {{ $matches[1] }} else {{ 'browser' }} }} | Group-Object | Sort-Object Name | ForEach-Object {{ \"$($_.Name)=$($_.Count)\" }}",
        list.join(",")
    );
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().replace("\r\n", ", "))
        .unwrap_or_default()
}
/// One direct child window: class, screen rect (left, top, width, height), visibility.
#[derive(Debug, Clone)]
pub struct ChildWin {
    pub hwnd: isize,
    pub class: String,
    pub visible: bool,
    pub rect: (i32, i32, i32, i32),
}

/// Direct children of a window, top of the z-order first.
pub fn child_windows(hwnd_raw: isize) -> Vec<ChildWin> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut out = vec![];
    // SAFETY: read-only Win32 queries.
    unsafe {
        let mut cur = GetWindow(HWND(hwnd_raw as _), GW_CHILD).ok();
        while let Some(h) = cur {
            let mut cls = [0u16; 128];
            let n = GetClassNameW(h, &mut cls);
            let mut rc = RECT::default();
            let _ = GetWindowRect(h, &mut rc);
            out.push(ChildWin {
                hwnd: h.0 as isize,
                class: String::from_utf16_lossy(&cls[..n as usize]),
                visible: IsWindowVisible(h).as_bool(),
                rect: (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top),
            });
            cur = GetWindow(h, GW_HWNDNEXT).ok();
        }
    }
    out
}

/// What a window answers to `WM_NCHITTEST` at a screen point (the code Windows uses for real mouse input).
/// Bounding box of a window's region (`None`: no region, the window is a plain rectangle).
pub fn window_region(hwnd_raw: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{GetWindowRgnBox, NULLREGION};
    let mut r = RECT::default();
    // SAFETY: read-only query on a window handle.
    let kind = unsafe { GetWindowRgnBox(HWND(hwnd_raw as _), &mut r) };
    // 0 = error (no region), 1 = empty, 2/3 = simple/complex region.
    (kind.0 > NULLREGION.0).then_some((r.left, r.top, r.right - r.left, r.bottom - r.top))
}

pub fn nc_hit(hwnd_raw: isize, x: i32, y: i32) -> isize {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_NCHITTEST};
    let lp = ((y as u16 as u32) << 16 | (x as u16 as u32)) as isize;
    // SAFETY: a query message to our own window.
    unsafe { SendMessageW(HWND(hwnd_raw as _), WM_NCHITTEST, Some(WPARAM(0)), Some(LPARAM(lp))).0 }
}

/// Human-readable form of [`child_windows`] for reports.
pub fn child_zorder(hwnd_raw: isize) -> Vec<String> {
    child_windows(hwnd_raw)
        .iter()
        .map(|c| format!("{} vis={} rect=({},{} {}x{})", c.class, c.visible, c.rect.0, c.rect.1, c.rect.2, c.rect.3))
        .collect()
}

/// Captures OUR window's client area with PrintWindow(PW_RENDERFULLCONTENT) and saves it as PNG. Never reads
/// screen pixels, so other applications are never recorded (Stage 3 privacy rule). Returns the path or an error.
pub fn capture_window(hwnd_raw: isize, path: &std::path::Path) -> Result<String, String> {
    let (w, h, buf) = grab(hwnd_raw)?;
    write_png(w, h, &buf, path)
}

/// Colour (`[r, g, b]`) of a client-area pixel of a window, from the same capture as [`capture_window`].
pub fn pixel(hwnd_raw: isize, x: i32, y: i32) -> Option<[u8; 3]> {
    let (w, h, buf) = grab(hwnd_raw).ok()?;
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let i = ((y * w + x) * 4) as usize;
    Some([buf[i + 2], buf[i + 1], buf[i]])
}

/// Client area as 32-bit BGRA rows (top first).
fn grab(hwnd_raw: isize) -> Result<(i32, i32, Vec<u8>), String> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS, PW_CLIENTONLY};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    const PW_RENDERFULLCONTENT: u32 = 2;
    let hwnd = HWND(hwnd_raw as _);
    // SAFETY: plain GDI calls on handles created and released here.
    let (w, h, buf, ok) = unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let hdc = GetDC(Some(hwnd));
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT)).as_bool();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(Some(hwnd), hdc);
        (w, h, buf, ok)
    };
    if !ok {
        return Err("PrintWindow failed".into());
    }
    Ok((w, h, buf))
}

fn write_png(w: i32, h: i32, buf: &[u8], path: &std::path::Path) -> Result<String, String> {
    let bmp_path = path.with_extension("bmp");
    let mut file = Vec::with_capacity(54 + buf.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((54 + buf.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&54u32.to_le_bytes());
    file.extend_from_slice(&40u32.to_le_bytes());
    file.extend_from_slice(&w.to_le_bytes());
    file.extend_from_slice(&(-h).to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&32u16.to_le_bytes());
    file.extend_from_slice(&[0; 24]);
    file.extend_from_slice(buf);
    std::fs::write(&bmp_path, file).map_err(|e| e.to_string())?;
    // BMP -> PNG with the .NET System.Drawing that ships with Windows (no extra dependency).
    let ps = format!(
        "Add-Type -AssemblyName System.Drawing; $i = [System.Drawing.Image]::FromFile('{}'); $i.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png); $i.Dispose()",
        bmp_path.display(),
        path.display()
    );
    let status = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &ps]).status();
    let _ = std::fs::remove_file(&bmp_path);
    match status {
        Ok(s) if s.success() => Ok(path.display().to_string()),
        other => Err(format!("PNG conversion failed: {other:?}")),
    }
}

/// `DWMWA_SYSTEMBACKDROP_TYPE` of a top-level window (1 = none, 2 = Mica, 4 = Mica Alt / tabbed).
pub fn backdrop_type(hwnd_raw: isize) -> Option<i32> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE};
    let mut v: i32 = 0;
    // SAFETY: `v` is a valid 4-byte out buffer for this attribute; an invalid HWND only returns an error.
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd_raw as _),
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&mut v as *mut i32).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    }
    .ok()
    .map(|_| v)
}

/// Visible top-level windows of NOVA's own processes (the app and its WebView2 descendants) whose title
/// contains `needle`: (hwnd, title). Used by the self-test to find the DevTools window.
pub fn own_windows_titled(needle: &str) -> Vec<(isize, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };
    let pids: Vec<u32> = snapshot().processes.iter().map(|p| p.pid).collect();
    let mut found: Vec<(isize, u32, String)> = vec![];
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the Vec passed below, alive for the whole EnumWindows call.
        let out = unsafe { &mut *(l.0 as *mut Vec<(isize, u32, String)>) };
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(h, &mut buf);
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                out.push((h.0 as isize, pid, String::from_utf16_lossy(&buf[..n.max(0) as usize])));
            }
        }
        BOOL(1)
    }
    // SAFETY: the callback only writes into `found`.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found.into_iter().filter(|(_, pid, t)| pids.contains(pid) && t.contains(needle)).map(|(h, _, t)| (h, t)).collect()
}

/// Asks a window to close (WM_CLOSE).
pub fn close_window(hwnd: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    // SAFETY: posting a message to a window handle; harmless if the window is gone.
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}
