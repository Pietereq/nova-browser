//! Browser extensions per profile (D-002, D-022): list, add (unpacked folder), enable/disable, remove.
//! WebView2 reaches a profile only through a view; a profile without an open view gets a hidden helper view.

use std::rc::Rc;

use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, BOOL, HSTRING, PWSTR};

use super::{EngineHost, Inner};
use crate::util::take_pwstr;
use crate::{Bounds, EngineError, ProfileSpec, Result};

/// An extension as the engine reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

pub(super) type ProfileOp = Box<dyn FnOnce(Result<ICoreWebView2Profile7>)>;

unsafe fn info(ext: &ICoreWebView2BrowserExtension) -> windows::core::Result<ExtensionInfo> {
    // SAFETY (caller): valid COM object on the UI thread.
    unsafe {
        let (mut id, mut name, mut enabled) = (PWSTR::null(), PWSTR::null(), BOOL(0));
        ext.Id(&mut id)?;
        ext.Name(&mut name)?;
        ext.IsEnabled(&mut enabled)?;
        Ok(ExtensionInfo { id: take_pwstr(id), name: take_pwstr(name), enabled: enabled.as_bool() })
    }
}

fn err(e: windows::core::Error) -> EngineError {
    EngineError::WebView2(e.message().to_string())
}

/// All extension objects of a profile, then `f` with them.
fn with_list(
    p: &ICoreWebView2Profile7,
    f: impl FnOnce(Result<Vec<ICoreWebView2BrowserExtension>>) + 'static,
) -> windows::core::Result<()> {
    let f = std::cell::Cell::new(Some(f));
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        let res = (|| -> windows::core::Result<Vec<ICoreWebView2BrowserExtension>> {
            hr?;
            let mut out = vec![];
            if let Some(list) = list {
                let mut n = 0u32;
                // SAFETY: valid list object in its completion callback.
                unsafe {
                    list.Count(&mut n)?;
                    for i in 0..n {
                        out.push(list.GetValueAtIndex(i)?);
                    }
                }
            }
            Ok(out)
        })();
        if let Some(f) = f.take() {
            f(res.map_err(err));
        }
        Ok(())
    }));
    // SAFETY: valid profile, UI thread.
    unsafe { p.GetBrowserExtensions(&handler) }
}

impl Inner {
    /// Remembers the profile of a newly ready view and runs operations that waited for it.
    pub(super) fn profile_ready(
        &mut self,
        view: crate::ViewId,
        name: &str,
        profile: Option<ICoreWebView2Profile7>,
    ) -> Vec<(ProfileOp, Result<ICoreWebView2Profile7>)> {
        if profile.is_some() {
            self.view_profiles.insert(view, name.to_string());
        }
        let ops = self.profile_waiting.remove(name).unwrap_or_default();
        ops.into_iter()
            .map(|op| {
                let r = profile.clone().ok_or(EngineError::Unsupported("browser extensions (ICoreWebView2Profile7)"));
                (op, r)
            })
            .collect()
    }

    /// The profile object from a live, ready view of `name` (tabs before helpers).
    fn live_profile(&self, name: &str) -> Option<ICoreWebView2Profile7> {
        let mut ids: Vec<crate::ViewId> =
            self.view_profiles.iter().filter(|(_, n)| n.as_str() == name).map(|(v, _)| *v).collect();
        ids.sort_by_key(|v| self.profile_helpers.contains(v));
        ids.iter().find_map(|v| match &self.views.get(v)?.state {
            super::ViewState::Ready(c) => profile_of(c),
            super::ViewState::Creating => None,
        })
    }
}

impl EngineHost {
    /// Runs `op` with the profile's extension interface, opening a hidden helper view if no view of this profile
    /// has been created yet. The helper stays until [`EngineHost::close_profile_helpers`].
    fn with_profile(&self, profile: &str, op: ProfileOp) {
        let known = self.inner.borrow().live_profile(profile);
        if let Some(p) = known {
            return op(Ok(p));
        }
        let first = {
            let mut i = self.inner.borrow_mut();
            let q = i.profile_waiting.entry(profile.to_string()).or_default();
            q.push(op);
            q.len() == 1
        };
        if first {
            let spec = ProfileSpec { engine_name: profile.to_string(), in_private: false };
            match self.create_view(&spec, "about:blank", Bounds { x: 0, y: 0, width: 1, height: 1 }, false) {
                Ok(id) => {
                    self.inner.borrow_mut().profile_helpers.push(id);
                }
                Err(e) => {
                    let ops = self.inner.borrow_mut().profile_waiting.remove(profile).unwrap_or_default();
                    let msg = e.to_string();
                    for op in ops {
                        op(Err(EngineError::WebView2(msg.clone())));
                    }
                }
            }
        }
    }

    /// Deletes a profile's WebView2 data (cookies, cache, storage, extensions; `ICoreWebView2Profile8::Delete`).
    /// The caller makes sure no tab uses the profile, and calls [`EngineHost::close_profile_helpers`] afterwards
    /// (WebView2 closes the deleted profile's helper view itself). WebView2 removes the folder once nothing
    /// holds it.
    pub fn delete_profile_data(&self, profile: &str, done: impl FnOnce(Result<()>) + 'static) {
        self.with_profile(
            profile,
            Box::new(move |p| {
                // SAFETY: profile object from a live view, UI thread.
                let r = p
                    .and_then(|p| p.cast::<ICoreWebView2Profile8>().map_err(err))
                    .and_then(|p| unsafe { p.Delete() }.map_err(err));
                done(r);
            }),
        );
    }

