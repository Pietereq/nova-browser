//! The password vault (Stage 7, D-020, SECURITY.md §3). One vault for the whole app in `vault.db`.
//!
//! On disk: Argon2id parameters and salt, the vault key wrapped by the master-password key and by the recovery
//! key, and one AES-256-GCM blob per entry (title, site, username, password and notes are all inside it).
//! Only entry ids and their created/updated times are stored in the clear.
//!
//! In memory: while unlocked, the vault key and the decrypted entries, zeroized when the vault locks or is
//! dropped. Plain passwords leave this crate only through [`Vault::password`] and [`Vault::fill`], as
//! [`SecretString`].

mod crypto;
mod csv_import;
mod generator;
mod site;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use nova_storage::{rusqlite::params, rusqlite::OptionalExtension, Database};
pub use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub use crypto::KdfParams;
pub use csv_import::parse_csv;
pub use generator::{generate, GeneratorOptions};
pub use site::{fills, site_label};

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error(transparent)]
    Storage(#[from] nova_storage::StorageError),
    #[error("the vault is locked")]
    Locked,
    #[error("no vault yet")]
    Missing,
    #[error("a vault already exists")]
    Exists,
    #[error("wrong master password")]
    WrongPassword,
    #[error("wrong recovery key")]
    BadRecoveryKey,
    /// Too many failed attempts: wait before the next one.
    #[error("wait {0} s before trying again")]
    TooSoon(u64),
    #[error("invalid value for `{field}`: {message}")]
    Invalid { field: &'static str, message: String },
    #[error("entry not found")]
    NotFound,
    /// The saved site does not match the page (autofill refused).
    #[error("this login is not for this page")]
    SiteMismatch,
    #[error("decryption failed")]
    DecryptFailed,
    #[error("the vault file is damaged")]
    Corrupt,
    #[error("crypto error: {0}")]
    Crypto(String),
}

impl From<nova_storage::rusqlite::Error> for VaultError {
    fn from(e: nova_storage::rusqlite::Error) -> Self {
        Self::Storage(e.into())
    }
}

pub type Result<T> = std::result::Result<T, VaultError>;

pub const VAULT_MIGRATIONS: &[&str] = &[include_str!("../migrations/vault_0001_initial.sql")];

pub const MIN_PASSWORD_CHARS: usize = 8;
const MAX_FIELD_CHARS: usize = 4096;
/// After this many wrong attempts in a row, each further attempt waits (2, 4, 8, ... up to 60 s).
const FREE_ATTEMPTS: u32 = 3;
const MAX_DELAY_S: u64 = 60;

const AAD_KEY: &[u8] = b"nova-vault/key/v1";
const AAD_RECOVERY: &[u8] = b"nova-vault/recovery/v1";
const BACKUP_MAGIC: &[u8; 8] = b"NOVAVLT1";

/// What the UI sends to add or change an entry. Zeroized when dropped.
#[derive(Clone, Default, Deserialize, Serialize, Zeroize, ZeroizeOnDrop, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EntryInput {
    pub title: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub notes: String,
}

impl std::fmt::Debug for EntryInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EntryInput").field("url", &self.url).field("password", &"[REDACTED]").finish()
    }
}

/// An entry as listed in the UI: everything except the password and notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EntrySummary {
    pub id: Uuid,
    pub title: String,
    pub url: String,
    /// Host shown in lists ("example.com").
    pub site: String,
    pub username: String,
    pub has_notes: bool,
    #[ts(type = "number")]
    pub created_at: i64,
    #[ts(type = "number")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VaultImportStats {
    pub added: u32,
    /// Same site, username and password already in the vault.
    pub duplicates: u32,
    /// Rows without a web address or password.
    pub invalid: u32,
}

struct Entry {
    id: Uuid,
    data: EntryInput,
    created_at: i64,
    updated_at: i64,
}

