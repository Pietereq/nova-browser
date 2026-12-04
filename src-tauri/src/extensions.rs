//! Browser extensions in the app (D-002, D-022): install from a store link, a `.crx` file or an unpacked folder
//! (always after a consent screen), enable/disable/remove, pins, popups and daily updates.
//! Package checks live in `nova-extensions`; the engine side in `nova-engine`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use nova_data::extensions::{self as data, ExtensionRecord};
use nova_data::profiles;
use nova_engine::{ExtensionInfo, ViewId};
use nova_extensions::{Manifest, Permission, Store};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;
use uuid::Uuid;

use crate::core::{AppCore, CssRect};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::{bridge, os};

pub const CHANGED_EVENT: &str = "extensions://changed";
/// `true` when a popup opened, `false` when it closed (the UI closes it on clicks outside).
pub const POPUP_EVENT: &str = "extensions://popup";
const UPDATE_EVERY_S: i64 = 24 * 3600;

/// How an extension was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Source {
    Chrome,
    Edge,
    Crx,
    Folder,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Source::Chrome => "chrome",
            Source::Edge => "edge",
            Source::Crx => "crx",
            Source::Folder => "folder",
        }
    }
    fn parse(s: &str) -> Source {
        match s {
            "chrome" => Source::Chrome,
            "edge" => Source::Edge,
            "crx" => Source::Crx,
            _ => Source::Folder,
        }
    }
}

/// A checked package waiting for the user's consent.
struct Pending {
    profile: Uuid,
    /// Known for packages (from the signature); for folders the engine decides.
    id: Option<String>,
    source: Source,
    staging: PathBuf,
    manifest: Manifest,
}

#[derive(Default)]
pub struct ExtState {
    pending: Mutex<HashMap<String, Pending>>,
    updating: AtomicBool,
    /// The open popup: view and extension id.
    popup: Mutex<Option<(ViewId, String)>>,
}

impl ExtState {
    pub fn popup_view(&self) -> Option<ViewId> {
        self.popup.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(v, _)| *v)
    }

    /// Installs waiting on the consent screen (self-test).
    pub fn pending_count(&self) -> usize {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_popup(&self, view: ViewId) -> bool {
        self.popup.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(v, _)| *v == view)
    }
}

/// The consent screen's data.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PendingInstall {
    pub token: String,
    pub profile_id: Uuid,
    pub source: Source,
    pub manifest: Manifest,
    /// `data:` URL of the icon, if any.
    pub icon: Option<String>,
    /// Another installed extension already uses this id (reinstall / update by hand).
    pub replaces: Option<String>,
    /// An ad blocker: NOVA has its own blocking (D-022 note).
    pub is_ad_blocker: bool,
}

/// An installed extension for the panel and the toolbar.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExtensionView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: Source,
    pub enabled: bool,
    pub pinned: bool,
    pub has_popup: bool,
    pub icon: Option<String>,
    pub permissions: Vec<Permission>,
    pub sites: Vec<String>,
    pub other_permissions: Vec<String>,
    /// An update that asks for more permissions: its version and the new permissions.
    pub pending_update: Option<PendingUpdate>,
    /// Loaded in the engine but missing from NOVA's records (or the other way round).
    pub broken: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PendingUpdate {
    pub version: String,
    pub added: Vec<Permission>,
}

/// Result of an update check.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateReport {
    pub checked: u32,
    pub updated: Vec<String>,
    pub waiting_for_consent: Vec<String>,
    pub errors: Vec<String>,
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Validation, msg)
}

pub(crate) fn ext_err(e: nova_extensions::ExtError) -> AppError {
    use nova_extensions::ExtError as E;
    match e {
        E::Signature(m) => AppError::new(ErrorCode::Blocked, format!("signature: {m}")),
        E::Unsupported(m) => invalid(format!("unsupported: {m}")),
        E::Manifest(m) => invalid(format!("manifest: {m}")),
        E::Format(m) => invalid(format!("package: {m}")),
        E::Io(e) => AppError::internal("extension files", e),
    }
}

