//! Sample profiles built on disk in the formats of Chromium and Firefox, read end to end.

use std::path::{Path, PathBuf};

use nova_data::bookmarks::ImportNode;
use nova_import::{detect_in, read, BrowserKind, ImportError, Selection};
use nova_storage::rusqlite::Connection;

const BOTH: Selection = Selection { bookmarks: true, history: true, tabs: false };
/// 2024-01-01 00:00:00 UTC in each browser's time unit.
const UNIX_MS: i64 = 1_704_067_200_000;
const WEBKIT_US: i64 = (UNIX_MS + 11_644_473_600_000) * 1000;
const FIREFOX_US: i64 = UNIX_MS * 1000;

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("nova-import-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn chromium_history(path: &Path) {
    let c = Connection::open(path).unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE urls (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER,
             typed_count INTEGER, last_visit_time INTEGER NOT NULL, hidden INTEGER DEFAULT 0 NOT NULL);
         CREATE TABLE visits (id INTEGER PRIMARY KEY, url INTEGER NOT NULL, visit_time INTEGER NOT NULL,
             from_visit INTEGER, transition INTEGER DEFAULT 0 NOT NULL);
         INSERT INTO urls VALUES (1, 'https://example.com/', 'Example', 2, 0, {t2}, 0);
         INSERT INTO urls VALUES (2, 'https://ads.example/frame', 'ad', 1, 0, {t1}, 1);
         INSERT INTO urls VALUES (3, 'https://old.example/', 'Expired visits', 5, 0, {t1}, 0);
         INSERT INTO visits VALUES (1, 1, {t1}, 0, 805306368);
         INSERT INTO visits VALUES (2, 1, {t2}, 0, 1);
         INSERT INTO visits VALUES (3, 1, {t2}, 0, 3);
         INSERT INTO visits VALUES (4, 2, {t1}, 0, 3);",
        t1 = WEBKIT_US,
        t2 = WEBKIT_US + 60_000_000,
    ))
    .unwrap();
}

const CHROME_BOOKMARKS: &str = r#"{
  "checksum": "x", "version": 1,
  "roots": {
    "bookmark_bar": { "type": "folder", "name": "Bookmarks bar", "children": [
      { "type": "url", "name": "Rust", "url": "https://www.rust-lang.org/", "date_added": "13348540800000000" },
      { "type": "folder", "name": "Praca", "children": [
        { "type": "url", "name": "Jira", "url": "https://jira.example/" },
        { "type": "url", "name": "bookmarklet", "url": "javascript:void(0)" }
      ]}
    ]},
    "other": { "type": "folder", "name": "Other bookmarks", "children": [
      { "type": "url", "name": "Zażółć", "url": "https://pl.wikipedia.org/wiki/Zażółć" }
    ]},
    "synced": { "type": "folder", "name": "Mobile bookmarks", "children": [] }
  }
}"#;

