use super::*;

fn pw(s: &str) -> SecretString {
    SecretString::from(s.to_string())
}

fn entry(url: &str, user: &str, pass: &str) -> EntryInput {
    EntryInput {
        title: String::new(),
        url: url.into(),
        username: user.into(),
        password: pass.into(),
        notes: String::new(),
    }
}

fn new_vault() -> (Vault, Zeroizing<String>) {
    let v = Vault::open_in_memory_for_tests().unwrap();
    let rk = v.create(&pw("correct horse")).unwrap();
    (v, rk)
}

#[test]
fn create_lock_unlock_wrong_password() {
    let v = Vault::open_in_memory_for_tests().unwrap();
    assert!(!v.exists().unwrap());
    assert!(matches!(v.unlock(&pw("whatever1")), Err(VaultError::Missing)));
    assert!(matches!(v.create(&pw("short")), Err(VaultError::Invalid { .. })), "master password ≥ 8 characters");
    v.create(&pw("correct horse")).unwrap();
    assert!(v.is_unlocked(), "a new vault starts unlocked");
    assert!(matches!(v.create(&pw("correct horse")), Err(VaultError::Exists)));
    v.add(entry("example.com", "jan", "hunter2")).unwrap();
    v.lock();
    assert!(!v.is_unlocked());
    assert!(matches!(v.entries(), Err(VaultError::Locked)));
    assert!(matches!(v.password(&Uuid::new_v4()), Err(VaultError::Locked)));
    assert!(matches!(v.unlock(&pw("wrong horse")), Err(VaultError::WrongPassword)));
    v.unlock(&pw("correct horse")).unwrap();
    let e = &v.entries().unwrap()[0];
    assert_eq!((e.site.as_str(), e.username.as_str(), e.url.as_str()), ("example.com", "jan", "https://example.com/"));
    assert_eq!(v.password(&e.id).unwrap().expose_secret(), "hunter2");
}

