//! Downloads (Stage 11): WebView2's own download flyout is replaced by NOVA's panel. Each download gets an id;
//! progress is reported at most every 250 ms; pause, resume and cancel go through the operation.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, BOOL, PWSTR};

use super::EngineHost;
use crate::util::take_pwstr;
use crate::{DownloadState, EngineError, EngineEvent, Result, ViewId};

#[derive(Default)]
pub(super) struct DownloadTable {
    next: u64,
    ops: HashMap<u64, ICoreWebView2DownloadOperation>,
    /// Where downloads go; `None` keeps WebView2's choice (the user's Downloads folder).
    dir: Option<PathBuf>,
}

/// `dir/name`, or `dir/name (n).ext` when that file exists already.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string());
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..10_000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|c| !c.exists()).unwrap_or(first)
}

pub(super) type Downloads = Rc<RefCell<DownloadTable>>;

/// What stopped a download, from `COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON` (grouped for the UI).
pub fn interrupt_reason(code: i32) -> &'static str {
    match code {
        0 => "none",
        6 | 8 | 9 => "blocked",
        1..=5 | 7 | 10 | 11 => "file",
        12..=16 => "network",
        17..=25 => "server",
        26 => "canceled",
        27 => "shutdown",
        28 => "paused",
        29 => "crashed",
        _ => "other",
    }
}

unsafe fn state_of(op: &ICoreWebView2DownloadOperation) -> (DownloadState, &'static str, u64) {
    // SAFETY (caller): valid operation, UI thread.
    unsafe {
        let mut st = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        let _ = op.State(&mut st);
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
        let _ = op.InterruptReason(&mut reason);
        let mut got = 0i64;
        let _ = op.BytesReceived(&mut got);
        let state = match st {
            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Completed,
            COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => DownloadState::Interrupted,
            _ => DownloadState::InProgress,
        };
        (state, interrupt_reason(reason.0), got.max(0) as u64)
    }
}

/// Wires `DownloadStarting` of one view.
pub(super) fn wire(core: &ICoreWebView2, view: ViewId, sink: Rc<dyn Fn(EngineEvent)>, table: Downloads) -> Result<()> {
    let Ok(core4) = core.cast::<ICoreWebView2_4>() else { return Ok(()) };
    let mut token = 0i64;
    // SAFETY: UI thread; the handlers capture only the sink and the shared table.
    unsafe {
        core4.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?; // no WebView2 flyout: NOVA shows the download
                let op = args.DownloadOperation()?;
                let id = {
                    let mut t = table.borrow_mut();
                    t.next += 1;
                    let id = t.next;
                    t.ops.insert(id, op.clone());
                    id
                };
                let (mut uri, mut mime, mut path) = (PWSTR::null(), PWSTR::null(), PWSTR::null());
                let _ = op.Uri(&mut uri);
                let _ = op.MimeType(&mut mime);
                let _ = args.ResultFilePath(&mut path);
                let mut path = take_pwstr(path);
                let dir = table.borrow().dir.clone();
                if let Some(dir) = dir {
                    let name = Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "download".into());
                    let target = unique_path(&dir, &name);
                    args.SetResultFilePath(&windows::core::HSTRING::from(target.as_os_str()))?;
                    path = target.to_string_lossy().into_owned();
                }
                let mut total = 0i64;
                let _ = op.TotalBytesToReceive(&mut total);
                sink(EngineEvent::DownloadStarted {
                    view,
                    id,
                    url: take_pwstr(uri),
                    path,
                    mime: take_pwstr(mime),
                    total: (total > 0).then_some(total as u64),
                });

                let (s, last) = (sink.clone(), Rc::new(Cell::new(Instant::now() - Duration::from_secs(1))));
                let mut t2 = 0i64;
                op.add_BytesReceivedChanged(
                    &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                        let Some(op) = op else { return Ok(()) };
                        if last.get().elapsed() < Duration::from_millis(250) {
                            return Ok(());
                        }
                        last.set(Instant::now());
                        let (mut got, mut total) = (0i64, 0i64);
                        op.BytesReceived(&mut got)?;
                        op.TotalBytesToReceive(&mut total)?;
                        s(EngineEvent::DownloadProgress {
                            id,
                            received: got.max(0) as u64,
                            total: (total > 0).then_some(total as u64),
                        });
                        Ok(())
                    })),
                    &mut t2,
                )?;

                let (s, table) = (sink.clone(), table.clone());
                let mut t3 = 0i64;
                op.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |op, _| {
                        let Some(op) = op else { return Ok(()) };
                        let (state, reason, received) = state_of(&op);
                        let mut path = PWSTR::null();
                        let _ = op.ResultFilePath(&mut path);
                        // Finished or cancelled downloads leave the table; a paused one stays (it can resume).
                        if state == DownloadState::Completed
                            || (state == DownloadState::Interrupted && reason != "paused")
                        {
                            table.borrow_mut().ops.remove(&id);
                        }
                        s(EngineEvent::DownloadStateChanged {
                            id,
                            state,
                            reason: reason.to_string(),
                            received,
                            path: take_pwstr(path),
                        });
                        Ok(())
                    })),
                    &mut t3,
                )?;
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

/// What to do with a running download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadAction {
    Pause,
    Resume,
    Cancel,
}

impl EngineHost {
    /// Sets the folder new downloads are saved to (`None`: WebView2's default, the user's Downloads folder).
    pub fn set_download_dir(&self, dir: Option<PathBuf>) {
        self.inner.borrow().downloads.borrow_mut().dir = dir;
    }

    pub fn download_action(&self, id: u64, action: DownloadAction) -> Result<()> {
        let op = self.inner.borrow().downloads.borrow().ops.get(&id).cloned();
        let op = op.ok_or_else(|| EngineError::WebView2("download not running".into()))?;
        // SAFETY: valid operation, UI thread.
        unsafe {
            match action {
                DownloadAction::Pause => op.Pause()?,
                DownloadAction::Resume => {
                    let mut can = BOOL(0);
                    op.CanResume(&mut can)?;
                    if !can.as_bool() {
                        return Err(EngineError::WebView2("this download cannot be resumed".into()));
                    }
                    op.Resume()?
                }
                DownloadAction::Cancel => op.Cancel()?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{interrupt_reason, unique_path};

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join(format!("nova-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_path(&dir, "a.zip"), dir.join("a.zip"));
        std::fs::write(dir.join("a.zip"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.zip"), dir.join("a (1).zip"));
        std::fs::write(dir.join("a (1).zip"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.zip"), dir.join("a (2).zip"));
        std::fs::write(dir.join("README"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "README"), dir.join("README (1)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interrupt_reasons_are_grouped() {
        assert_eq!(interrupt_reason(28), "paused");
        assert_eq!(interrupt_reason(26), "canceled");
        assert_eq!(interrupt_reason(6), "blocked");
        assert_eq!(interrupt_reason(14), "network");
        assert_eq!(interrupt_reason(22), "server");
        assert_eq!(interrupt_reason(3), "file");
        assert_eq!(interrupt_reason(99), "other");
    }
}
