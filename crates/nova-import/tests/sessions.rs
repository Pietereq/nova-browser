//! Open-tab formats: Chromium SNSS command logs and Firefox mozLz4 session files.

use nova_import::sessions::{OpenTab, MAX_TABS};
use nova_import::{detect_in, read, Selection};

const TABS: Selection = Selection { bookmarks: false, history: false, tabs: true };

/// Builds SNSS files the way Chromium's session service writes them.
#[derive(Default)]
pub struct Snss(Vec<u8>);

impl Snss {
    pub fn new() -> Self {
        let mut v = b"SNSS".to_vec();
        v.extend(3i32.to_le_bytes());
        Self(v)
    }
    fn cmd(mut self, id: u8, payload: &[u8]) -> Self {
        self.0.extend(((payload.len() + 1) as u16).to_le_bytes());
        self.0.push(id);
        self.0.extend(payload);
        self
    }
    fn ints(a: i32, b: i32) -> Vec<u8> {
        [a.to_le_bytes(), b.to_le_bytes()].concat()
    }
    pub fn tab_window(self, window: i32, tab: i32) -> Self {
        self.cmd(0, &Self::ints(window, tab))
    }
    pub fn index(self, tab: i32, i: i32) -> Self {
        self.cmd(2, &Self::ints(tab, i))
    }
    pub fn selected(self, tab: i32, i: i32) -> Self {
        self.cmd(7, &Self::ints(tab, i))
    }
    pub fn window_type(self, window: i32, ty: i32) -> Self {
        self.cmd(9, &Self::ints(window, ty))
    }
    pub fn pinned(self, tab: i32) -> Self {
        let mut p = tab.to_le_bytes().to_vec();
        p.extend([1, 0, 0, 0]);
        self.cmd(12, &p)
    }
    pub fn closed(self, tab: i32) -> Self {
        let mut p = tab.to_le_bytes().to_vec();
        p.extend([0u8; 12]);
        self.cmd(16, &p)
    }
    pub fn nav(self, tab: i32, i: i32, url: &str, title: &str) -> Self {
        let mut body = vec![];
        body.extend(tab.to_le_bytes());
        body.extend(i.to_le_bytes());
        body.extend((url.len() as i32).to_le_bytes());
        body.extend(url.as_bytes());
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let units: Vec<u16> = title.encode_utf16().collect();
        body.extend((units.len() as i32).to_le_bytes());
        for u in units {
            body.extend(u.to_le_bytes());
        }
        while body.len() % 4 != 0 {
            body.push(0);
        }
        body.extend([0u8; 8]); // further navigation fields we do not read
        let mut p = (body.len() as u32).to_le_bytes().to_vec();
        p.extend(body);
        self.cmd(6, &p)
    }
}

fn tab(url: &str, title: &str, pinned: bool, window: u32) -> OpenTab {
    OpenTab { url: url.into(), title: title.into(), pinned, window }
}

#[test]
fn snss_tabs_in_window_order_with_selected_navigation() {
    let file = Snss::new()
        .tab_window(1, 10)
        .index(10, 1)
        .nav(10, 0, "https://a.example/", "A old")
        .nav(10, 1, "https://a.example/next", "A – następna")
        .selected(10, 0)
        .tab_window(1, 11)
        .index(11, 0)
        .pinned(11)
        .nav(11, 0, "https://pinned.example/", "Przypięta")
        .tab_window(1, 12)
        .index(12, 2)
        .nav(12, 0, "https://closed.example/", "x")
        .closed(12)
        .tab_window(2, 20)
        .nav(20, 0, "https://second.example/", "Okno 2")
        .tab_window(3, 30)
        .window_type(3, 1)
        .nav(30, 0, "https://popup.example/", "popup")
        .nav(99, 0, "https://nowindow.example/", "no window");
    let mut bytes = file.0;
    bytes.extend([200, 0, 6, 1]); // a partly written last command is ignored
    let tabs = nova_import::sessions::parse_snss(&bytes).unwrap();
    assert_eq!(
        tabs,
        [
            tab("https://pinned.example/", "Przypięta", true, 0),
            tab("https://a.example/", "A old", false, 0),
            tab("https://second.example/", "Okno 2", false, 1),
        ]
    );
}

#[test]
fn snss_rejects_other_files() {
    assert!(nova_import::sessions::parse_snss(b"not a session").is_err());
    let mut v = b"SNSS".to_vec();
    v.extend(9i32.to_le_bytes());
    assert!(nova_import::sessions::parse_snss(&v).is_err(), "unknown version");
    assert!(nova_import::sessions::parse_snss(&Snss::new().0).unwrap().is_empty());
}