fn engine_err(e: nova_engine::EngineError) -> AppError {
    AppError::new(ErrorCode::Engine, e.to_string())
}

/// `<data>/Extensions/<profile>`.
pub(crate) fn profile_dir(core: &AppCore, profile: Uuid) -> PathBuf {
    core.paths.root.join("Extensions").join(profile.simple().to_string())
}

fn staging_dir(core: &AppCore) -> PathBuf {
    core.paths.root.join("Extensions").join("staging").join(Uuid::new_v4().simple().to_string())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// `data:` URL of a PNG/JPEG/SVG icon inside the extension folder (max 256 KB).
fn icon_data_url(root: &Path, rel: Option<&str>) -> Option<String> {
    use base64::Engine;
    let rel = rel?;
    if rel.contains("..") {
        return None;
    }
    let path = root.join(rel);
    let bytes = std::fs::read(&path).ok().filter(|b| b.len() <= 256 * 1024)?;
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        _ => return None,
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn is_ad_blocker(m: &Manifest) -> bool {
    let n = m.name.to_ascii_lowercase();
    ["ublock", "adblock", "adguard", "ghostery", "ad block"].iter().any(|k| n.contains(k))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::internal("join", e))?
}

/// Runs an engine call that answers through a callback, and waits for the answer (60 s).
pub(crate) async fn engine<R: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&nova_engine::EngineHost, Box<dyn FnOnce(nova_engine::Result<R>) + Send>) + Send + 'static,
) -> AppResult<R> {
    let (tx, rx) = std::sync::mpsc::channel();
    bridge::call(app, move |h| {
        f(
            h,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        )
    })
    .await?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(60)))
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Engine, "the engine did not answer"))?
        .map_err(engine_err)
}

async fn engine_list(app: &AppHandle, profile: Uuid) -> AppResult<Vec<ExtensionInfo>> {
    let name = profiles::engine_profile_name(&profile);
    engine(app, move |h, done| h.extensions_list(&name, done)).await
}

fn changed(app: &AppHandle) {
    let _ = app.emit_to("main", CHANGED_EVENT, ());
}

// ---- preparing an install (download / file / folder → check → consent screen) ----

fn prepare(
    core: &AppCore,
    st: &ExtState,
    profile: Uuid,
    source: Source,
    id: Option<String>,
    staging: PathBuf,
) -> AppResult<PendingInstall> {
    let manifest = match nova_extensions::read_manifest(&staging) {
        Ok(m) => m,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(ext_err(e));
        }
    };
    let db = core.profile_db(profile)?;
    let replaces = id.as_deref().and_then(|i| data::get(&db, i).ok().flatten()).map(|r| r.version);
    let token = Uuid::new_v4().simple().to_string();
    let view = PendingInstall {
        token: token.clone(),
        profile_id: profile,
        source,
        icon: icon_data_url(&staging, manifest.icon.as_deref()),
        is_ad_blocker: is_ad_blocker(&manifest),
        manifest: manifest.clone(),
        replaces,
    };
    let mut p = st.pending.lock().unwrap_or_else(|e| e.into_inner());
    // Old consent screens that were never answered.
    for (_, old) in p.drain() {
        let _ = std::fs::remove_dir_all(&old.staging);
    }
    p.insert(token, Pending { profile, id, source, staging, manifest });
    Ok(view)
}

/// Downloads, verifies and unpacks a CRX into a new staging folder. Returns (id, staging).
fn fetch_crx(core: &AppCore, url: &str, expected_id: Option<&str>) -> AppResult<(String, PathBuf)> {
    let bytes = os::https_get(url, nova_extensions::MAX_CRX_BYTES)
        .map_err(|e| AppError::new(ErrorCode::Engine, format!("download failed: {e}")))?;
    unpack_crx(core, &bytes, expected_id)
}

fn unpack_crx(core: &AppCore, bytes: &[u8], expected_id: Option<&str>) -> AppResult<(String, PathBuf)> {
    let (v, zip) = nova_extensions::verify_crx(bytes, expected_id).map_err(ext_err)?;
    let staging = staging_dir(core);
    nova_extensions::unpack(zip, &staging, &v.publisher_key).map_err(ext_err)?;
    tracing::info!(id = %v.id, signatures = v.valid_signatures, "extension package verified");
    Ok((v.id, staging))
}

