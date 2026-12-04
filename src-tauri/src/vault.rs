//! The password vault in the app (D-020): IPC commands, autolock, clipboard, autofill on request and the
//! "Save password?" prompt. The crypto and storage live in `nova-vault`; this module only connects it.
//!
//! Rules kept here:
//! - Passwords travel to the UI only for "show" and the generator; copy and fill happen in Rust.
//! - A login is filled only into the active tab, only when the entry's site matches the tab's address, and the
//!   script re-checks the page origin before writing anything.
//! - Logins reported by pages carry the page address from WebView2; the UI never sees the password.
//! - Nothing secret is logged.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nova_engine::{PageSecret, ViewId};
use nova_tabs::TabId;
use nova_vault::{
    EntryInput, EntrySummary, ExposeSecret, GeneratorOptions, SecretString, Vault, VaultError, VaultImportStats,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use ts_rs::TS;
use uuid::Uuid;
use windows::Win32::Foundation::HWND;
use zeroize::Zeroizing;

use crate::core::AppCore;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::os;

pub const LOCKED_EVENT: &str = "vault://locked";
pub const SAVE_OFFER_EVENT: &str = "vault://save-offer";
/// How long a copied password stays on the clipboard.
pub const CLIPBOARD_SECONDS: u64 = 30;

/// The debug self-test shortens the clipboard timeout (`NOVA_CLIPBOARD_SECONDS`); release builds always use 30 s.
fn clipboard_seconds() -> u64 {
    #[cfg(debug_assertions)]
    if let Some(s) = std::env::var("NOVA_CLIPBOARD_SECONDS").ok().and_then(|v| v.parse().ok()) {
        return s;
    }
    CLIPBOARD_SECONDS
}

/// True when the user has been away for at least `minutes` (autolock).
pub fn idle_expired(idle_ms: u64, minutes: u32) -> bool {
    idle_ms >= minutes as u64 * 60_000
}
const OFFER_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_OFFERS: usize = 5;

impl From<VaultError> for AppError {
    fn from(e: VaultError) -> Self {
        use VaultError as V;
        match e {
            V::Locked => Self::new(ErrorCode::Locked, "The vault is locked."),
            V::Missing => Self::new(ErrorCode::Locked, "There is no vault yet."),
            V::Exists => Self::new(ErrorCode::Conflict, "A vault already exists."),
            V::WrongPassword => Self::new(ErrorCode::Denied, "Wrong master password."),
            V::BadRecoveryKey => Self::new(ErrorCode::Denied, "Wrong recovery key."),
            V::DecryptFailed => Self::new(ErrorCode::Denied, "Wrong password or damaged file."),
            V::TooSoon(s) => Self::new(ErrorCode::RateLimited, format!("Wait {s} s before trying again.")),
            V::Invalid { field, message } => Self::new(ErrorCode::Validation, message).with_field(field),
            V::NotFound => Self::new(ErrorCode::NotFound, "Login not found."),
            V::SiteMismatch => Self::new(ErrorCode::Blocked, "This login is not for this page."),
            V::Corrupt => {
                tracing::error!("vault data damaged");
                Self::new(ErrorCode::Storage, "The vault file is damaged.")
            }
            V::Storage(err) => {
                tracing::error!(error = %err, "vault storage error");
                Self::new(ErrorCode::Storage, "The vault could not be read or written.")
            }
            V::Crypto(msg) => AppError::internal("vault crypto", msg),
        }
    }
}

/// A login a page submitted, waiting for the user's answer. The password never leaves Rust.
struct PendingLogin {
    id: Uuid,
    tab: TabId,
    url: String,
    username: String,
    password: SecretString,
    /// Entry to update instead of adding (same site and username, different password); set when known.
    update: Option<Uuid>,
    at: Instant,
}

pub struct VaultState {
    pub vault: Vault,
    pending: Mutex<Vec<PendingLogin>>,
    /// The CSV file of the last import, so the user can delete it afterwards.
    last_csv: Mutex<Option<PathBuf>>,
    /// The backup file the user picked, waiting for its password.
    picked_backup: Mutex<Option<PathBuf>>,
}

impl VaultState {
    pub fn open(path: &std::path::Path) -> AppResult<Self> {
        Ok(Self::with(Vault::open(path)?))
    }

    pub fn with(vault: Vault) -> Self {
        Self { vault, pending: Mutex::new(vec![]), last_csv: Mutex::new(None), picked_backup: Mutex::new(None) }
    }

    fn pending(&self) -> MutexGuard<'_, Vec<PendingLogin>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Number of waiting save prompts (debug self-test).
    #[cfg(debug_assertions)]
    pub fn pending_len(&self) -> usize {
        self.pending().len()
    }

    /// Locks and forgets waiting save prompts (the user is away or asked to lock).
    pub fn lock_now(&self) {
        self.vault.lock();
        self.pending().clear();
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VaultStatus {
    pub exists: bool,
    pub unlocked: bool,
    /// Seconds before the next unlock attempt is allowed (after repeated wrong passwords).
    #[ts(type = "number")]
    pub wait_seconds: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SaveOffer {
    pub id: Uuid,
    pub site: String,
    pub username: String,
    /// True when it would change the password of a saved login.
    pub update: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VaultLocked {
    /// "idle" | "windows-lock" | "sleep" | "user"
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CsvImportReport {
    pub stats: VaultImportStats,
    pub file_name: String,
}

#[derive(Debug, Clone, Copy, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CopyField {
    Username,
    Password,
}

/// What a fill did on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FillResult {
    Filled,
    /// Only a username field was on the page (first step of a two-step login).
    UsernameOnly,
    NoFields,
}

fn secret(s: String) -> SecretString {
    SecretString::from(s)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| AppError::internal("join", e))?
}

/// Runs `f` on the main thread with the main window handle and waits without a time limit (dialogs are modal).
pub(crate) async fn on_main<R: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(HWND) -> R + Send + 'static,
) -> AppResult<R> {
    let window =
        app.get_webview_window("main").ok_or_else(|| AppError::new(ErrorCode::Internal, "main window missing"))?;
    let raw = window.hwnd().map_err(|e| AppError::internal("hwnd", e))?.0 as isize;
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f(HWND(raw as _)));
    })
    .map_err(|e| AppError::internal("run_on_main_thread", e))?;
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Internal, "main thread did not answer"))
}

