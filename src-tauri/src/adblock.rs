//! Content blocking in the app (D-007, D-021): the request filter, cosmetic CSS, list downloads, per-site
//! exceptions, counters and IPC commands. Matching lives in `nova-adblock`; this module connects it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use nova_adblock::{Blocker, ListStatus};
use nova_data::adblock as data;
use nova_data::profiles;
use nova_engine::{RequestInfo, ResourceKind, ViewId};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::os;

pub const COUNT_EVENT: &str = "adblock://count";
pub const STATUS_EVENT: &str = "adblock://status";
const UPDATE_EVERY_MS: i64 = 24 * 3600 * 1000;

/// Blocked requests of one view's current page.
#[derive(Default)]
struct PageCount {
    page: String,
    blocked: u32,
}

pub struct AdblockState {
    pub blocker: Arc<Blocker>,
    pub(crate) enabled: AtomicBool,
    updating: AtomicBool,
    /// WebView2 profile name → sites where blocking is off.
    exceptions: Mutex<HashMap<String, HashSet<String>>>,
    counts: Mutex<HashMap<ViewId, PageCount>>,
    /// Blocked since the last write to `app.db`.
    unsaved: AtomicU64,
    last_error: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AdblockStatus {
    pub enabled: bool,
    /// A compiled engine is in use (false until the first lists are downloaded).
    pub ready: bool,
    pub updating: bool,
    pub lists: Vec<ListStatus>,
    /// The last download problem, if the last update failed.
    pub last_error: Option<String>,
    /// Blocked requests per day, newest first (last 7 days).
    pub daily: Vec<DayCount>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DayCount {
    pub day: String,
    #[ts(type = "number")]
    pub blocked: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageBlock {
    #[ts(type = "number")]
    pub tab: u64,
    /// Site key ("example.com"); empty for pages that are not web sites.
    pub site: String,
    pub blocked: u32,
    /// Blocking is off for this site in this profile.
    pub allowed: bool,
}

fn host_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.host_str().map(str::to_string)).flatten()
}

fn site_of(url: &str) -> Option<String> {
    host_of(url).and_then(|h| data::site_key(&h).ok())
}

impl AdblockState {
    pub fn new(dir: &std::path::Path, enabled: bool) -> Self {
        Self {
            blocker: Arc::new(Blocker::new(dir)),
            enabled: AtomicBool::new(enabled),
            updating: AtomicBool::new(false),
            exceptions: Mutex::new(HashMap::new()),
            counts: Mutex::new(HashMap::new()),
            unsaved: AtomicU64::new(0),
            last_error: Mutex::new(None),
        }
    }

    pub(crate) fn is_updating(&self) -> bool {
        self.updating.load(Ordering::SeqCst)
    }