/// A Chrome Web Store / Edge Add-ons link (or the page open in the active tab) → consent screen.
#[tauri::command]
pub async fn ext_prepare_store(app: AppHandle, profile_id: Uuid, link: String) -> AppResult<PendingInstall> {
    let (store, id) = nova_extensions::parse_store_link(&link)
        .ok_or_else(|| invalid("not a Chrome Web Store or Edge Add-ons extension link").with_field("link"))?;
    blocking(move || {
        let core = app.state::<AppCore>();
        let (id, staging) = fetch_crx(&core, &store.download_url(&id), Some(&id))?;
        let source = if store == Store::Chrome { Source::Chrome } else { Source::Edge };
        prepare(&core, &app.state::<ExtState>(), profile_id, source, Some(id), staging)
    })
    .await
}

/// A `.crx` file chosen in the system dialog → consent screen. `None` when cancelled.
#[tauri::command]
pub async fn ext_prepare_file(app: AppHandle, profile_id: Uuid) -> AppResult<Option<PendingInstall>> {
    let filter = os::FileFilter { name: "Rozszerzenie (*.crx)", pattern: "*.crx" };
    let path = crate::vault::on_main(&app, move |h| os::pick_open_file(h, "Wybierz plik rozszerzenia", &filter))
        .await?
        .map_err(|e| AppError::internal("file dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    blocking(move || {
        let core = app.state::<AppCore>();
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
        if len > nova_extensions::MAX_CRX_BYTES as u64 {
            return Err(invalid("package too large"));
        }
        let bytes = std::fs::read(&path).map_err(|e| AppError::internal("read crx", e))?;
        let (id, staging) = unpack_crx(&core, &bytes, None)?;
        prepare(&core, &app.state::<ExtState>(), profile_id, Source::Crx, Some(id), staging).map(Some)
    })
    .await
}

/// An unpacked extension folder (developer mode) → consent screen. The folder is copied; the original is not used.
#[tauri::command]
pub async fn ext_prepare_folder(app: AppHandle, profile_id: Uuid) -> AppResult<Option<PendingInstall>> {
    let path = crate::vault::on_main(&app, |h| os::pick_folder(h, "Wybierz folder rozszerzenia"))
        .await?
        .map_err(|e| AppError::internal("folder dialog", e))?;
    let Some(path) = path else { return Ok(None) };
    prepare_folder_path(app, profile_id, path).await.map(Some)
}

pub(crate) async fn prepare_folder_path(app: AppHandle, profile_id: Uuid, path: PathBuf) -> AppResult<PendingInstall> {
    blocking(move || {
        let core = app.state::<AppCore>();
        if !path.join("manifest.json").is_file() {
            return Err(invalid("the folder has no manifest.json"));
        }
        let staging = staging_dir(&core);
        nova_extensions::copy_folder(&path, &staging).map_err(ext_err)?;
        // With a "key" in the manifest the id is fixed (a reinstall replaces the extension and keeps its data);
        // without one the engine derives it from the folder.
        let id = key_id(&staging);
        prepare(&core, &app.state::<ExtState>(), profile_id, Source::Folder, id, staging)
    })
    .await
}

/// Extension id from the manifest's "key" (base64 DER public key), if present.
fn key_id(root: &Path) -> Option<String> {
    use base64::Engine;
    let raw = std::fs::read_to_string(root.join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let der = base64::engine::general_purpose::STANDARD.decode(v["key"].as_str()?.trim()).ok()?;
    Some(nova_extensions::id_from_key(&der))
}

/// The consent screen's answer. On "accept" the extension is loaded into the profile and recorded.
#[tauri::command]
pub async fn ext_confirm(app: AppHandle, token: String, accept: bool) -> AppResult<Option<ExtensionView>> {
    let p = app.state::<ExtState>().pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&token);
    let p = p.ok_or_else(|| AppError::new(ErrorCode::NotFound, "this install is no longer waiting"))?;
    if !accept {
        let _ = std::fs::remove_dir_all(&p.staging);
        return Ok(None);
    }
    let r = install(&app, p).await;
    changed(&app);
    r.map(Some)
}