fn emit_locked(app: &AppHandle, reason: &str) {
    let _ = app.emit_to("main", LOCKED_EVENT, VaultLocked { reason: reason.into() });
}

// ---- status, create, unlock ----

fn status_of(v: &Vault) -> AppResult<VaultStatus> {
    Ok(VaultStatus { exists: v.exists()?, unlocked: v.is_unlocked(), wait_seconds: v.wait_seconds()? })
}

#[tauri::command]
pub async fn vault_status(vs: State<'_, VaultState>) -> AppResult<VaultStatus> {
    status_of(&vs.vault)
}

/// Creates the vault and returns the recovery key. It is shown once and never stored in readable form.
#[tauri::command]
pub async fn vault_create(app: AppHandle, password: String) -> AppResult<String> {
    let password = secret(password);
    blocking(move || {
        let rk = app.state::<VaultState>().vault.create(&password)?;
        tracing::info!("vault created");
        Ok(rk.as_str().to_string())
    })
    .await
}

#[tauri::command]
pub async fn vault_unlock(app: AppHandle, password: String) -> AppResult<()> {
    let password = secret(password);
    blocking(move || {
        let r = app.state::<VaultState>().vault.unlock(&password);
        match &r {
            Ok(()) => tracing::info!("vault unlocked"),
            Err(VaultError::WrongPassword) => tracing::warn!("vault unlock: wrong password"),
            Err(_) => {}
        }
        Ok(r?)
    })
    .await
}