    pub(crate) fn last_error(&self) -> Option<String> {
        self.last_error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn exceptions(&self) -> MutexGuard<'_, HashMap<String, HashSet<String>>> {
        self.exceptions.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn counts(&self) -> MutexGuard<'_, HashMap<ViewId, PageCount>> {
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Is blocking off for `page_url` in this profile? Exceptions match the site and its subdomains.
    pub(crate) fn allowed(&self, profile: &str, page_url: &str) -> bool {
        let Some(site) = site_of(page_url) else { return false };
        let ex = self.exceptions();
        let Some(set) = ex.get(profile) else { return false };
        let mut s = site.as_str();
        loop {
            if set.contains(s) {
                return true;
            }
            match s.split_once('.') {
                Some((_, rest)) if rest.contains('.') => s = rest,
                _ => return false,
            }
        }
    }

    /// The request filter (UI thread, every request). Counts blocked requests per page.
    pub fn check(&self, r: &RequestInfo) -> bool {
        if r.kind == ResourceKind::Document {
            // A new top-level navigation (also a reload of the same address): the page counter starts at 0.
            self.counts().insert(r.view, PageCount { page: r.url.to_string(), blocked: 0 });
            return false;
        }
        if !self.enabled.load(Ordering::Relaxed) || self.allowed(r.profile, r.page_url) {
            return false;
        }
        let block = self.blocker.should_block(r.url, r.page_url, r.kind.filter_type());
        if block {
            let mut c = self.counts();
            let e = c.entry(r.view).or_default();
            if e.page != r.page_url {
                e.page = r.page_url.to_string();
                e.blocked = 0;
            }
            e.blocked += 1;
            self.unsaved.fetch_add(1, Ordering::Relaxed);
        }
        block
    }

    pub(crate) fn page_count(&self, view: Option<ViewId>, url: &str) -> u32 {
        view.and_then(|v| self.counts().get(&v).filter(|c| c.page == url).map(|c| c.blocked)).unwrap_or(0)
    }

    /// Writes the blocked total to `app.db`.
    pub fn flush(&self, core: &AppCore) {
        let n = self.unsaved.swap(0, Ordering::Relaxed);
        if n > 0 {
            if let Err(e) = data::add_blocked(core.db(), &os::local_date(), n) {
                self.unsaved.fetch_add(n, Ordering::Relaxed);
                tracing::warn!(error = %e, "saving the blocked total failed");
            }
        }
    }
}

/// Loads every profile's exceptions into memory.
fn load_exceptions(app: &AppHandle) {
    let core = app.state::<AppCore>();
    let mut map = HashMap::new();
    for p in core.profiles().unwrap_or_default() {
        if let Ok(db) = core.profile_db(p.id) {
            let set: HashSet<String> = data::exceptions(&db).unwrap_or_default().into_iter().collect();
            map.insert(profiles::engine_profile_name(&p.id), set);
        }
    }
    *app.state::<AdblockState>().exceptions() = map;
}

/// Installs the request filter, loads lists, and starts the counter and update threads. Main thread, once.
pub fn start(app: &AppHandle) {
    load_exceptions(app);
    let a = app.clone();
    crate::bridge::with_host_on_main(|h| {
        let st = a.clone();
        h.set_request_filter(Some(std::rc::Rc::new(move |r: &RequestInfo| st.state::<AdblockState>().check(r))));
    });
    refresh_page_scripts(app);

    // Load the cached engine, then keep lists fresh (first check shortly after start, then hourly).
    let a = app.clone();
    std::thread::spawn(move || {
        let lists = a.state::<AppCore>().settings().adblock.lists;
        let st = a.state::<AdblockState>();
        match st.blocker.load(&lists) {
            Ok(ready) => tracing::info!(ready, "filter engine loaded"),
            Err(e) => tracing::warn!(error = %e, "filter engine not loaded"),
        }
        let _ = a.emit_to("main", STATUS_EVENT, ());
        std::thread::sleep(Duration::from_secs(5));
        loop {
            if st.enabled.load(Ordering::Relaxed) {
                update_lists(&a, false);
            }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });

    // Counter for the shield (active tab) and the daily total.
    let a = app.clone();
    std::thread::spawn(move || {
        let mut last: Option<(u64, u32)> = None;
        let mut ticks = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let core = a.state::<AppCore>();
            let st = a.state::<AdblockState>();
            let active = core.browser().strip.active_tab().map(|t| (t.id, t.view, t.url.clone()));
            if let Some((tab, view, url)) = active {
                let n = st.page_count(view, &url);
                if last != Some((tab, n)) {
                    last = Some((tab, n));
                    let _ = a.emit_to("main", COUNT_EVENT, (tab, n));
                }
            }
            ticks += 1;
            if ticks.is_multiple_of(15) {
                st.flush(&core);
            }
        }
    });
}

/// Downloads enabled lists that are older than a day (or all, when `force`), then rebuilds the engine.
pub fn update_lists(app: &AppHandle, force: bool) {
    let st = app.state::<AdblockState>();
    if st.updating.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit_to("main", STATUS_EVENT, ());
    let lists = app.state::<AppCore>().settings().adblock.lists;
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mut changed = false;
    let mut errors = vec![];
    for id in &lists {
        let Ok(def) = nova_adblock::list(id) else { continue };
        let fresh = st.blocker.updated_at(id).is_some_and(|t| now - t < UPDATE_EVERY_MS);
        if fresh && !force {
            continue;
        }
        let t = std::time::Instant::now();
        let result = os::https_get(def.url, nova_adblock::MAX_LIST_BYTES)
            .and_then(|b| nova_adblock::validate_list(&b).map_err(|e| e.to_string()))
            .and_then(|text| st.blocker.store_list(id, &text).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                changed = true;
                tracing::info!(list = id, ms = t.elapsed().as_millis() as u64, "filter list updated");
            }
            Err(e) => {
                tracing::warn!(list = id, error = %e, "filter list download failed");
                errors.push(format!("{}: {e}", def.name));
            }
        }
    }
    if changed || (!st.blocker.is_loaded() && errors.len() < lists.len()) {
        let t = std::time::Instant::now();
        match st.blocker.rebuild(&lists) {
            Ok(ready) => tracing::info!(ready, ms = t.elapsed().as_millis() as u64, "filter engine rebuilt"),
            Err(e) => {
                tracing::warn!(error = %e, "filter engine rebuild failed");
                errors.push(e.to_string());
            }
        }
    }
    *st.last_error.lock().unwrap_or_else(|e| e.into_inner()) = (!errors.is_empty()).then(|| errors.join("; "));
    st.updating.store(false, Ordering::SeqCst);
    let _ = app.emit_to("main", STATUS_EVENT, ());
}

/// Settings changed: follow the on/off switch and the list selection.
pub fn on_settings(app: &AppHandle, before: &nova_data::settings::AdblockSettings) {
    let s = app.state::<AppCore>().settings().adblock;
    let st = app.state::<AdblockState>();
    st.enabled.store(s.enabled, Ordering::Relaxed);
    if s.enabled != before.enabled {
        refresh_page_scripts(app);
    }
    if s.lists != before.lists || (s.enabled && !before.enabled) {
        let a = app.clone();
        std::thread::spawn(move || {
            let lists = a.state::<AppCore>().settings().adblock.lists;
            let _ = a.state::<AdblockState>().blocker.rebuild(&lists);
            update_lists(&a, false);
        });
    }
}

/// The YouTube ad remover (D-029) for a profile: when blocking is on and YouTube is not one of the profile's
/// allowed sites. It needs no filter list.
pub(crate) fn page_script(st: &AdblockState, profile: &str) -> Option<String> {
    let on = st.enabled.load(Ordering::Relaxed) && !st.allowed(profile, "https://www.youtube.com/");
    on.then(|| nova_adblock::YOUTUBE_SCRIPT.to_string())
}

/// Hands the engine the current page-script choice; pages get it from their next document on.
pub fn refresh_page_scripts(app: &AppHandle) {
    let a = app.clone();
    crate::bridge::with_host_on_main(move |h| {
        let st = a.clone();
        h.set_document_script(Some(std::rc::Rc::new(move |profile: &str| {
            page_script(&st.state::<AdblockState>(), profile)
        })));
    });
}

/// The cosmetic step, after the top document's DOM is ready (main thread): hide rules for the site, then
/// generic rules for the classes and ids found on the page. CSS only; nothing else is added to the page.
pub fn on_dom_ready(app: &AppHandle, view: ViewId) {
    let st = app.state::<AdblockState>();
    if !st.enabled.load(Ordering::Relaxed) || !st.blocker.is_loaded() {
        return;
    }
    let tab = app.state::<AppCore>().browser().strip.tab_for_view(view).map(|t| (t.url.clone(), t.profile));
    let Some((url, profile)) = tab else { return };
    if host_of(&url).is_none() || st.allowed(&profiles::engine_profile_name(&profile), &url) {
        return;
    }
    let c = st.blocker.page_cosmetics(&url);
    let css = nova_adblock::hide_css(&c.hide);
    let script = format!(
        r#"(() => {{
  const css = {css};
  if (css) {{ const s = document.createElement('style'); s.textContent = css; (document.head || document.documentElement).appendChild(s); }}
  if ({skip}) return null;
  const cls = new Set(), ids = new Set();
  for (const e of document.querySelectorAll('[class],[id]')) {{
    if (e.id) ids.add(e.id);
    for (const c of e.classList) cls.add(c);
    if (cls.size + ids.size > 4000) break;
  }}
  return {{ c: [...cls], i: [...ids] }};
}})()"#,
        css = serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into()),
        skip = c.generichide,
    );
    let a = app.clone();
    let exceptions = c.exceptions;
    crate::bridge::with_host_on_main(move |h| {
        let _ = h.execute_script(view, &script, move |r| {
            let Ok(json) = r else { return };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else { return };
            let strings = |k: &str| -> Vec<String> {
                v[k].as_array().map(|x| x.iter().filter_map(|s| s.as_str().map(str::to_string)).take(4000).collect()).unwrap_or_default()
            };
            let (cls, ids) = (strings("c"), strings("i"));
            if cls.is_empty() && ids.is_empty() {
                return;
            }
            let sel = a.state::<AdblockState>().blocker.generic_selectors(&cls, &ids, &exceptions);
            let css = nova_adblock::hide_css(&sel);
            if css.is_empty() {
                return;
            }
            let add = format!(
                "(() => {{ const s = document.createElement('style'); s.textContent = {}; (document.head || document.documentElement).appendChild(s); return true; }})()",
                serde_json::to_string(&css).unwrap_or_else(|_| "\"\"".into())
            );
            crate::bridge::with_host_on_main(|h| {
                let _ = h.execute_script(view, &add, |_| {});
            });
        });
    });
}

