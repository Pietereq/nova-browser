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
    // Collect descendants of our process (breadth-first).
    let mut tree = vec![me];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        for (pid, ppid, _) in &all {
            if *ppid == parent && !tree.contains(pid) && *pid != 0 {
                tree.push(*pid);
            }
        }
        i += 1;
    }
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
/// Direct children of a window, top of the z-order first: (class, rect, visible).
pub fn child_zorder(hwnd_raw: isize) -> Vec<String> {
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
            out.push(format!(
                "{} vis={} rect=({},{} {}x{})",
                String::from_utf16_lossy(&cls[..n as usize]),
                IsWindowVisible(h).as_bool(),
                rc.left,
                rc.top,
                rc.right - rc.left,
                rc.bottom - rc.top
            ));
            cur = GetWindow(h, GW_HWNDNEXT).ok();
        }
    }
    out
}