/// Sets a new master password with the recovery key (forgotten password).
#[tauri::command]
pub async fn vault_recover(app: AppHandle, recovery_key: String, new_password: String) -> AppResult<()> {
    let (rk, pw) = (secret(recovery_key), secret(new_password));
    blocking(move || {
        app.state::<VaultState>().vault.recover(&rk, &pw)?;
        tracing::info!("vault recovered with the recovery key");
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn vault_change_password(app: AppHandle, current: String, new_password: String) -> AppResult<()> {
    let (cur, pw) = (secret(current), secret(new_password));
    blocking(move || {
        app.state::<VaultState>().vault.change_password(&cur, &pw)?;
        tracing::info!("vault master password changed");
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn vault_lock(app: AppHandle, vs: State<'_, VaultState>) -> AppResult<()> {
    vs.lock_now();
    emit_locked(&app, "user");
    Ok(())
}

// ---- entries ----

#[tauri::command]
pub async fn vault_entries(vs: State<'_, VaultState>) -> AppResult<Vec<EntrySummary>> {
    Ok(vs.vault.entries()?)
}

#[tauri::command]
pub async fn vault_add(vs: State<'_, VaultState>, entry: EntryInput) -> AppResult<EntrySummary> {
    Ok(vs.vault.add(entry)?)
}

/// An empty password keeps the saved one.
#[tauri::command]
pub async fn vault_update(vs: State<'_, VaultState>, id: Uuid, entry: EntryInput) -> AppResult<EntrySummary> {
    Ok(vs.vault.update(&id, entry)?)
}

#[tauri::command]
pub async fn vault_delete(vs: State<'_, VaultState>, id: Uuid) -> AppResult<()> {
    Ok(vs.vault.delete(&id)?)
}

/// The password, for "show" in the passwords panel.
#[tauri::command]
pub async fn vault_reveal(vs: State<'_, VaultState>, id: Uuid) -> AppResult<String> {
    Ok(vs.vault.password(&id)?.expose_secret().to_string())
}

#[tauri::command]
pub async fn vault_notes(vs: State<'_, VaultState>, id: Uuid) -> AppResult<String> {
    Ok(vs.vault.notes(&id)?.expose_secret().to_string())
}

/// Copies the username or password to the clipboard (outside clipboard history). A password is cleared
/// after 30 s unless something else was copied meanwhile.
#[tauri::command]
pub async fn vault_copy(app: AppHandle, vs: State<'_, VaultState>, id: Uuid, field: CopyField) -> AppResult<()> {
    let text = Zeroizing::new(match field {
        CopyField::Password => vs.vault.password(&id)?.expose_secret().to_string(),
        CopyField::Username => {
            vs.vault.entries()?.into_iter().find(|e| e.id == id).ok_or(VaultError::NotFound)?.username
        }
    });
    copy_secret(&app, text, matches!(field, CopyField::Password)).await
}

/// Copies a generated password (same clipboard rules).
#[tauri::command]
pub async fn vault_copy_text(app: AppHandle, text: String) -> AppResult<()> {
    copy_secret(&app, Zeroizing::new(text), true).await
}

async fn copy_secret(app: &AppHandle, text: Zeroizing<String>, clear_later: bool) -> AppResult<()> {
    let seq = on_main(app, move |hwnd| os::clipboard_set_secret(hwnd, &text))
        .await?
        .map_err(|e| AppError::internal("clipboard", e))?;
    if clear_later {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(clipboard_seconds()));
            let _ = tauri::async_runtime::block_on(on_main(&app, move |hwnd| os::clipboard_clear_if(hwnd, seq)));
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn vault_generate(options: GeneratorOptions) -> AppResult<String> {
    Ok(nova_vault::generate(&options)?.as_str().to_string())
}

// ---- CSV import and backup ----

#[tauri::command]
pub async fn vault_import_csv(app: AppHandle) -> AppResult<Option<CsvImportReport>> {
    if !app.state::<VaultState>().vault.is_unlocked() {
        return Err(VaultError::Locked.into());
    }
    let filter = os::FileFilter { name: "Hasła (CSV)", pattern: "*.csv" };
    let picked = on_main(&app, move |h| os::pick_open_file(h, "Importuj hasła z pliku CSV", &filter))
        .await?
        .map_err(|e| AppError::internal("open dialog", e))?;
    let Some(path) = picked else { return Ok(None) };
    blocking(move || {
        let vs = app.state::<VaultState>();
        let meta =
            std::fs::metadata(&path).map_err(|_| AppError::new(ErrorCode::Storage, "The file cannot be read."))?;
        if meta.len() > 32 * 1024 * 1024 {
            return Err(AppError::new(ErrorCode::Validation, "The file is too large.").with_field("file"));
        }
        let bytes = Zeroizing::new(
            std::fs::read(&path).map_err(|_| AppError::new(ErrorCode::Storage, "The file cannot be read."))?,
        );
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| AppError::new(ErrorCode::Validation, "The file is not UTF-8 text.").with_field("file"))?;
        let (rows, invalid) = nova_vault::parse_csv(text)?;
        let stats = vs.vault.import(rows, invalid)?;
        tracing::info!(
            added = stats.added,
            duplicates = stats.duplicates,
            invalid = stats.invalid,
            "passwords imported from CSV"
        );
        let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        *vs.last_csv.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
        Ok(Some(CsvImportReport { stats, file_name }))
    })
    .await
}

/// Permanently deletes the CSV file of the last import (it holds passwords in plain text).
#[tauri::command]
pub async fn vault_delete_csv(vs: State<'_, VaultState>) -> AppResult<()> {
    let path = vs.last_csv.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(path) = path else { return Err(AppError::new(ErrorCode::NotFound, "No imported file to delete.")) };
    std::fs::remove_file(&path).map_err(|e| {
        tracing::warn!(error = %e, "deleting the imported CSV failed");
        AppError::new(ErrorCode::Storage, "The file could not be deleted.")
    })?;
    tracing::info!("imported CSV file deleted");
    Ok(())
}

/// Writes an encrypted backup of all logins, protected by its own password. Returns the file name.
#[tauri::command]
pub async fn vault_export_backup(app: AppHandle, password: String) -> AppResult<Option<String>> {
    let password = secret(password);
    let vs = app.state::<VaultState>();
    if !vs.vault.is_unlocked() {
        return Err(VaultError::Locked.into());
    }
    if password.expose_secret().chars().count() < 8 {
        return Err(AppError::new(ErrorCode::Validation, "at least 8 characters").with_field("password"));
    }
    let filter = os::FileFilter { name: "Kopia sejfu NOVA", pattern: "*.novavault" };
    let picked = on_main(&app, move |h| {
        os::pick_save_file(h, "Zapisz kopię zapasową haseł", &filter, "hasla-nova.novavault", "novavault")
    })
    .await?
    .map_err(|e| AppError::internal("save dialog", e))?;
    let Some(path) = picked else { return Ok(None) };
    blocking(move || {
        let bytes = app.state::<VaultState>().vault.export_backup(&password)?;
        std::fs::write(&path, bytes).map_err(|e| {
            tracing::warn!(error = %e, "writing the backup failed");
            AppError::new(ErrorCode::Storage, "The backup could not be written.")
        })?;
        tracing::info!("vault backup written");
        Ok(Some(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()))
    })
    .await
}

/// Step 1 of restoring a backup: pick the file. Returns its name.
#[tauri::command]
pub async fn vault_pick_backup(app: AppHandle) -> AppResult<Option<String>> {
    let filter = os::FileFilter { name: "Kopia sejfu NOVA", pattern: "*.novavault" };
    let picked = on_main(&app, move |h| os::pick_open_file(h, "Przywróć hasła z kopii", &filter))
        .await?
        .map_err(|e| AppError::internal("open dialog", e))?;
    let name = picked.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    *app.state::<VaultState>().picked_backup.lock().unwrap_or_else(|e| e.into_inner()) = picked;
    Ok(name)
}

/// Step 2: decrypt the picked backup with its password and add its logins (duplicates skipped).
#[tauri::command]
pub async fn vault_import_backup(app: AppHandle, password: String) -> AppResult<VaultImportStats> {
    let password = secret(password);
    blocking(move || {
        let vs = app.state::<VaultState>();
        let path = vs.picked_backup.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let path = path.ok_or_else(|| AppError::new(ErrorCode::NotFound, "Pick a backup file first."))?;
        let meta =
            std::fs::metadata(&path).map_err(|_| AppError::new(ErrorCode::Storage, "The file cannot be read."))?;
        if meta.len() > 64 * 1024 * 1024 {
            return Err(AppError::new(ErrorCode::Validation, "The file is too large.").with_field("file"));
        }
        let bytes = std::fs::read(&path).map_err(|_| AppError::new(ErrorCode::Storage, "The file cannot be read."))?;
        let stats = vs.vault.import_backup(&bytes, &password)?;
        vs.picked_backup.lock().unwrap_or_else(|e| e.into_inner()).take();
        tracing::info!(added = stats.added, duplicates = stats.duplicates, "vault backup restored");
        Ok(stats)
    })
    .await
}

// ---- autofill on request ----

/// The active tab's address and live view.
fn active_page(core: &AppCore) -> Option<(TabId, ViewId, String)> {
    let b = core.browser();
    let t = b.strip.active_tab()?;
    Some((t.id, t.view?, t.url.clone()))
}

/// Logins for the active tab's site (the key icon / Ctrl+Shift+L list).
#[tauri::command]
pub async fn vault_matches(core: State<'_, AppCore>, vs: State<'_, VaultState>) -> AppResult<Vec<EntrySummary>> {
    let url = core.browser().strip.active_tab().map(|t| t.url.clone()).unwrap_or_default();
    Ok(vs.vault.matches(&url)?)
}

/// The fill script. Values are JSON string literals; it writes nothing unless the page origin is still
/// the one Rust checked.
pub fn fill_script(origin: &str, username: &str, password: &str) -> Zeroizing<String> {
    let q = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into());
    Zeroizing::new(format!(
        r#"(() => {{
  if (location.origin !== {origin}) return 'origin';
  const U = {user}, P = {pass};
  const shown = (e) => e && !e.disabled && !e.readOnly && e.getClientRects().length > 0;
  const a = document.activeElement;
  const pws = [...document.querySelectorAll('input[type=password]')].filter(shown);
  const p = a && a.type === 'password' && shown(a) ? a : (pws.find((e) => !e.value) || pws[0] || null);
  let u = null;
  for (const e of (p ? (p.form || document) : document).querySelectorAll('input')) {{
    if (e === p) break;
    if (/^(text|email|tel|)$/.test(e.type) && shown(e)) u = e;
  }}
  if (!p && !u) return 'none';
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  const put = (e, v) => {{
    setter.call(e, v);
    e.dispatchEvent(new Event('input', {{ bubbles: true }}));
    e.dispatchEvent(new Event('change', {{ bubbles: true }}));
  }};
  if (u && U) put(u, U);
  if (p) put(p, P);
  (p || u).focus();
  return p ? 'filled' : 'username';
}})()"#,
        origin = q(origin),
        user = q(username),
        pass = q(password),
    ))
}

/// Fills a login into the active tab after the site check.
#[tauri::command]
pub async fn vault_fill(app: AppHandle, id: Uuid) -> AppResult<FillResult> {
    let core = app.state::<AppCore>();
    let (_, view, url) = active_page(&core).ok_or_else(|| AppError::new(ErrorCode::NotFound, "No page to fill."))?;
    let (username, password) = app.state::<VaultState>().vault.fill(&id, &url)?;
    let origin = url::Url::parse(&url).map(|u| u.origin().ascii_serialization()).unwrap_or_default();
    let script = fill_script(&origin, &username, password.expose_secret());
    drop(password);
    let (tx, rx) = std::sync::mpsc::channel();
    crate::bridge::call(&app, move |h| {
        let tx2 = tx.clone();
        if let Err(e) = h.execute_script(view, &script, move |r| {
            let _ = tx2.send(r.map_err(|e| e.to_string()));
        }) {
            let _ = tx.send(Err(e.to_string()));
        }
    })
    .await?;
    let r = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5)))
        .await
        .map_err(|e| AppError::internal("join", e))?
        .map_err(|_| AppError::new(ErrorCode::Engine, "The page did not answer."))?;
    let json = r.map_err(|e| {
        tracing::warn!(error = %e, "fill script failed");
        AppError::new(ErrorCode::Engine, "The login could not be filled.")
    })?;
    match json.trim_matches('"') {
        "filled" => Ok(FillResult::Filled),
        "username" => Ok(FillResult::UsernameOnly),
        "none" => Ok(FillResult::NoFields),
        "origin" => Err(AppError::new(ErrorCode::Blocked, "The page changed before filling.")),
        _ => Err(AppError::new(ErrorCode::Engine, "The login could not be filled.")),
    }
}