fn chrome_sample(local: &Path) {
    let ud = local.join(r"Google\Chrome\User Data");
    write(
        &ud.join("Local State"),
        r#"{"profile":{"info_cache":{"Default":{"name":"Osoba 1"},"Profile 2":{"name":"Praca"},"Ghost":{"name":"gone"}}}}"#,
    );
    write(&ud.join(r"Default\Bookmarks"), CHROME_BOOKMARKS);
    chromium_history(&ud.join(r"Default\History"));
    write(&ud.join(r"Profile 2\Bookmarks"), r#"{"roots":{"bookmark_bar":{"children":[]}}}"#);
}

#[test]
fn chromium_profiles_bookmarks_and_history() {
    let d = Dir::new();
    let (local, roaming) = (d.0.join("Local"), d.0.join("Roaming"));
    chrome_sample(&local);
    std::fs::create_dir_all(&roaming).unwrap();

    let found = detect_in(&local, &roaming);
    let names: Vec<_> = found.iter().map(|s| (s.id.as_str(), s.profile_name.as_str())).collect();
    assert_eq!(names, [("chrome:Default", "Osoba 1"), ("chrome:Profile 2", "Praca")], "missing folders are left out");
    let src = &found[0];
    assert!(src.has_bookmarks && src.has_history);
    assert_eq!(src.browser, BrowserKind::Chrome);

    let data = read(src, BOTH).unwrap();
    assert!(data.warnings.is_empty(), "{:?}", data.warnings);
    assert_eq!(data.bookmark_count(), 4);
    assert_eq!(data.folder_count(), 3, "two non-empty roots + Praca");
    let ImportNode::Folder { title, children } = &data.bookmarks[0] else { panic!() };
    assert_eq!(title, "Pasek zakładek");
    assert_eq!(
        children[0],
        ImportNode::Bookmark {
            url: "https://www.rust-lang.org/".into(),
            title: "Rust".into(),
            added: Some(1_704_067_200)
        }
    );

    let urls: Vec<_> = data.history.iter().map(|p| p.url.as_str()).collect();
    assert_eq!(urls, ["https://example.com/", "https://old.example/"], "hidden frame pages left out");
    let ex = &data.history[0];
    assert_eq!(ex.visits.len(), 2, "subframe visit left out");
    assert!(ex.visits.contains(&UNIX_MS) && ex.visits.contains(&(UNIX_MS + 60_000)));
    assert_eq!(data.history[1].visits, [UNIX_MS], "expired visits fall back to the last visit time");

    // Only what was asked for.
    let only = read(src, Selection { bookmarks: true, history: false, tabs: false }).unwrap();
    assert!(only.history.is_empty() && only.bookmark_count() == 4);

    // Importing into a profile database: folders, then nothing new the second time.
    let db = nova_storage::Database::open_in_memory(nova_storage::PROFILE_MIGRATIONS).unwrap();
    let s = nova_data::bookmarks::import(&db, "Z Chrome (Osoba 1)", &data.bookmarks).unwrap();
    assert_eq!((s.added, s.skipped, s.folders_created), (3, 1, 4));
    let h = nova_data::history::import(&db, &data.history).unwrap();
    assert_eq!((h.pages_added, h.visits_added), (2, 3));
    assert_eq!(nova_data::history::import(&db, &data.history).unwrap().visits_added, 0);
    assert!(local.join(r"Google\Chrome\User Data\Default\History").is_file(), "source untouched");
}

#[test]
fn chromium_damaged_files_are_reported_not_hidden() {
    let d = Dir::new();
    let ud = d.0.join(r"Local\Microsoft\Edge\User Data");
    write(&ud.join("Local State"), "{ not json");
    write(&ud.join(r"Default\Bookmarks"), "{\"roots\": 5");
    write(&ud.join(r"Default\History"), "this is not a database");
    let found = detect_in(&d.0.join("Local"), &d.0.join("Roaming"));
    assert_eq!(found.len(), 1, "unreadable Local State still finds Default");
    assert_eq!(found[0].browser_name, "Edge");

    let err = read(&found[0], BOTH).unwrap_err();
    assert!(matches!(err, ImportError::Format { .. }), "{err:?}");

    // Bookmarks fine, history broken: the bookmarks import, history becomes a warning.
    write(&ud.join(r"Default\Bookmarks"), CHROME_BOOKMARKS);
    let data = read(&found[0], BOTH).unwrap();
    assert_eq!(data.bookmark_count(), 4);
    assert_eq!(data.warnings.len(), 1);
    assert!(data.warnings[0].starts_with("Historia:"), "{:?}", data.warnings);
}

#[test]
fn opera_old_and_new_layout() {
    let d = Dir::new();
    let roaming = d.0.join("Roaming");
    write(&roaming.join(r"Opera Software\Opera Stable\Bookmarks"), CHROME_BOOKMARKS);
    write(&roaming.join(r"Opera Software\Opera GX Stable\Default\Bookmarks"), CHROME_BOOKMARKS);
    let found = detect_in(&d.0.join("Local"), &roaming);
    let ids: Vec<_> = found.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["opera:", "operagx:Default"]);
    assert_eq!(read(&found[1], BOTH).unwrap().bookmark_count(), 4);
}