async fn install(app: &AppHandle, p: Pending) -> AppResult<ExtensionView> {
    let core = app.state::<AppCore>();
    let db = core.profile_db(p.profile)?;
    let old = p.id.as_deref().and_then(|i| data::get(&db, i).ok().flatten());
    let name = profiles::engine_profile_name(&p.profile);
    let base = profile_dir(&core, p.profile);
    std::fs::create_dir_all(&base).map_err(|e| AppError::internal("mkdir", e))?;
    if let Some(old) = &old {
        // A new version of an installed extension. Removing it would delete its data (measured: chrome.storage
        // is lost), so its files are replaced in place while it is disabled, then it is enabled again.
        let info = replace_in_place(app, &name, &base.join(&old.dir), &p.staging, &old.id).await?;
        let rec = record(&p, &info, old.dir.clone(), old.pinned);
        data::upsert(&db, &rec)?;
        tracing::info!(id = %info.id, from = %old.version, to = %rec.version, "extension updated in place");
        return Ok(view_of(&core, p.profile, &rec, Some(&info)));
    }
    let dir = Uuid::new_v4().simple().to_string();
    let final_dir = base.join(&dir);
    std::fs::rename(&p.staging, &final_dir).map_err(|e| AppError::internal("move extension", e))?;
    let (n, f) = (name.clone(), final_dir.clone());
    let info = match engine(app, move |h, done| h.extension_add(&n, &f, done)).await {
        Ok(i) => i,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&final_dir);
            return Err(e);
        }
    };
    if let Some(want) = &p.id {
        if &info.id != want {
            // The engine derived another id: the store id would be lost (D-002). Undo.
            let (n, id) = (name.clone(), info.id.clone());
            let _ = engine(app, move |h, done| h.extension_remove(&n, &id, done)).await;
            let _ = std::fs::remove_dir_all(&final_dir);
            return Err(AppError::new(ErrorCode::Engine, format!("engine loaded {} instead of {want}", info.id)));
        }
    }
    let rec = record(&p, &info, dir, false);
    data::upsert(&db, &rec)?;
    tracing::info!(id = %info.id, source = p.source.as_str(), "extension installed");
    Ok(view_of(&core, p.profile, &rec, Some(&info)))
}

fn record(p: &Pending, info: &ExtensionInfo, dir: String, pinned: bool) -> ExtensionRecord {
    let update_url = match p.source {
        Source::Chrome => Some(Store::Chrome.update_url().to_string()),
        Source::Edge => Some(Store::Edge.update_url().to_string()),
        Source::Crx => p.manifest.update_url.clone().filter(|u| u.starts_with("https://")),
        Source::Folder => None,
    };
    ExtensionRecord {
        id: info.id.clone(),
        dir,
        name: p.manifest.name.clone(),
        version: p.manifest.version.clone(),
        source: p.source.as_str().into(),
        update_url,
        pinned,
        manifest_json: serde_json::to_string(&p.manifest).unwrap_or_default(),
        installed_at: now(),
        updated_at: now(),
        pending_json: None,
        pending_dir: None,
    }
}