// ---- "Save password?" ----

/// Engine event (main thread): a page in tab `view` submitted a login.
pub fn on_login_submitted(app: &AppHandle, view: ViewId, url: &str, username: String, password: PageSecret) {
    let Some(tab) = app.state::<AppCore>().browser().strip.tab_for_view(view).map(|t| t.id) else { return };
    let is_web = url::Url::parse(url).map(|u| matches!(u.scheme(), "http" | "https")).unwrap_or(false);
    if !is_web {
        return;
    }
    let vs = app.state::<VaultState>();
    let update = match vs.vault.existing_login(url, &username, password.expose()) {
        Ok(Some((_, true))) => return, // already saved
        Ok(Some((id, false))) => Some(id),
        Ok(None) | Err(_) => None, // locked: decided when the user answers
    };
    let offer = SaveOffer {
        id: Uuid::new_v4(),
        site: nova_vault::site_label(url),
        username: username.clone(),
        update: update.is_some(),
    };
    {
        let mut p = vs.pending();
        p.retain(|x| x.tab != tab && x.at.elapsed() < OFFER_TTL);
        if p.len() >= MAX_OFFERS {
            p.remove(0);
        }
        p.push(PendingLogin {
            id: offer.id,
            tab,
            url: url.to_string(),
            username,
            password: secret(password.expose().to_string()),
            update,
            at: Instant::now(),
        });
    }
    tracing::info!(site = %offer.site, update = offer.update, "offering to save a login");
    let _ = app.emit_to("main", SAVE_OFFER_EVENT, offer);
}