// ---- commands ----

#[tauri::command]
pub async fn adblock_status(core: State<'_, AppCore>, st: State<'_, AdblockState>) -> AppResult<AdblockStatus> {
    st.flush(&core);
    let s = core.settings().adblock;
    let daily = data::daily(core.db(), 7)?.into_iter().map(|(day, blocked)| DayCount { day, blocked }).collect();
    Ok(AdblockStatus {
        enabled: s.enabled,
        ready: st.blocker.is_loaded(),
        updating: st.updating.load(Ordering::SeqCst),
        lists: st.blocker.status(&s.lists),
        last_error: st.last_error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
        daily,
    })
}

/// Downloads all enabled lists now.
#[tauri::command]
pub async fn adblock_update_now(app: AppHandle) -> AppResult<()> {
    tauri::async_runtime::spawn_blocking(move || update_lists(&app, true));
    Ok(())
}

/// Switches a known list on or off. Returns the updated settings.
#[tauri::command]
pub async fn adblock_set_list(app: AppHandle, id: String, enabled: bool) -> AppResult<nova_data::settings::Settings> {
    nova_adblock::list(&id).map_err(|_| AppError::new(ErrorCode::Validation, "unknown list").with_field("id"))?;
    let core = app.state::<AppCore>();
    let before = core.settings().adblock;
    let mut lists = before.lists.clone();
    lists.retain(|l| *l != id);
    if enabled {
        lists.push(id);
    }
    let s = core.update_settings(&serde_json::json!({ "adblock": { "lists": lists } }))?;
    on_settings(&app, &before);
    Ok(s)
}