/// Disables the extension, swaps its folder for `staging` (the old one is kept until the swap worked), and enables
/// it again so the engine reloads it. Same folder path, same id, data kept.
async fn replace_in_place(
    app: &AppHandle,
    profile: &str,
    dir: &Path,
    staging: &Path,
    id: &str,
) -> AppResult<ExtensionInfo> {
    let (n, i) = (profile.to_string(), id.to_string());
    let was_enabled =
        engine_list_by_name(app, profile).await?.into_iter().find(|e| e.id == id).is_some_and(|e| e.enabled);
    if was_enabled {
        engine(app, move |h, done| h.extension_set_enabled(&n, &i, false, done)).await?;
    }
    let backup = dir.with_extension("old");
    let _ = std::fs::remove_dir_all(&backup);
    let swapped = std::fs::rename(dir, &backup).and_then(|_| {
        std::fs::rename(staging, dir).inspect_err(|_| {
            let _ = std::fs::rename(&backup, dir); // put the old version back
        })
    });
    let (n, i) = (profile.to_string(), id.to_string());
    let enabled = engine(app, move |h, done| h.extension_set_enabled(&n, &i, true, done)).await;
    match swapped {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&backup);
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(staging);
            return Err(AppError::internal("replace extension files", e));
        }
    }
    if !was_enabled {
        let (n, i) = (profile.to_string(), id.to_string());
        let _ = engine(app, move |h, done| h.extension_set_enabled(&n, &i, false, done)).await;
    }
    enabled?;
    engine_list_by_name(app, profile)
        .await?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| AppError::new(ErrorCode::Engine, "extension missing after the update"))
}

async fn engine_list_by_name(app: &AppHandle, profile: &str) -> AppResult<Vec<ExtensionInfo>> {
    let name = profile.to_string();
    engine(app, move |h, done| h.extensions_list(&name, done)).await
}

fn view_of(core: &AppCore, profile: Uuid, r: &ExtensionRecord, engine: Option<&ExtensionInfo>) -> ExtensionView {
    let root = profile_dir(core, profile).join(&r.dir);
    let m: Option<Manifest> = nova_extensions::read_manifest(&root).ok();
    let pending = r.pending_json.as_deref().and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok()).map(|v| {
        PendingUpdate {
            version: v["version"].as_str().unwrap_or("").to_string(),
            added: serde_json::from_value(v["added"].clone()).unwrap_or_default(),
        }
    });
    ExtensionView {
        id: r.id.clone(),
        name: r.name.clone(),
        version: r.version.clone(),
        source: Source::parse(&r.source),
        enabled: engine.is_some_and(|e| e.enabled),
        pinned: r.pinned,
        has_popup: m.as_ref().is_some_and(|m| m.popup.is_some()),
        icon: icon_data_url(&root, m.as_ref().and_then(|m| m.icon.as_deref())),
        permissions: m.as_ref().map(|m| m.permissions.clone()).unwrap_or_default(),
        sites: m.as_ref().map(|m| m.sites.clone()).unwrap_or_default(),
        other_permissions: m.as_ref().map(|m| m.other_permissions.clone()).unwrap_or_default(),
        pending_update: pending,
        broken: engine.is_none() || m.is_none(),
    }
}

// ---- managing ----

#[tauri::command]
pub async fn ext_list(app: AppHandle, profile_id: Uuid) -> AppResult<Vec<ExtensionView>> {
    let loaded = engine_list(&app, profile_id).await?;
    let core = app.state::<AppCore>();
    let recs = data::list(&*core.profile_db(profile_id)?)?;
    Ok(recs.iter().map(|r| view_of(&core, profile_id, r, loaded.iter().find(|e| e.id == r.id))).collect())
}

#[tauri::command]
pub async fn ext_set_enabled(app: AppHandle, profile_id: Uuid, id: String, enabled: bool) -> AppResult<()> {
    let name = profiles::engine_profile_name(&profile_id);
    let r = engine(&app, move |h, done| h.extension_set_enabled(&name, &id, enabled, done)).await;
    changed(&app);
    r
}

#[tauri::command]
pub async fn ext_set_pinned(
    app: AppHandle,
    core: State<'_, AppCore>,
    profile_id: Uuid,
    id: String,
    pinned: bool,
) -> AppResult<()> {
    data::set_pinned(&*core.profile_db(profile_id)?, &id, pinned)?;
    changed(&app);
    Ok(())
}