/// The user's answer to a save prompt. Saving needs an unlocked vault (the UI unlocks first, then retries).
#[tauri::command]
pub async fn vault_save_offer(vs: State<'_, VaultState>, id: Uuid, save: bool) -> AppResult<Option<EntrySummary>> {
    if !save {
        vs.pending().retain(|x| x.id != id);
        return Ok(None);
    }
    if !vs.vault.is_unlocked() {
        return Err(VaultError::Locked.into());
    }
    let item = {
        let mut p = vs.pending();
        p.retain(|x| x.at.elapsed() < OFFER_TTL);
        let i = p
            .iter()
            .position(|x| x.id == id)
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "This prompt has expired."))?;
        p.remove(i)
    };
    // Decide add vs update now that the vault is open (the prompt may have come while it was locked).
    let existing = vs.vault.existing_login(&item.url, &item.username, item.password.expose_secret())?;
    let saved = match (existing, item.update) {
        (Some((eid, true)), _) => vs.vault.entries()?.into_iter().find(|e| e.id == eid),
        (Some((eid, false)), _) | (None, Some(eid)) => Some(vs.vault.set_password(&eid, &item.password)?),
        (None, None) => Some(vs.vault.add(EntryInput {
            title: String::new(),
            url: item.url.clone(),
            username: item.username.clone(),
            password: item.password.expose_secret().to_string(),
            notes: String::new(),
        })?),
    };
    tracing::info!("login saved from prompt");
    Ok(saved)
}