/// Shield data for the active tab.
#[tauri::command]
pub async fn adblock_page(core: State<'_, AppCore>, st: State<'_, AdblockState>) -> AppResult<PageBlock> {
    let t = core.browser().strip.active_tab().map(|t| (t.id, t.view, t.url.clone(), t.profile));
    let Some((tab, view, url, profile)) = t else { return Err(AppError::new(ErrorCode::NotFound, "no tab")) };
    Ok(PageBlock {
        tab,
        site: site_of(&url).unwrap_or_default(),
        blocked: st.page_count(view, &url),
        allowed: st.allowed(&profiles::engine_profile_name(&profile), &url),
    })
}

/// Turns blocking off (`allowed`) or on for the active tab's site in its profile. The UI reloads the page.
#[tauri::command]
pub async fn adblock_set_site(
    app: AppHandle,
    core: State<'_, AppCore>,
    st: State<'_, AdblockState>,
    allowed: bool,
) -> AppResult<String> {
    let t = core.browser().strip.active_tab().map(|t| (t.url.clone(), t.profile));
    let Some((url, profile)) = t else { return Err(AppError::new(ErrorCode::NotFound, "no tab")) };
    let host = host_of(&url).ok_or_else(|| AppError::new(ErrorCode::Validation, "not a web page"))?;
    let r = set_site(&core, &st, profile, &host, allowed);
    refresh_page_scripts(&app);
    r
}