/// Removes the extension from the engine (its data too), its files and its record.
#[tauri::command]
pub async fn ext_remove(app: AppHandle, profile_id: Uuid, id: String) -> AppResult<()> {
    let name = profiles::engine_profile_name(&profile_id);
    let i2 = id.clone();
    let removed = engine(&app, move |h, done| h.extension_remove(&name, &i2, done)).await;
    let core = app.state::<AppCore>();
    let db = core.profile_db(profile_id)?;
    if let Some(r) = data::get(&db, &id)? {
        let _ = std::fs::remove_dir_all(profile_dir(&core, profile_id).join(&r.dir));
        if let Some(p) = r.pending_dir {
            let _ = std::fs::remove_dir_all(profile_dir(&core, profile_id).join(p));
        }
        data::remove(&db, &id)?;
    } else {
        removed?;
    }
    tracing::info!(id = %id, "extension removed");
    changed(&app);
    Ok(())
}

// ---- popups ----

/// Opens the extension's popup page under `anchor` (CSS px), in a small view of the same profile.
#[tauri::command]
pub async fn ext_open_popup(app: AppHandle, profile_id: Uuid, id: String, anchor: CssRect) -> AppResult<()> {
    close_popup(&app).await;
    let core = app.state::<AppCore>();
    let rec = data::get(&*core.profile_db(profile_id)?, &id)?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "extension"))?;
    let m = nova_extensions::read_manifest(&profile_dir(&core, profile_id).join(&rec.dir)).map_err(ext_err)?;
    let popup = m.popup.ok_or_else(|| invalid("this extension has no popup"))?;
    let url = format!("chrome-extension://{id}/{popup}");
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    // Like Chrome: start small and hidden, then grow to the page's preferred size (a page cannot report a width
    // smaller than its view) and show it.
    let rect = popup_rect(&app, anchor, 80.0, 40.0);
    let bounds = rect.to_physical(scale)?;
    let spec = AppCore::engine_spec(&profile_id);
    let view = bridge::call(&app, move |h| h.create_view(&spec, &url, bounds, false)).await?.map_err(engine_err)?;
    *app.state::<ExtState>().popup.lock().unwrap_or_else(|e| e.into_inner()) = Some((view, id));
    let _ = app.emit_to("main", POPUP_EVENT, true);
    // Popups size themselves to their content (Chrome: up to 800 × 600).
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut shown = false;
        for ms in [150u64, 150, 200, 500, 1000, 2000] {
            tokio_sleep(ms).await;
            if !a.state::<ExtState>().is_popup(view) {
                return;
            }
            let fitted = fit_popup(&a, view, anchor).await;
            // Show once it has a size, or after ~1 s at the latest (a page that is still loading).
            if !shown && (fitted || ms >= 500) {
                shown = true;
                let _ = bridge::call(&a, move |h| {
                    let _ = h.set_visible(view, true);
                    h.focus(view)
                })
                .await;
            }
        }
    });
    Ok(())
}

async fn tokio_sleep(ms: u64) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(Duration::from_millis(ms))).await;
}

/// Popup rectangle: right-aligned to the anchor, below it, inside the window.
fn popup_rect(app: &AppHandle, anchor: CssRect, w: f64, h: f64) -> CssRect {
    let (ww, wh) = app
        .get_webview_window("main")
        .and_then(|win| Some((win.inner_size().ok()?, win.scale_factor().ok()?)))
        .map(|(s, f)| (s.width as f64 / f, s.height as f64 / f))
        .unwrap_or((1280.0, 800.0));
    let w = w.clamp(80.0, 800.0).min(ww - 16.0);
    let h = h.clamp(40.0, 600.0).min(wh - anchor.y - anchor.height - 12.0).max(40.0);
    let x = (anchor.x + anchor.width - w).clamp(8.0, (ww - w - 8.0).max(8.0));
    CssRect { x, y: anchor.y + anchor.height + 4.0, width: w, height: h }
}