impl Entry {
    fn summary(&self) -> EntrySummary {
        EntrySummary {
            id: self.id,
            title: self.data.title.clone(),
            url: self.data.url.clone(),
            site: site_label(&self.data.url),
            username: self.data.username.clone(),
            has_notes: !self.data.notes.is_empty(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

struct Unlocked {
    key: crypto::Key32,
    entries: Vec<Entry>,
}

pub struct Vault {
    db: Database,
    state: Mutex<Option<Unlocked>>,
    kdf: KdfParams,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn entry_aad(id: &Uuid) -> Vec<u8> {
    format!("nova-vault/entry/v1/{id}").into_bytes()
}

fn invalid(field: &'static str, message: &str) -> VaultError {
    VaultError::Invalid { field, message: message.to_string() }
}

fn check_master(pw: &SecretString) -> Result<()> {
    let n = pw.expose_secret().chars().count();
    if n < MIN_PASSWORD_CHARS {
        return Err(invalid("password", "at least 8 characters"));
    }
    if n > MAX_FIELD_CHARS {
        return Err(invalid("password", "too long"));
    }
    Ok(())
}

/// Cleans an entry: trims, adds `https://` to a bare host, requires a web address and a password.
fn normalize(mut e: EntryInput) -> Result<EntryInput> {
    e.title = e.title.trim().chars().filter(|c| !c.is_control()).take(200).collect();
    e.username = e.username.trim().chars().filter(|c| !c.is_control()).take(500).collect();
    let url = e.url.trim();
    let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    let parsed = url::Url::parse(&url).map_err(|_| invalid("url", "not a web address"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(invalid("url", "only http and https sites"));
    }
    e.url = parsed.to_string();
    if e.password.is_empty() {
        return Err(invalid("password", "empty"));
    }
    if e.password.chars().count() > MAX_FIELD_CHARS || e.notes.chars().count() > 10 * MAX_FIELD_CHARS {
        return Err(invalid("password", "too long"));
    }
    if e.title.is_empty() {
        e.title = site_label(&e.url);
    }
    Ok(e)
}

struct Meta {
    kdf: KdfParams,
    salt: Vec<u8>,
    wrapped: Vec<u8>,
    recovery: Vec<u8>,
    failed: u32,
    last_failed: i64,
}

impl Vault {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self { db: Database::open(path, VAULT_MIGRATIONS)?, state: Mutex::new(None), kdf: KdfParams::DEFAULT })
    }

    /// In-memory vault with a fast KDF, for tests.
    pub fn open_in_memory_for_tests() -> Result<Self> {
        Ok(Self { db: Database::open_in_memory(VAULT_MIGRATIONS)?, state: Mutex::new(None), kdf: KdfParams::TEST })
    }

    fn state(&self) -> MutexGuard<'_, Option<Unlocked>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn meta(&self) -> Result<Option<Meta>> {
        Ok(self
            .db
            .conn()
            .query_row(
                "SELECT kdf_m, kdf_t, kdf_p, salt, wrapped_key, recovery_wrapped_key, failed_attempts, last_failed_at
                 FROM vault_meta WHERE id = 1",
                [],
                |r| {
                    Ok(Meta {
                        kdf: KdfParams { m_kib: r.get(0)?, t: r.get(1)?, p: r.get(2)? },
                        salt: r.get(3)?,
                        wrapped: r.get(4)?,
                        recovery: r.get(5)?,
                        failed: r.get(6)?,
                        last_failed: r.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn exists(&self) -> Result<bool> {
        Ok(self.meta()?.is_some())
    }

    pub fn is_unlocked(&self) -> bool {
        self.state().is_some()
    }

    /// Creates the vault and unlocks it. Returns the recovery key text, to be shown once.
    pub fn create(&self, password: &SecretString) -> Result<Zeroizing<String>> {
        check_master(password)?;
        if self.exists()? {
            return Err(VaultError::Exists);
        }
        let vk = crypto::random_key();
        let salt = crypto::random::<{ crypto::SALT_LEN }>();
        let kek = crypto::derive_kek(password.expose_secret().as_bytes(), &salt, self.kdf)?;
        let rk = crypto::random_key();
        self.db.conn().execute(
            "INSERT INTO vault_meta (id, kdf_m, kdf_t, kdf_p, salt, wrapped_key, recovery_wrapped_key, created_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                self.kdf.m_kib,
                self.kdf.t,
                self.kdf.p,
                salt.to_vec(),
                crypto::seal(&kek, AAD_KEY, vk.as_ref()),
                crypto::seal(&rk, AAD_RECOVERY, vk.as_ref()),
                now_ms()
            ],
        )?;
        *self.state() = Some(Unlocked { key: vk, entries: vec![] });
        Ok(crypto::recovery_to_string(&rk))
    }

    /// Seconds to wait before the next attempt (0 = may try now).
    pub fn wait_seconds(&self) -> Result<u64> {
        let m = self.meta()?.ok_or(VaultError::Missing)?;
        Ok(Self::wait(&m, now_ms()))
    }

    fn wait(m: &Meta, now: i64) -> u64 {
        if m.failed < FREE_ATTEMPTS {
            return 0;
        }
        let delay = (1u64 << (m.failed - FREE_ATTEMPTS + 1).min(16)).min(MAX_DELAY_S) as i64 * 1000;
        let left = m.last_failed + delay - now;
        if left > 0 {
            (left as u64).div_ceil(1000)
        } else {
            0
        }
    }

    fn record_attempt(&self, ok: bool) -> Result<()> {
        if ok {
            self.db.conn().execute("UPDATE vault_meta SET failed_attempts = 0 WHERE id = 1", [])?;
        } else {
            self.db.conn().execute(
                "UPDATE vault_meta SET failed_attempts = failed_attempts + 1, last_failed_at = ?1 WHERE id = 1",
                [now_ms()],
            )?;
        }
        Ok(())
    }

    fn load_entries(&self, key: &[u8; 32]) -> Result<Vec<Entry>> {
        let conn = self.db.conn();
        let mut stmt =
            conn.prepare("SELECT id, blob, created_at, updated_at FROM vault_entries ORDER BY created_at")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut out = vec![];
        for (id, blob, created_at, updated_at) in rows {
            let id = Uuid::parse_str(&id).map_err(|_| VaultError::Corrupt)?;
            let plain = crypto::open(key, &entry_aad(&id), &blob).map_err(|_| VaultError::Corrupt)?;
            let data: EntryInput = serde_json::from_slice(&plain).map_err(|_| VaultError::Corrupt)?;
            out.push(Entry { id, data, created_at, updated_at });
        }
        Ok(out)
    }

    /// Unlocks with the master password. Wrong attempts are counted and slowed down, also across restarts.
    pub fn unlock(&self, password: &SecretString) -> Result<()> {
        let m = self.meta()?.ok_or(VaultError::Missing)?;
        let wait = Self::wait(&m, now_ms());
        if wait > 0 {
            return Err(VaultError::TooSoon(wait));
        }
        let kek = crypto::derive_kek(password.expose_secret().as_bytes(), &m.salt, m.kdf)?;
        let vk = match crypto::open(&kek, AAD_KEY, &m.wrapped) {
            Ok(v) => v,
            Err(VaultError::DecryptFailed) => {
                self.record_attempt(false)?;
                return Err(VaultError::WrongPassword);
            }
            Err(e) => return Err(e),
        };
        self.record_attempt(true)?;
        let key: crypto::Key32 = Zeroizing::new(vk.as_slice().try_into().map_err(|_| VaultError::Corrupt)?);
        let entries = self.load_entries(&key)?;
        *self.state() = Some(Unlocked { key, entries });
        Ok(())
    }

    /// Sets a new master password with the recovery key (forgotten password) and unlocks.
    pub fn recover(&self, recovery_key: &SecretString, new_password: &SecretString) -> Result<()> {
        check_master(new_password)?;
        let m = self.meta()?.ok_or(VaultError::Missing)?;
        let wait = Self::wait(&m, now_ms());
        if wait > 0 {
            return Err(VaultError::TooSoon(wait));
        }
        let rk = crypto::recovery_from_str(recovery_key.expose_secret())?;
        let vk = match crypto::open(&rk, AAD_RECOVERY, &m.recovery) {
            Ok(v) => v,
            Err(_) => {
                self.record_attempt(false)?;
                return Err(VaultError::BadRecoveryKey);
            }
        };
        self.record_attempt(true)?;
        let key: crypto::Key32 = Zeroizing::new(vk.as_slice().try_into().map_err(|_| VaultError::Corrupt)?);
        self.rewrap(&key, new_password)?;
        let entries = self.load_entries(&key)?;
        *self.state() = Some(Unlocked { key, entries });
        Ok(())
    }

    fn rewrap(&self, key: &[u8; 32], password: &SecretString) -> Result<()> {
        let salt = crypto::random::<{ crypto::SALT_LEN }>();
        let kek = crypto::derive_kek(password.expose_secret().as_bytes(), &salt, self.kdf)?;
        self.db.conn().execute(
            "UPDATE vault_meta SET kdf_m = ?1, kdf_t = ?2, kdf_p = ?3, salt = ?4, wrapped_key = ?5 WHERE id = 1",
            params![self.kdf.m_kib, self.kdf.t, self.kdf.p, salt.to_vec(), crypto::seal(&kek, AAD_KEY, key)],
        )?;
        Ok(())
    }

    /// Changes the master password (the current one is checked first). Entries are not re-encrypted.
    pub fn change_password(&self, current: &SecretString, new: &SecretString) -> Result<()> {
        check_master(new)?;
        self.unlock(current)?;
        let st = self.state();
        let key = &st.as_ref().ok_or(VaultError::Locked)?.key;
        self.rewrap(key, new)
    }

    /// Forgets the vault key and every decrypted entry (zeroized on drop).
    pub fn lock(&self) {
        *self.state() = None;
    }

    fn with<T>(&self, f: impl FnOnce(&mut Unlocked) -> Result<T>) -> Result<T> {
        let mut st = self.state();
        f(st.as_mut().ok_or(VaultError::Locked)?)
    }

    pub fn entries(&self) -> Result<Vec<EntrySummary>> {
        self.with(|u| {
            let mut v: Vec<_> = u.entries.iter().map(Entry::summary).collect();
            v.sort_by_key(|e| (e.site.to_lowercase(), e.username.to_lowercase()));
            Ok(v)
        })
    }

    fn store(&self, key: &[u8; 32], e: &Entry) -> Result<()> {
        let json = Zeroizing::new(serde_json::to_vec(&e.data).map_err(|_| VaultError::Corrupt)?);
        self.db.conn().execute(
            "INSERT INTO vault_entries (id, blob, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET blob = excluded.blob, updated_at = excluded.updated_at",
            params![e.id.to_string(), crypto::seal(key, &entry_aad(&e.id), &json), e.created_at, e.updated_at],
        )?;
        Ok(())
    }

    pub fn add(&self, input: EntryInput) -> Result<EntrySummary> {
        let data = normalize(input)?;
        self.with(|u| {
            let now = now_ms();
            let e = Entry { id: Uuid::new_v4(), data, created_at: now, updated_at: now };
            self.store(&u.key, &e)?;
            let s = e.summary();
            u.entries.push(e);
            Ok(s)
        })
    }

    /// Replaces an entry. An empty password keeps the current one (the UI never holds it unless revealed).
    pub fn update(&self, id: &Uuid, mut input: EntryInput) -> Result<EntrySummary> {
        self.with(|u| {
            let i = u.entries.iter().position(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            if input.password.is_empty() {
                input.password = u.entries[i].data.password.clone();
            }
            let data = normalize(input)?;
            let e = Entry { id: *id, data, created_at: u.entries[i].created_at, updated_at: now_ms() };
            self.store(&u.key, &e)?;
            let s = e.summary();
            u.entries[i] = e;
            Ok(s)
        })
    }

    pub fn delete(&self, id: &Uuid) -> Result<()> {
        self.with(|u| {
            let i = u.entries.iter().position(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            self.db.conn().execute("DELETE FROM vault_entries WHERE id = ?1", [id.to_string()])?;
            u.entries.remove(i);
            Ok(())
        })
    }

    /// The password of an entry, for "show" and "copy".
    pub fn password(&self, id: &Uuid) -> Result<SecretString> {
        self.with(|u| {
            let e = u.entries.iter().find(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            Ok(SecretString::from(e.data.password.clone()))
        })
    }

    pub fn notes(&self, id: &Uuid) -> Result<SecretString> {
        self.with(|u| {
            let e = u.entries.iter().find(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            Ok(SecretString::from(e.data.notes.clone()))
        })
    }

    /// Logins whose site may be filled on `page_url`.
    pub fn matches(&self, page_url: &str) -> Result<Vec<EntrySummary>> {
        self.with(|u| Ok(u.entries.iter().filter(|e| fills(&e.data.url, page_url)).map(Entry::summary).collect()))
    }

    /// Username and password to fill on `page_url`; refused unless the entry's site matches the page.
    pub fn fill(&self, id: &Uuid, page_url: &str) -> Result<(String, SecretString)> {
        self.with(|u| {
            let e = u.entries.iter().find(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            if !fills(&e.data.url, page_url) {
                return Err(VaultError::SiteMismatch);
            }
            Ok((e.data.username.clone(), SecretString::from(e.data.password.clone())))
        })
    }

    /// For the save prompt: an entry for this page and username, and whether its password is the same.
    pub fn existing_login(&self, page_url: &str, username: &str, password: &str) -> Result<Option<(Uuid, bool)>> {
        self.with(|u| {
            Ok(u.entries
                .iter()
                .filter(|e| fills(&e.data.url, page_url) && e.data.username == username)
                .map(|e| (e.id, e.data.password == password))
                .max_by_key(|(_, same)| *same))
        })
    }

    /// Changes only the password of an entry (the save prompt's "update").
    pub fn set_password(&self, id: &Uuid, password: &SecretString) -> Result<EntrySummary> {
        let current = self.with(|u| {
            let e = u.entries.iter().find(|e| e.id == *id).ok_or(VaultError::NotFound)?;
            Ok(e.data.clone())
        })?;
        let mut next = current.clone();
        next.password = password.expose_secret().to_string();
        self.update(id, next)
    }

    /// Adds entries (CSV or backup); exact duplicates (site, username, password) are skipped.
    pub fn import(&self, rows: Vec<EntryInput>, invalid_rows: u32) -> Result<VaultImportStats> {
        let mut stats = VaultImportStats { invalid: invalid_rows, ..Default::default() };
        self.with(|u| {
            for r in rows {
                let Ok(data) = normalize(r) else {
                    stats.invalid += 1;
                    continue;
                };
                let dup = u.entries.iter().any(|e| {
                    site_label(&e.data.url) == site_label(&data.url)
                        && e.data.username == data.username
                        && e.data.password == data.password
                });
                if dup {
                    stats.duplicates += 1;
                    continue;
                }
                let now = now_ms();
                let e = Entry { id: Uuid::new_v4(), data, created_at: now, updated_at: now };
                self.store(&u.key, &e)?;
                u.entries.push(e);
                stats.added += 1;
            }
            Ok(stats)
        })
    }

    /// Encrypted backup of every entry: `NOVAVLT1`, Argon2id params and salt, then one AES-256-GCM blob,
    /// protected by `password` (the master password or a separate one).
    pub fn export_backup(&self, password: &SecretString) -> Result<Vec<u8>> {
        check_master(password)?;
        let rows: Zeroizing<Vec<u8>> = self.with(|u| {
            let all: Vec<&EntryInput> = u.entries.iter().map(|e| &e.data).collect();
            Ok(Zeroizing::new(serde_json::to_vec(&all).map_err(|_| VaultError::Corrupt)?))
        })?;
        let salt = crypto::random::<{ crypto::SALT_LEN }>();
        let kek = crypto::derive_kek(password.expose_secret().as_bytes(), &salt, self.kdf)?;
        let mut out = BACKUP_MAGIC.to_vec();
        for v in [self.kdf.m_kib, self.kdf.t, self.kdf.p] {
            out.extend(v.to_le_bytes());
        }
        out.extend(salt);
        let header = out.clone();
        out.extend(crypto::seal(&kek, &header, &rows));
        Ok(out)
    }

    /// Reads a backup made by [`export_backup`] and adds its entries (duplicates skipped).
    pub fn import_backup(&self, bytes: &[u8], password: &SecretString) -> Result<VaultImportStats> {
        if !self.is_unlocked() {
            return Err(VaultError::Locked);
        }
        let head = 8 + 12 + crypto::SALT_LEN;
        if bytes.len() < head || &bytes[..8] != BACKUP_MAGIC {
            return Err(VaultError::Corrupt);
        }
        let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap_or_default());
        let kdf = KdfParams { m_kib: u32_at(8), t: u32_at(12), p: u32_at(16) };
        if kdf.m_kib > 4 * 1024 * 1024 || kdf.t > 64 || kdf.p > 64 {
            return Err(VaultError::Corrupt); // refuse absurd costs from a crafted file
        }
        let kek = crypto::derive_kek(password.expose_secret().as_bytes(), &bytes[20..head], kdf)?;
        let plain = crypto::open(&kek, &bytes[..head], &bytes[head..]).map_err(|e| match e {
            VaultError::DecryptFailed => VaultError::WrongPassword,
            e => e,
        })?;
        let rows: Vec<EntryInput> = serde_json::from_slice(&plain).map_err(|_| VaultError::Corrupt)?;
        self.import(rows, 0)
    }
}

#[cfg(test)]
mod tests;