    /// Closes hidden views opened only to reach a profile's extensions.
    pub fn close_profile_helpers(&self) {
        let ids = std::mem::take(&mut self.inner.borrow_mut().profile_helpers);
        for id in ids {
            let _ = self.close(id);
        }
    }

    /// Is `id` a hidden helper view (not a tab)?
    pub fn is_profile_helper(&self, id: crate::ViewId) -> bool {
        self.inner.borrow().profile_helpers.contains(&id)
    }

    pub fn extensions_list(&self, profile: &str, done: impl FnOnce(Result<Vec<ExtensionInfo>>) + 'static) {
        self.with_profile(
            profile,
            Box::new(move |p| {
                let p = match p {
                    Ok(p) => p,
                    Err(e) => return done(Err(e)),
                };
                let done = Rc::new(std::cell::Cell::new(Some(done)));
                let d2 = done.clone();
                let r = with_list(&p, move |list| {
                    let out = list.and_then(|l| {
                        // SAFETY: extension objects from the completed list, UI thread.
                        l.iter().map(|e| unsafe { info(e) }.map_err(err)).collect()
                    });
                    if let Some(d) = d2.take() {
                        d(out);
                    }
                });
                if let Err(e) = r {
                    if let Some(d) = done.take() {
                        d(Err(err(e)));
                    }
                }
            }),
        );
    }

    /// Loads an unpacked extension folder into the profile (`AddBrowserExtension`).
    pub fn extension_add(
        &self,
        profile: &str,
        folder: &std::path::Path,
        done: impl FnOnce(Result<ExtensionInfo>) + 'static,
    ) {
        let folder = HSTRING::from(folder.as_os_str());
        self.with_profile(
            profile,
            Box::new(move |p| {
                let p = match p {
                    Ok(p) => p,
                    Err(e) => return done(Err(e)),
                };
                let done = Rc::new(std::cell::Cell::new(Some(done)));
                let d2 = done.clone();
                let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
                    let res = match (hr, ext) {
                        // SAFETY: valid extension object in its completion callback.
                        (Ok(()), Some(e)) => unsafe { info(&e) }.map_err(err),
                        (Ok(()), None) => Err(EngineError::WebView2("no extension returned".into())),
                        (Err(e), _) => Err(err(e)),
                    };
                    if let Some(d) = d2.take() {
                        d(res);
                    }
                    Ok(())
                }));
                // SAFETY: valid profile, UI thread.
                if let Err(e) = unsafe { p.AddBrowserExtension(&folder, &handler) } {
                    if let Some(d) = done.take() {
                        d(Err(err(e)));
                    }
                }
            }),
        );
    }

    /// Finds extension `id` in the profile and runs `act` on it.
    fn with_extension(
        &self,
        profile: &str,
        id: &str,
        act: impl FnOnce(ICoreWebView2BrowserExtension, Box<dyn FnOnce(Result<()>)>) + 'static,
        done: impl FnOnce(Result<()>) + 'static,
    ) {
        let id = id.to_string();
        self.with_profile(
            profile,
            Box::new(move |p| {
                let p = match p {
                    Ok(p) => p,
                    Err(e) => return done(Err(e)),
                };
                let done = Rc::new(std::cell::Cell::new(Some(Box::new(done) as Box<dyn FnOnce(Result<()>)>)));
                let d2 = done.clone();
                let r = with_list(&p, move |list| {
                    let Some(d) = d2.take() else { return };
                    let found = list.map(|l| {
                        // SAFETY: extension objects from the completed list, UI thread.
                        l.into_iter().find(|e| unsafe { info(e) }.is_ok_and(|i| i.id == id))
                    });
                    match found {
                        Ok(Some(e)) => act(e, d),
                        Ok(None) => d(Err(EngineError::WebView2("extension not installed".into()))),
                        Err(e) => d(Err(e)),
                    }
                });
                if let Err(e) = r {
                    if let Some(d) = done.take() {
                        d(Err(err(e)));
                    }
                }
            }),
        );
    }

    pub fn extension_set_enabled(
        &self,
        profile: &str,
        id: &str,
        enabled: bool,
        done: impl FnOnce(Result<()>) + 'static,
    ) {
        self.with_extension(
            profile,
            id,
            move |e, d| {
                let d = std::cell::Cell::new(Some(d));
                let handler = BrowserExtensionEnableCompletedHandler::create(Box::new(move |hr| {
                    if let Some(d) = d.take() {
                        d(hr.map_err(err));
                    }
                    Ok(())
                }));
                // SAFETY: valid extension object, UI thread.
                if let Err(e) = unsafe { e.Enable(enabled, &handler) } {
                    tracing::warn!(error = %e, "extension enable call failed");
                }
            },
            done,
        );
    }

    pub fn extension_remove(&self, profile: &str, id: &str, done: impl FnOnce(Result<()>) + 'static) {
        self.with_extension(
            profile,
            id,
            move |e, d| {
                let d = std::cell::Cell::new(Some(d));
                let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |hr| {
                    if let Some(d) = d.take() {
                        d(hr.map_err(err));
                    }
                    Ok(())
                }));
                // SAFETY: valid extension object, UI thread.
                if let Err(e) = unsafe { e.Remove(&handler) } {
                    tracing::warn!(error = %e, "extension remove call failed");
                }
            },
            done,
        );
    }
}

/// The profile interface of a ready controller (None on runtimes without extension support).
pub(super) fn profile_of(c: &ICoreWebView2Controller) -> Option<ICoreWebView2Profile7> {
    // SAFETY: valid controller, UI thread.
    unsafe { c.CoreWebView2().ok()?.cast::<ICoreWebView2_13>().ok()?.Profile().ok()?.cast().ok() }
}