#[test]
fn nothing_readable_in_the_file() {
    let dir = std::env::temp_dir().join(format!("nova-vault-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vault.db");
    {
        let mut v = Vault::open(&path).unwrap();
        v.kdf = KdfParams::TEST;
        v.create(&pw("correct horse")).unwrap();
        v.add(EntryInput {
            title: "Bank Tytułowy".into(),
            url: "https://secret-bank.example/".into(),
            username: "jan.kowalski".into(),
            password: "Sup3rTajne!".into(),
            notes: "PIN 4321".into(),
        })
        .unwrap();
    }
    let mut raw = std::fs::read(&path).unwrap();
    for ext in ["-wal", "-shm"] {
        if let Ok(b) = std::fs::read(dir.join(format!("vault.db{ext}"))) {
            raw.extend(b);
        }
    }
    let text = String::from_utf8_lossy(&raw);
    for needle in ["secret-bank", "jan.kowalski", "Sup3rTajne", "PIN 4321", "Bank Tytu", "correct horse"] {
        assert!(!text.contains(needle), "{needle} found in the vault file");
    }
    let v = Vault::open(&path).unwrap();
    v.unlock(&pw("correct horse")).unwrap();
    assert_eq!(v.entries().unwrap().len(), 1, "reopened from disk");
    drop(v);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn failed_attempts_slow_down() {
    let (v, _) = new_vault();
    v.lock();
    for _ in 0..FREE_ATTEMPTS {
        assert!(matches!(v.unlock(&pw("wrong horse")), Err(VaultError::WrongPassword)));
    }
    assert!(v.wait_seconds().unwrap() > 0, "after 3 wrong attempts the next one waits");
    assert!(matches!(v.unlock(&pw("correct horse")), Err(VaultError::TooSoon(_))), "even the right password waits");
    // Pretend the wait passed: the right password works and resets the counter.
    v.db.conn().execute("UPDATE vault_meta SET last_failed_at = 0", []).unwrap();
    v.unlock(&pw("correct horse")).unwrap();
    assert_eq!(v.wait_seconds().unwrap(), 0);
    let m =
        Meta { kdf: KdfParams::TEST, salt: vec![], wrapped: vec![], recovery: vec![], failed: 30, last_failed: 1_000 };
    assert_eq!(Vault::wait(&m, 1_000), MAX_DELAY_S, "the wait is capped");
}

#[test]
fn recovery_key_sets_a_new_password() {
    let (v, rk) = new_vault();
    v.add(entry("https://a.example", "u", "p1")).unwrap();
    v.lock();
    assert!(matches!(v.recover(&pw("AAAA-BBBB"), &pw("new password")), Err(VaultError::BadRecoveryKey)));
    let other = crypto::recovery_to_string(&crypto::random_key());
    assert!(matches!(v.recover(&pw(&other), &pw("new password")), Err(VaultError::BadRecoveryKey)));
    v.db.conn().execute("UPDATE vault_meta SET failed_attempts = 0", []).unwrap();
    v.recover(&pw(&rk), &pw("new password")).unwrap();
    assert_eq!(v.entries().unwrap().len(), 1);
    v.lock();
    assert!(matches!(v.unlock(&pw("correct horse")), Err(VaultError::WrongPassword)), "old password gone");
    v.db.conn().execute("UPDATE vault_meta SET failed_attempts = 0", []).unwrap();
    v.unlock(&pw("new password")).unwrap();
    // The recovery key keeps working after a password change.
    v.change_password(&pw("new password"), &pw("third password")).unwrap();
    v.lock();
    v.recover(&pw(&rk), &pw("fourth password")).unwrap();
}

#[test]
fn edit_delete_and_keep_password() {
    let (v, _) = new_vault();
    let e = v.add(entry("https://a.example/login", "u", "p1")).unwrap();
    assert_eq!(e.title, "a.example", "empty title becomes the site");
    let mut change = entry("https://a.example/", "u2", "");
    change.title = "Konto A".into();
    let e2 = v.update(&e.id, change).unwrap();
    assert_eq!((e2.title.as_str(), e2.username.as_str()), ("Konto A", "u2"));
    assert_eq!(v.password(&e.id).unwrap().expose_secret(), "p1", "empty password keeps the old one");
    assert!(matches!(v.add(entry("javascript:alert(1)", "u", "p")), Err(VaultError::Invalid { .. })));
    assert!(matches!(v.add(entry("https://a.example", "u", "")), Err(VaultError::Invalid { .. })));
    v.delete(&e.id).unwrap();
    assert!(v.entries().unwrap().is_empty());
    assert!(matches!(v.delete(&e.id), Err(VaultError::NotFound)));
}

#[test]
fn fill_only_on_matching_site() {
    let (v, _) = new_vault();
    let e = v.add(entry("https://example.com/login", "jan", "hunter2")).unwrap();
    v.add(entry("https://other.example/", "x", "y")).unwrap();
    assert_eq!(v.matches("https://www.example.com/account").unwrap().len(), 1);
    let (user, pass) = v.fill(&e.id, "https://example.com/").unwrap();
    assert_eq!((user.as_str(), pass.expose_secret()), ("jan", "hunter2"));
    for page in ["http://example.com/", "https://example.com.evil.test/", "https://sub.example.com/"] {
        assert!(matches!(v.fill(&e.id, page), Err(VaultError::SiteMismatch)), "{page}");
    }
}

#[test]
fn csv_import_dedupes() {
    let (v, _) = new_vault();
    v.add(entry("https://example.com/", "jan", "hunter2")).unwrap();
    let (rows, skipped) =
        parse_csv("name,url,username,password,note\nEx,https://www.example.com/login,jan,hunter2,\nNew,https://new.example/,a,b,\nBad,ftp://x/,a,b,\n").unwrap();
    let s = v.import(rows, skipped).unwrap();
    assert_eq!(s, VaultImportStats { added: 1, duplicates: 1, invalid: 1 });
}

#[test]
fn backup_roundtrip_and_tamper() {
    let (v, _) = new_vault();
    v.add(entry("https://a.example/", "u", "p1")).unwrap();
    v.add(entry("https://b.example/", "u", "p2")).unwrap();
    let file = v.export_backup(&pw("backup password")).unwrap();
    assert!(!String::from_utf8_lossy(&file).contains("a.example"));

    let (w, _) = new_vault();
    assert!(matches!(w.import_backup(&file, &pw("wrong password")), Err(VaultError::WrongPassword)));
    let s = w.import_backup(&file, &pw("backup password")).unwrap();
    assert_eq!(s.added, 2);
    assert_eq!(w.import_backup(&file, &pw("backup password")).unwrap().duplicates, 2);
    let mut bad = file.clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    assert!(w.import_backup(&bad, &pw("backup password")).is_err());
    let mut costly = file.clone();
    costly[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(
        matches!(w.import_backup(&costly, &pw("backup password")), Err(VaultError::Corrupt)),
        "absurd KDF cost refused"
    );
    w.lock();
    assert!(matches!(w.import_backup(&file, &pw("backup password")), Err(VaultError::Locked)));
}

#[test]
fn debug_output_redacts_passwords() {
    let e = entry("https://a.example/", "u", "TopSecret123");
    assert!(!format!("{e:?}").contains("TopSecret123"));
    let s = SecretString::from("TopSecret123".to_string());
    assert!(!format!("{s:?}").contains("TopSecret123"));
}

#[test]
fn save_prompt_helpers_find_and_update_logins() {
    let (v, _) = new_vault();
    let e = v.add(entry("https://login.example.com/a", "jan", "old")).unwrap();
    assert_eq!(v.existing_login("https://login.example.com/b", "jan", "old").unwrap(), Some((e.id, true)));
    assert_eq!(v.existing_login("https://login.example.com/b", "jan", "new").unwrap(), Some((e.id, false)));
    assert_eq!(v.existing_login("https://login.example.com/b", "ola", "old").unwrap(), None);
    assert_eq!(v.existing_login("https://evil.example/", "jan", "old").unwrap(), None);
    v.set_password(&e.id, &pw("new")).unwrap();
    assert_eq!(v.password(&e.id).unwrap().expose_secret(), "new");
    assert_eq!(v.entries().unwrap()[0].username, "jan");
    v.lock();
    assert!(matches!(v.existing_login("https://login.example.com/", "jan", "new"), Err(VaultError::Locked)));
}