/// Sizes the popup to its page; false when the page could not be measured yet.
async fn fit_popup(app: &AppHandle, view: ViewId, anchor: CssRect) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let js = "JSON.stringify([Math.ceil(document.documentElement.scrollWidth), Math.ceil(document.documentElement.scrollHeight)])";
    let _ = bridge::call(app, move |h| {
        h.execute_script(view, js, move |r| {
            let _ = tx.send(r);
        })
    })
    .await;
    let Ok(Ok(Ok(json))) = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(3))).await
    else {
        return false;
    };
    let s: String = serde_json::from_str(&json).unwrap_or_default();
    let Ok([w, h]) = serde_json::from_str::<[f64; 2]>(&s) else { return false };
    if w < 10.0 || h < 10.0 {
        return false;
    }
    let rect = popup_rect(app, anchor, w, h);
    let scale = app.get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
    if let Ok(b) = rect.to_physical(scale) {
        let _ = bridge::call(app, move |h| h.set_bounds(view, b)).await;
    }
    true
}

pub async fn close_popup(app: &AppHandle) {
    let v = app.state::<ExtState>().popup.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((view, _)) = v {
        let _ = app.emit_to("main", POPUP_EVENT, false);
        let _ = bridge::call(app, move |h| h.close(view)).await;
    }
}

#[tauri::command]
pub async fn ext_close_popup(app: AppHandle) -> AppResult<()> {
    close_popup(&app).await;
    Ok(())
}

/// Main thread: an extension popup or helper view asked to close, or opened a page.
pub fn on_side_view_event(app: &AppHandle, ev: &nova_engine::EngineEvent) -> bool {
    use nova_engine::EngineEvent as E;
    let st = app.state::<ExtState>();
    match ev {
        E::CloseRequested { view } if st.is_popup(*view) => {
            let a = app.clone();
            tauri::async_runtime::spawn(async move { close_popup(&a).await });
            true
        }
        // Like Chrome: the popup closes when another page takes focus; its own focus is not a tab event.
        E::Focused { view } => {
            if st.is_popup(*view) {
                return true;
            }
            if st.popup_view().is_some() {
                let a = app.clone();
                tauri::async_runtime::spawn(async move { close_popup(&a).await });
            }
            false
        }
        // Links from a popup (or from an extension's background via a helper view) open as tabs.
        E::NewWindowRequested { view, url, .. }
            if st.is_popup(*view) || bridge::with_host_on_main(|h| h.is_profile_helper(*view)).unwrap_or(false) =>
        {
            let url = url.clone();
            let a = app.clone();
            tauri::async_runtime::spawn(async move {
                close_popup(&a).await;
                let fx = a.state::<AppCore>().browser().open(&url, None, false).1;
                let a2 = a.clone();
                let _ = bridge::call(&a, move |h| crate::browser::run_effects(&a2, h, fx)).await;
            });
            true
        }
        _ => false,
    }
}

// ---- updates ----