pub(crate) fn set_site(
    core: &AppCore,
    st: &AdblockState,
    profile: Uuid,
    host: &str,
    allowed: bool,
) -> AppResult<String> {
    let site = data::set_exception(&*core.profile_db(profile)?, host, allowed)?;
    let mut ex = st.exceptions();
    let set = ex.entry(profiles::engine_profile_name(&profile)).or_default();
    if allowed {
        set.insert(site.clone());
    } else {
        set.remove(&site);
    }
    tracing::info!(allowed, "adblock site exception changed");
    Ok(site)
}

/// Sites where blocking is off, for a profile (settings panel).
#[tauri::command]
pub async fn adblock_exceptions(core: State<'_, AppCore>, profile_id: Uuid) -> AppResult<Vec<String>> {
    Ok(data::exceptions(&*core.profile_db(profile_id)?)?)
}

#[tauri::command]
pub async fn adblock_remove_exception(
    app: AppHandle,
    core: State<'_, AppCore>,
    st: State<'_, AdblockState>,
    profile_id: Uuid,
    host: String,
) -> AppResult<()> {
    let r = set_site(&core, &st, profile_id, &host, false).map(|_| ());
    refresh_page_scripts(&app);
    r
}

#[tauri::command]
pub async fn adblock_clear_stats(core: State<'_, AppCore>, st: State<'_, AdblockState>) -> AppResult<()> {
    st.unsaved.store(0, Ordering::Relaxed);
    Ok(data::clear_daily(core.db())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_engine::ResourceKind;

    fn state() -> AdblockState {
        let st = AdblockState::new(std::path::Path::new("unused"), true);
        let list = "[Adblock Plus 2.0]\n! a\n! b\n||ads.example^\n||ads2.example^\n||ads3.example^\n||ads4.example^\n||ads5.example^\n||ads6.example^\n||ads7.example^\n";
        st.blocker.set_engine(Some(nova_adblock::build(&[list.into()])));
        st
    }

    fn req<'a>(profile: &'a str, page: &'a str) -> RequestInfo<'a> {
        RequestInfo { view: 1, profile, url: "https://ads.example/x.js", page_url: page, kind: ResourceKind::Script }
    }

    #[test]
    fn youtube_script_follows_switch_and_allowed_sites() {
        let st = state();
        assert!(page_script(&st, "p").is_some_and(|s| s.contains("adPlacements")));
        st.exceptions().entry("p".into()).or_default().insert("youtube.com".into());
        assert!(page_script(&st, "p").is_none(), "YouTube allowed in this profile");
        assert!(page_script(&st, "other").is_some());
        st.enabled.store(false, Ordering::Relaxed);
        assert!(page_script(&st, "other").is_none(), "blocking off");
    }

    #[test]
    fn blocks_counts_per_page_and_respects_switch() {
        let st = state();
        assert!(st.check(&req("p", "https://news.example/a")));
        assert!(st.check(&req("p", "https://news.example/a")));
        assert_eq!(st.page_count(Some(1), "https://news.example/a"), 2);
        assert!(st.check(&req("p", "https://news.example/b")));
        assert_eq!(st.page_count(Some(1), "https://news.example/b"), 1, "new page resets");
        assert_eq!(st.page_count(Some(1), "https://news.example/a"), 0);
        // Reload of the same address: the navigation start resets the counter.
        let doc = RequestInfo {
            kind: ResourceKind::Document,
            url: "https://news.example/b",
            ..req("p", "https://news.example/b")
        };
        assert!(!st.check(&doc), "the top-level document is never blocked");
        assert_eq!(st.page_count(Some(1), "https://news.example/b"), 0, "reload resets");
        st.enabled.store(false, Ordering::Relaxed);
        assert!(!st.check(&req("p", "https://news.example/b")));
        assert_eq!(st.unsaved.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn exceptions_are_per_profile_and_cover_subdomains() {
        let st = state();
        st.exceptions().entry("p".into()).or_default().insert("news.example".into());
        assert!(!st.check(&req("p", "https://www.news.example/a")));
        assert!(!st.check(&req("p", "https://m.news.example/a")));
        assert!(st.check(&req("other", "https://news.example/a")), "other profile still blocks");
        assert!(st.check(&req("p", "https://example/a")));
    }
}