// ---- autolock ----

/// Starts autolock: after `vault.autolockMinutes` without input, and when Windows locks or sleeps.
pub fn start_autolock(app: &AppHandle) {
    let a = app.clone();
    if let Some(w) = app.get_webview_window("main") {
        let r = w.hwnd().map_err(|e| e.to_string()).and_then(|h| {
            os::watch_session(h, move |reason| {
                let vs = a.state::<VaultState>();
                if vs.vault.is_unlocked() {
                    vs.lock_now();
                    tracing::info!(reason, "vault locked");
                    emit_locked(&a, reason);
                }
            })
            .map_err(|e| e.to_string())
        });
        if let Err(e) = r {
            tracing::error!(error = %e, "vault: Windows lock/sleep notifications unavailable");
        }
    }
    let a = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let vs = a.state::<VaultState>();
        vs.pending().retain(|x| x.at.elapsed() < OFFER_TTL);
        if !vs.vault.is_unlocked() {
            continue;
        }
        let minutes = a.state::<AppCore>().settings().vault.autolock_minutes;
        if idle_expired(os::idle_ms(), minutes) {
            vs.lock_now();
            tracing::info!(reason = "idle", "vault locked");
            emit_locked(&a, "idle");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_script_quotes_values_and_checks_origin_first() {
        let s = fill_script("https://a.example", "jan\"</script>", "p'\"\\\n`${x}");
        assert!(s.starts_with("(() => {\n  if (location.origin !== \"https://a.example\") return 'origin';"));
        assert!(s.contains(r#"const U = "jan\"</script>", P = "p'\"\\\n`${x}";"#));
    }

    #[test]
    fn autolock_threshold() {
        assert!(!idle_expired(14 * 60_000 + 59_999, 15));
        assert!(idle_expired(15 * 60_000, 15));
        assert!(idle_expired(60_000, 1));
    }

    #[test]
    fn vault_errors_map_to_stable_codes_without_secrets() {
        let e: AppError = VaultError::TooSoon(8).into();
        assert_eq!(e.code, ErrorCode::RateLimited);
        let e: AppError = VaultError::WrongPassword.into();
        assert_eq!(e.code, ErrorCode::Denied);
        let e: AppError = VaultError::Locked.into();
        assert_eq!(e.code, ErrorCode::Locked);
        let e: AppError = VaultError::Invalid { field: "url", message: "not a web address".into() }.into();
        assert_eq!((e.code, e.field.as_deref()), (ErrorCode::Validation, Some("url")));
    }

    #[test]
    fn save_offer_flow_in_memory() {
        let vs = VaultState::with(Vault::open_in_memory_for_tests().unwrap());
        vs.vault.create(&secret("correct horse".into())).unwrap();
        vs.pending().push(PendingLogin {
            id: Uuid::nil(),
            tab: 1,
            url: "https://login.example.com/".into(),
            username: "jan".into(),
            password: secret("pw1".into()),
            update: None,
            at: Instant::now(),
        });
        vs.lock_now();
        assert!(vs.pending().is_empty(), "locking forgets waiting prompts");
    }
}