/// Checks every profile's store extensions once a day (and on request).
pub fn start(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            let _ = check_updates(&a, false);
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

fn check_updates(app: &AppHandle, force: bool) -> UpdateReport {
    let st = app.state::<ExtState>();
    let mut rep = UpdateReport::default();
    if st.updating.swap(true, Ordering::SeqCst) {
        return rep;
    }
    let core = app.state::<AppCore>();
    for p in core.profiles().unwrap_or_default() {
        let Ok(db) = core.profile_db(p.id) else { continue };
        for r in data::list(&db).unwrap_or_default() {
            let Some(url) = r.update_url.clone() else { continue };
            if !force && now() - r.updated_at < UPDATE_EVERY_S {
                continue;
            }
            rep.checked += 1;
            match update_one(app, p.id, &r, &url) {
                Ok(Some(true)) => rep.updated.push(r.name.clone()),
                Ok(Some(false)) => rep.waiting_for_consent.push(r.name.clone()),
                Ok(None) => {
                    // Up to date: remember when it was checked.
                    let mut r2 = r.clone();
                    r2.updated_at = now();
                    let _ = data::upsert(&db, &r2);
                }
                Err(e) => rep.errors.push(format!("{}: {}", r.name, e.message)),
            }
        }
    }
    st.updating.store(false, Ordering::SeqCst);
    if !rep.updated.is_empty() || !rep.waiting_for_consent.is_empty() {
        changed(app);
    }
    tracing::info!(
        checked = rep.checked,
        updated = rep.updated.len(),
        waiting = rep.waiting_for_consent.len(),
        errors = rep.errors.len(),
        "extension update check"
    );
    rep
}

/// One extension: `Some(true)` updated, `Some(false)` parked for consent, `None` no update.
fn update_one(app: &AppHandle, profile: Uuid, r: &ExtensionRecord, update_url: &str) -> AppResult<Option<bool>> {
    let core = app.state::<AppCore>();
    let xml = os::https_get(&nova_extensions::update_check_url(update_url, &r.id, &r.version), 1024 * 1024)
        .map_err(|e| AppError::new(ErrorCode::Engine, format!("update check failed: {e}")))?;
    let xml = String::from_utf8_lossy(&xml);
    let Some(u) = nova_extensions::parse_update_response(&xml).into_iter().find(|u| u.id == r.id) else {
        return Ok(None);
    };
    if !nova_extensions::version_newer(&u.version, &r.version) {
        return Ok(None);
    }
    let (_, staging) = fetch_crx(&core, &u.codebase, Some(&r.id))?;
    let new = nova_extensions::read_manifest(&staging).map_err(ext_err)?;
    let old: Option<Manifest> = nova_extensions::read_manifest(&profile_dir(&core, profile).join(&r.dir)).ok();
    let added = old.as_ref().map(|o| nova_extensions::added_permissions(o, &new)).unwrap_or_default();
    let db = core.profile_db(profile)?;
    if !added.is_empty() {
        // Park it: the user decides in the panel.
        let dir = Uuid::new_v4().simple().to_string();
        std::fs::rename(&staging, profile_dir(&core, profile).join(&dir))
            .map_err(|e| AppError::internal("park update", e))?;
        if let Some(prev) = &r.pending_dir {
            let _ = std::fs::remove_dir_all(profile_dir(&core, profile).join(prev));
        }
        let json = serde_json::json!({ "version": new.version, "added": added }).to_string();
        data::set_pending(&db, &r.id, Some((&json, &dir)))?;
        return Ok(Some(false));
    }
    let p = Pending { profile, id: Some(r.id.clone()), source: Source::parse(&r.source), staging, manifest: new };
    tauri::async_runtime::block_on(install(app, p))?;
    Ok(Some(true))
}

#[tauri::command]
pub async fn ext_update_now(app: AppHandle) -> AppResult<UpdateReport> {
    blocking(move || Ok(check_updates(&app, true))).await
}

/// Installs a parked update (the user accepted its new permissions).
#[tauri::command]
pub async fn ext_accept_update(app: AppHandle, profile_id: Uuid, id: String) -> AppResult<ExtensionView> {
    let core = app.state::<AppCore>();
    let db = core.profile_db(profile_id)?;
    let r = data::get(&db, &id)?.ok_or_else(|| AppError::new(ErrorCode::NotFound, "extension"))?;
    let dir = r.pending_dir.clone().ok_or_else(|| AppError::new(ErrorCode::NotFound, "no waiting update"))?;
    let staging = profile_dir(&core, profile_id).join(&dir);
    let manifest = nova_extensions::read_manifest(&staging).map_err(ext_err)?;
    data::set_pending(&db, &id, None)?;
    let p = Pending { profile: profile_id, id: Some(id), source: Source::parse(&r.source), staging, manifest };
    let v = install(&app, p).await;
    changed(&app);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ad_blockers_are_recognized() {
        let m = |name: &str| Manifest {
            name: name.into(),
            version: "1".into(),
            description: String::new(),
            manifest_version: 3,
            popup: None,
            icon: None,
            update_url: None,
            permissions: vec![],
            sites: vec![],
            other_permissions: vec![],
        };
        assert!(is_ad_blocker(&m("uBlock Origin Lite")));
        assert!(is_ad_blocker(&m("AdGuard AdBlocker")));
        assert!(!is_ad_blocker(&m("Dark Reader")));
    }

    #[test]
    fn source_round_trip() {
        for s in [Source::Chrome, Source::Edge, Source::Crx, Source::Folder] {
            assert_eq!(Source::parse(s.as_str()), s);
        }
    }
}