fn places(path: &Path) {
    let c = Connection::open(path).unwrap();
    c.execute_batch("PRAGMA journal_mode = WAL;").unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, visit_count INTEGER DEFAULT 0,
             hidden INTEGER DEFAULT 0 NOT NULL, last_visit_date INTEGER);
         CREATE TABLE moz_historyvisits (id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER,
             visit_type INTEGER);
         CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL, parent INTEGER,
             position INTEGER, title LONGVARCHAR, dateAdded INTEGER, guid TEXT);
         INSERT INTO moz_places VALUES (1, 'https://mozilla.org/', 'Mozilla', 2, 0, {t});
         INSERT INTO moz_places VALUES (2, 'https://embed.example/', NULL, 1, 0, {t});
         INSERT INTO moz_places VALUES (3, 'place:sort=8', NULL, 0, 1, NULL);
         INSERT INTO moz_places VALUES (4, 'https://never.example/', 'bookmarked, never visited', 0, 0, NULL);
         INSERT INTO moz_historyvisits VALUES (1, 0, 1, {t}, 1);
         INSERT INTO moz_historyvisits VALUES (2, 0, 1, {t2}, 2);
         INSERT INTO moz_historyvisits VALUES (3, 0, 2, {t}, 4);
         INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 0, '', {t}, 'root________');
         INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 1, 0, 'menu', {t}, 'menu________');
         INSERT INTO moz_bookmarks VALUES (3, 2, NULL, 1, 1, 'toolbar', {t}, 'toolbar_____');
         INSERT INTO moz_bookmarks VALUES (4, 2, NULL, 1, 2, 'tags', {t}, 'tags________');
         INSERT INTO moz_bookmarks VALUES (5, 2, NULL, 1, 3, 'unfiled', {t}, 'unfiled_____');
         INSERT INTO moz_bookmarks VALUES (10, 1, 1, 3, 1, 'Mozilla', {t}, 'a');
         INSERT INTO moz_bookmarks VALUES (11, 3, NULL, 3, 0, NULL, {t}, 'sep');
         INSERT INTO moz_bookmarks VALUES (12, 2, NULL, 3, 2, 'Dev', {t}, 'b');
         INSERT INTO moz_bookmarks VALUES (13, 1, 4, 12, 0, 'Never', {t}, 'c');
         INSERT INTO moz_bookmarks VALUES (14, 1, 3, 2, 0, 'Recent', {t}, 'd');
         INSERT INTO moz_bookmarks VALUES (15, 2, NULL, 4, 0, 'some-tag', {t}, 'e');",
        t = FIREFOX_US,
        t2 = FIREFOX_US + 5_000_000,
    ))
    .unwrap();
    // The connection stays open while the test reads, like a running Firefox: data is still in the WAL.
    std::mem::forget(c);
}

#[test]
fn firefox_profiles_bookmarks_and_history() {
    let d = Dir::new();
    let ff = d.0.join(r"Roaming\Mozilla\Firefox");
    write(
        &ff.join("profiles.ini"),
        "[Install308046B0AF4A39CB]\nDefault=Profiles/x.default-release\n\n[Profile1]\nName=default\nIsRelative=1\nPath=Profiles/y.default\n\n\
         [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/x.default-release\nDefault=1\n\n\
         [Profile2]\nName=evil\nIsRelative=1\nPath=../../outside\n\n[General]\nStartWithLastProfile=1\n",
    );
    std::fs::create_dir_all(ff.join(r"Profiles\x.default-release")).unwrap();
    places(&ff.join(r"Profiles\x.default-release\places.sqlite"));

    let found = detect_in(&d.0.join("Local"), &d.0.join("Roaming"));
    assert_eq!(found.len(), 1, "profiles without places.sqlite or outside the folder are left out");
    assert_eq!(
        (found[0].id.as_str(), found[0].profile_name.as_str()),
        ("firefox:Profiles/x.default-release", "default-release")
    );

    let data = read(&found[0], BOTH).unwrap();
    let titles: Vec<_> = data
        .bookmarks
        .iter()
        .map(|n| match n {
            ImportNode::Folder { title, .. } => title.as_str(),
            ImportNode::Bookmark { .. } => "?",
        })
        .collect();
    assert_eq!(titles, ["Pasek zakładek", "Menu zakładek"], "tags and empty roots left out");
    assert_eq!(data.bookmark_count(), 3, "separators are not bookmarks");
    let ImportNode::Folder { children, .. } = &data.bookmarks[0] else { panic!() };
    assert!(
        matches!(&children[0], ImportNode::Bookmark { url, added: Some(1_704_067_200), .. } if url == "https://mozilla.org/")
    );
    assert!(matches!(&children[1], ImportNode::Folder { title, .. } if title == "Dev"));

    assert_eq!(data.history.len(), 1, "embedded loads and unvisited places left out");
    assert_eq!(data.history[0].visits.len(), 2);
    assert!(data.history[0].visits.contains(&UNIX_MS));
}