pub fn mozlz4(json: &str) -> Vec<u8> {
    let mut v = b"mozLz40\0".to_vec();
    v.extend((json.len() as u32).to_le_bytes());
    v.extend(lz4_flex::block::compress(json.as_bytes()));
    v
}

const FIREFOX_SESSION: &str = r#"{"windows":[
  {"tabs":[
    {"entries":[{"url":"https://a.example/","title":"A"},{"url":"https://a.example/2","title":"A2"}],"index":1,"pinned":true},
    {"entries":[{"url":"https://b.example/","title":"B"}]},
    {"entries":[{"url":"https://hidden.example/"}],"hidden":true},
    {"entries":[]}
  ]},
  {"isPopup":true,"tabs":[{"entries":[{"url":"https://popup.example/"}]}]},
  {"tabs":[{"entries":[{"url":"about:newtab","title":"Nowa karta"}],"index":7}]}
],"_closedWindows":[{"tabs":[{"entries":[{"url":"https://closed.example/"}]}]}]}"#;

#[test]
fn mozlz4_and_firefox_session() {
    assert!(nova_import::sessions::mozlz4(b"mozLz40\0\x05\0\0\0garbage").is_err());
    assert!(nova_import::sessions::mozlz4(b"plain json").is_err());

    let dir = std::env::temp_dir().join(format!("nova-sessions-{}", uuid::Uuid::new_v4()));
    let ff = dir.join(r"Roaming\Mozilla\Firefox");
    let profile = ff.join(r"Profiles\p.default-release");
    std::fs::create_dir_all(profile.join("sessionstore-backups")).unwrap();
    std::fs::write(
        ff.join("profiles.ini"),
        "[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/p.default-release\n",
    )
    .unwrap();
    std::fs::write(profile.join("places.sqlite"), b"").unwrap();
    std::fs::write(profile.join(r"sessionstore-backups\recovery.jsonlz4"), mozlz4(FIREFOX_SESSION)).unwrap();

    let found = detect_in(&dir.join("Local"), &dir.join("Roaming"));
    assert!(found[0].has_tabs);
    let data = read(&found[0], TABS).unwrap();
    assert_eq!(
        data.tabs,
        [
            tab("https://a.example/", "A", true, 0),
            tab("https://b.example/", "B", false, 0),
            tab("about:newtab", "Nowa karta", false, 2),
        ],
        "selected entry, popups/hidden/closed left out, index clamped"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn chromium_profile_reads_newest_session_and_caps_tabs() {
    let dir = std::env::temp_dir().join(format!("nova-sessions-{}", uuid::Uuid::new_v4()));
    let p = dir.join(r"Local\Google\Chrome\User Data\Default");
    std::fs::create_dir_all(p.join("Sessions")).unwrap();
    std::fs::write(p.join("Bookmarks"), r#"{"roots":{}}"#).unwrap();
    let old = Snss::new().tab_window(1, 1).nav(1, 0, "https://old.example/", "old");
    std::fs::write(p.join(r"Sessions\Session_13300000000000000"), old.0).unwrap();
    let mut many = Snss::new();
    for t in 0..(MAX_TABS as i32 + 20) {
        many = many.tab_window(1, t).index(t, t).nav(t, 0, &format!("https://t{t}.example/"), "");
    }
    std::fs::write(p.join(r"Sessions\Session_13400000000000000"), many.0).unwrap();
    std::fs::write(p.join(r"Sessions\Tabs_13400000000000000"), b"SNSS").unwrap();

    let found = detect_in(&dir.join("Local"), &dir.join("Roaming"));
    let data = read(&found[0], TABS).unwrap();
    assert_eq!(data.tabs.len(), MAX_TABS);
    assert_eq!(data.tabs[0].url, "https://t0.example/", "newest Session_ file, tab order kept");

    // A damaged session is a warning when other parts were read, an error when it was the only part.
    std::fs::write(p.join(r"Sessions\Session_13500000000000000"), b"SNSS\x07\0\0\0").unwrap();
    assert!(read(&found[0], TABS).is_err());
    let both = read(&found[0], Selection { bookmarks: true, history: false, tabs: true }).unwrap();
    assert_eq!(both.warnings.len(), 1);
    assert!(both.warnings[0].starts_with("Otwarte karty:"));
    std::fs::remove_dir_all(&dir).unwrap();
}
