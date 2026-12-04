//! Debug-build helper: writes a small sample Chrome profile and a Firefox profile in the real file formats,
//! so the app's self-test can drive the import UI without touching the user's own browsers.

use std::path::{Path, PathBuf};

use nova_storage::rusqlite::Connection;

/// 2024-01-01 00:00:00 UTC.
pub const SAMPLE_UNIX_MS: i64 = 1_704_067_200_000;

/// Creates `<root>/Local` and `<root>/Roaming` with one Chrome profile ("Próbka") and one Firefox profile.
/// Returns (local, roaming) for `detect_in`, or the `NOVA_IMPORT_*` overrides of `detect`.
pub fn write(root: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    let local = root.join("Local");
    let roaming = root.join("Roaming");
    let ud = local.join(r"Google\Chrome\User Data");
    std::fs::create_dir_all(ud.join("Default"))?;
    std::fs::write(ud.join("Local State"), r#"{"profile":{"info_cache":{"Default":{"name":"Próbka"}}}}"#)?;
    std::fs::write(
        ud.join(r"Default\Bookmarks"),
        r#"{"roots":{
          "bookmark_bar":{"type":"folder","name":"Bookmarks bar","children":[
            {"type":"url","name":"Rust","url":"https://www.rust-lang.org/"},
            {"type":"folder","name":"Dokumentacja","children":[
              {"type":"url","name":"Tauri","url":"https://tauri.app/"},
              {"type":"url","name":"Svelte","url":"https://svelte.dev/"},
              {"type":"folder","name":"WebView2","children":[
                {"type":"url","name":"WebView2 docs","url":"https://learn.microsoft.com/microsoft-edge/webview2/"}]}]},
            {"type":"url","name":"bookmarklet","url":"javascript:void(0)"}]},
          "other":{"type":"folder","name":"Other","children":[
            {"type":"url","name":"Example","url":"https://example.com/"}]}}}"#,
    )?;
    let to_webkit = |ms: i64| (ms + 11_644_473_600_000) * 1000;
    let c = Connection::open(ud.join(r"Default\History")).map_err(std::io::Error::other)?;
    c.execute_batch(&format!(
        "CREATE TABLE urls (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER,
             typed_count INTEGER, last_visit_time INTEGER NOT NULL, hidden INTEGER DEFAULT 0 NOT NULL);
         CREATE TABLE visits (id INTEGER PRIMARY KEY, url INTEGER NOT NULL, visit_time INTEGER NOT NULL,
             from_visit INTEGER, transition INTEGER DEFAULT 0 NOT NULL);
         INSERT INTO urls VALUES (1, 'https://www.rust-lang.org/learn', 'Learn Rust (próbka importu)', 2, 0, {t2}, 0);
         INSERT INTO urls VALUES (2, 'https://nova-import-sample.example/', 'Strona z próbki importu', 1, 0, {t1}, 0);
         INSERT INTO visits VALUES (1, 1, {t1}, 0, 1);
         INSERT INTO visits VALUES (2, 1, {t2}, 0, 0);
         INSERT INTO visits VALUES (3, 2, {t1}, 0, 1);",
        t1 = to_webkit(SAMPLE_UNIX_MS),
        t2 = to_webkit(SAMPLE_UNIX_MS + 3_600_000),
    ))
    .map_err(std::io::Error::other)?;
    drop(c);
    std::fs::create_dir_all(ud.join(r"Default\Sessions"))?;
    std::fs::write(
        ud.join(r"Default\Sessions\Session_13350000000000000"),
        snss(&[
            ("https://example.com/?from=import", "Example (karta z próbki)", true),
            ("https://www.rust-lang.org/", "Rust (karta z próbki)", false),
            ("chrome://settings/", "Ustawienia", false),
        ]),
    )?;

    let ff = roaming.join(r"Mozilla\Firefox");
    std::fs::create_dir_all(ff.join(r"Profiles\sample.default-release"))?;
    std::fs::write(
        ff.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/sample.default-release\nDefault=1\n",
    )?;
    let c =
        Connection::open(ff.join(r"Profiles\sample.default-release\places.sqlite")).map_err(std::io::Error::other)?;
    c.execute_batch(&format!(
        "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER DEFAULT 0,
             hidden INTEGER DEFAULT 0 NOT NULL, last_visit_date INTEGER);
         CREATE TABLE moz_historyvisits (id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER,
             visit_type INTEGER);
         CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL, parent INTEGER,
             position INTEGER, title LONGVARCHAR, dateAdded INTEGER, guid TEXT);
         INSERT INTO moz_places VALUES (1, 'https://www.mozilla.org/', 'Mozilla', 1, 0, {t});
         INSERT INTO moz_historyvisits VALUES (1, 0, 1, {t}, 1);
         INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 0, '', {t}, 'root________');
         INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 1, 0, 'toolbar', {t}, 'toolbar_____');
         INSERT INTO moz_bookmarks VALUES (3, 1, 1, 2, 0, 'Mozilla', {t}, 'aaaaaaaaaaaa');",
        t = SAMPLE_UNIX_MS * 1000,
    ))
    .map_err(std::io::Error::other)?;
    Ok((local, roaming))
}

/// A minimal SNSS session (one window) in the layout Chromium writes: tab window, index, pinned, navigation.
fn snss(tabs: &[(&str, &str, bool)]) -> Vec<u8> {
    let mut v = b"SNSS".to_vec();
    v.extend(3i32.to_le_bytes());
    let mut cmd = |id: u8, p: &[u8]| {
        v.extend(((p.len() + 1) as u16).to_le_bytes());
        v.push(id);
        v.extend(p);
    };
    for (i, (url, title, pinned)) in tabs.iter().enumerate() {
        let t = i as i32 + 1;
        cmd(0, &[1i32.to_le_bytes(), t.to_le_bytes()].concat());
        cmd(2, &[t.to_le_bytes(), (i as i32).to_le_bytes()].concat());
        if *pinned {
            cmd(12, &[t.to_le_bytes(), [1, 0, 0, 0]].concat());
        }
        let mut body = [t.to_le_bytes(), 0i32.to_le_bytes(), (url.len() as i32).to_le_bytes()].concat();
        body.extend(url.as_bytes());
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let units: Vec<u16> = title.encode_utf16().collect();
        body.extend((units.len() as i32).to_le_bytes());
        units.iter().for_each(|u| body.extend(u.to_le_bytes()));
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let mut p = (body.len() as u32).to_le_bytes().to_vec();
        p.extend(body);
        cmd(6, &p);
    }
    v
}
