//! Ad and tracker blocking for NOVA (D-007, D-021): filter lists, request matching and cosmetic CSS, on top of
//! Brave's `adblock` crate. No WebView2, Tauri or network code: the app downloads list text and hands it here.
//!
//! On disk (`<dir>`): `lists/<id>.txt` (as downloaded), `engine.bin` (the compiled engine) and `meta.json`
//! (which lists the engine was built from and when each list was updated).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, thiserror::Error)]
pub enum AdblockError {
    #[error("unknown filter list `{0}`")]
    UnknownList(String),
    #[error("not a filter list")]
    NotAList,
    #[error("the list is too large")]
    TooLarge,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, AdblockError>;

/// Document-start script that takes YouTube's ads out of the player data and hides ad slots (D-029). It checks
/// the host itself and does nothing outside youtube.com. Tested in `src/lib/youtube-script.test.ts`.
pub const YOUTUBE_SCRIPT: &str = include_str!("youtube.js");

/// A list NOVA knows. Only these can be enabled; their addresses are fixed here (HTTPS only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListDef {
    pub id: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub default: bool,
}

pub const LISTS: &[ListDef] = &[
    ListDef {
        id: "easylist",
        name: "EasyList (reklamy)",
        url: "https://easylist.to/easylist/easylist.txt",
        default: true,
    },
    ListDef {
        id: "easyprivacy",
        name: "EasyPrivacy (śledzenie)",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        default: true,
    },
    ListDef {
        id: "polish",
        name: "Oficjalne Polskie Filtry",
        url: "https://raw.githubusercontent.com/MajkiIT/polish-ads-filter/master/polish-adblock-filters/adblock.txt",
        default: true,
    },
    ListDef {
        id: "peterlowe",
        name: "Peter Lowe (serwery reklam)",
        url: "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=0&mimetype=plaintext",
        default: false,
    },
    ListDef {
        id: "ublock",
        name: "uBlock filters",
        url: "https://ublockorigin.github.io/uAssets/filters/filters.txt",
        default: false,
    },
];

pub fn list(id: &str) -> Result<&'static ListDef> {
    LISTS.iter().find(|l| l.id == id).ok_or_else(|| AdblockError::UnknownList(id.into()))
}

pub fn default_lists() -> Vec<String> {
    LISTS.iter().filter(|l| l.default).map(|l| l.id.to_string()).collect()
}

/// Largest list accepted (EasyPrivacy is a few MB).
pub const MAX_LIST_BYTES: usize = 20 * 1024 * 1024;

/// Checks downloaded text before it replaces a stored list: size, UTF-8, and that it looks like a filter list.
pub fn validate_list(bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_LIST_BYTES {
        return Err(AdblockError::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| AdblockError::NotAList)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let head: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(50).collect();
    let looks = head.first().is_some_and(|l| l.starts_with("[Adblock"))
        || head.iter().filter(|l| l.starts_with('!')).count() >= 2;
    if !looks || text.lines().count() < 10 || text.trim_start().starts_with('<') {
        return Err(AdblockError::NotAList);
    }
    Ok(text.to_string())
}

/// Builds an engine from list texts.
pub fn build(texts: &[String]) -> Engine {
    let mut set = FilterSet::new(false);
    for t in texts {
        set.add_filter_list(t.clone(), ParseOptions::default());
    }
    Engine::new_with_filter_set(set)
}

/// Number of rules in a list (lines that are not comments or headers), for the settings panel.
pub fn rule_count(text: &str) -> u32 {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('!') && !l.starts_with('[')).count() as u32
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Meta {
    /// Lists (sorted ids) that `engine.bin` was compiled from.
    engine_lists: Vec<String>,
    /// id → (unix ms of the last successful download, rule count).
    lists: BTreeMap<String, (i64, u32)>,
}

/// State of one list for the settings panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListStatus {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Unix ms of the last successful download; null if never downloaded.
    #[ts(type = "number | null")]
    pub updated_at: Option<i64>,
    pub rules: u32,
}

/// Hide rules for one page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageCosmetics {
    /// Selectors to hide on this page (site-specific and generic non-class/id rules).
    pub hide: Vec<String>,
    /// Class/id exceptions, passed back to `generic_selectors`.
    pub exceptions: HashSet<String>,
    /// The page turned off generic hiding (`$generichide`).
    pub generichide: bool,
}

/// The compiled engine plus its files. Matching takes a read lock; rebuilding swaps the engine in one step.
pub struct Blocker {
    dir: PathBuf,
    engine: RwLock<Option<Engine>>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Blocker {
    /// Opens the store. No engine is loaded until `load` or `rebuild`.
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.to_path_buf(), engine: RwLock::new(None) }
    }

    fn meta(&self) -> Meta {
        std::fs::read(self.dir.join("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_meta(&self, m: &Meta) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("meta.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(m).unwrap_or_default())?;
        std::fs::rename(tmp, self.dir.join("meta.json"))?;
        Ok(())
    }

    fn list_path(&self, id: &str) -> PathBuf {
        self.dir.join("lists").join(format!("{id}.txt"))
    }

    /// Stores a downloaded list (already validated) and records the time.
    pub fn store_list(&self, id: &str, text: &str) -> Result<()> {
        list(id)?;
        std::fs::create_dir_all(self.dir.join("lists"))?;
        let tmp = self.list_path(id).with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, self.list_path(id))?;
        let mut m = self.meta();
        m.lists.insert(id.into(), (now_ms(), rule_count(text)));
        self.save_meta(&m)
    }

    /// Unix ms of the last download of `id`.
    pub fn updated_at(&self, id: &str) -> Option<i64> {
        self.meta().lists.get(id).map(|x| x.0)
    }

    pub fn status(&self, enabled: &[String]) -> Vec<ListStatus> {
        let m = self.meta();
        LISTS
            .iter()
            .map(|l| ListStatus {
                id: l.id.into(),
                name: l.name.into(),
                enabled: enabled.iter().any(|e| e == l.id),
                updated_at: m.lists.get(l.id).map(|x| x.0),
                rules: m.lists.get(l.id).map_or(0, |x| x.1),
            })
            .collect()
    }

    /// Loads the cached engine if it was built from exactly `enabled`; otherwise rebuilds from stored lists.
    /// Returns false when no enabled list is stored yet (nothing is blocked until a download succeeds).
    pub fn load(&self, enabled: &[String]) -> Result<bool> {
        let mut want: Vec<String> = enabled.to_vec();
        want.sort();
        let m = self.meta();
        if m.engine_lists == want && !want.is_empty() {
            if let Ok(bytes) = std::fs::read(self.dir.join("engine.bin")) {
                let mut e = Engine::default();
                if e.deserialize(&bytes).is_ok() {
                    *self.engine.write().unwrap_or_else(|p| p.into_inner()) = Some(e);
                    return Ok(true);
                }
                tracing::warn!("cached filter engine unreadable; rebuilding");
            }
        }
        self.rebuild(enabled)
    }

    /// Compiles the engine from the stored `enabled` lists and caches it. False when none is stored.
    pub fn rebuild(&self, enabled: &[String]) -> Result<bool> {
        let mut ids: Vec<String> = enabled.iter().filter(|id| self.list_path(id).exists()).cloned().collect();
        ids.sort();
        if ids.is_empty() {
            *self.engine.write().unwrap_or_else(|p| p.into_inner()) = None;
            return Ok(false);
        }
        let texts: Vec<String> = ids.iter().filter_map(|id| std::fs::read_to_string(self.list_path(id)).ok()).collect();
        let engine = build(&texts);
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("engine.bin.tmp");
        std::fs::write(&tmp, engine.serialize())?;
        std::fs::rename(&tmp, self.dir.join("engine.bin"))?;
        let mut m = self.meta();
        m.engine_lists = ids;
        self.save_meta(&m)?;
        *self.engine.write().unwrap_or_else(|p| p.into_inner()) = Some(engine);
        Ok(true)
    }

    /// Replaces the engine directly (tests).
    pub fn set_engine(&self, e: Option<Engine>) {
        *self.engine.write().unwrap_or_else(|p| p.into_inner()) = e;
    }

    pub fn is_loaded(&self) -> bool {
        self.engine.read().unwrap_or_else(|p| p.into_inner()).is_some()
    }

    /// Should a request be blocked? `kind` is a filter-list request type ("script", "image", …).
    pub fn should_block(&self, url: &str, page_url: &str, kind: &str) -> bool {
        let g = self.engine.read().unwrap_or_else(|p| p.into_inner());
        let Some(e) = g.as_ref() else { return false };
        match Request::new(url, page_url, kind, "get") {
            Ok(r) => e.check_network_request(&r).should_block(),
            Err(_) => false,
        }
    }

    /// Hide rules for a page.
    pub fn page_cosmetics(&self, page_url: &str) -> PageCosmetics {
        let g = self.engine.read().unwrap_or_else(|p| p.into_inner());
        let Some(e) = g.as_ref() else { return PageCosmetics::default() };
        let r = e.url_cosmetic_resources(page_url);
        let mut hide: Vec<String> = r.hide_selectors.into_iter().collect();
        hide.sort();
        PageCosmetics { hide, exceptions: r.exceptions, generichide: r.generichide }
    }

    /// Generic hide selectors that apply because of classes and ids found on the page.
    pub fn generic_selectors(&self, classes: &[String], ids: &[String], exceptions: &HashSet<String>) -> Vec<String> {
        let g = self.engine.read().unwrap_or_else(|p| p.into_inner());
        let Some(e) = g.as_ref() else { return vec![] };
        e.hidden_class_id_selectors(classes, ids, exceptions)
    }
}

/// CSS that hides `selectors`. Selectors come from filter lists: anything that could end the rule or the
/// style element is dropped, so a list can only hide elements, never add other CSS.
pub fn hide_css(selectors: &[String]) -> String {
    let safe: Vec<&str> = selectors
        .iter()
        .map(String::as_str)
        // `>` stays allowed: it is the CSS child combinator, and without `<` nothing can close the style element.
        .filter(|s| !s.is_empty() && s.len() < 1000 && !s.contains(['{', '}', ';', '<', '\\', '@']))
        .collect();
    if safe.is_empty() {
        return String::new();
    }
    // Chunks keep one invalid selector from disabling the whole rule.
    safe.chunks(100).map(|c| format!("{}{{display:none!important}}\n", c.join(","))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "[Adblock Plus 2.0]\n! Title: test\n! comment\n||ads.example^\n||tracker.example^$third-party\n\
                        @@||ads.example/allowed.js\nexample.com##.banner-ad\n##.generic-ad\n##div[id^=\"sponsor\"]\n\
                        nova.test#@#.generic-ad\n! end\n";

    fn engine() -> Blocker {
        let b = Blocker::new(Path::new("unused"));
        b.set_engine(Some(build(&[validate_list(LIST.as_bytes()).unwrap()])));
        b
    }

    #[test]
    fn known_lists_are_https_and_defaults_match_d021() {
        assert!(LISTS.iter().all(|l| l.url.starts_with("https://")));
        assert_eq!(default_lists(), ["easylist", "easyprivacy", "polish"]);
        assert!(list("nope").is_err());
    }

    #[test]
    fn validates_list_text() {
        assert!(validate_list(LIST.as_bytes()).is_ok());
        assert!(validate_list(b"<!doctype html><html>not found</html>").is_err());
        assert!(validate_list(&[0xff, 0xfe, 0x00]).is_err());
        assert!(validate_list(b"one\ntwo").is_err());
        assert!(matches!(validate_list(&vec![b'!'; MAX_LIST_BYTES + 1]), Err(AdblockError::TooLarge)));
        assert_eq!(rule_count(LIST), 7);
    }

    #[test]
    fn blocks_requests_with_exceptions_and_party() {
        let b = engine();
        assert!(b.should_block("https://ads.example/a.js", "https://news.example/", "script"));
        assert!(!b.should_block("https://ads.example/allowed.js", "https://news.example/", "script"), "exception");
        assert!(b.should_block("https://tracker.example/p.gif", "https://news.example/", "image"));
        assert!(!b.should_block("https://tracker.example/p.gif", "https://tracker.example/", "image"), "first party");
        assert!(!b.should_block("https://news.example/app.js", "https://news.example/", "script"));
        assert!(
            !Blocker::new(Path::new("x")).should_block("https://ads.example/", "https://a/", "script"),
            "no engine"
        );
    }

    #[test]
    fn cosmetics_specific_generic_and_exceptions() {
        let b = engine();
        let c = b.page_cosmetics("https://example.com/page");
        assert!(c.hide.contains(&".banner-ad".to_string()), "{:?}", c.hide);
        assert!(c.hide.iter().any(|s| s.contains("sponsor")), "generic non-class rule: {:?}", c.hide);
        assert_eq!(b.generic_selectors(&["generic-ad".into()], &[], &c.exceptions), [".generic-ad"]);
        let n = b.page_cosmetics("https://nova.test/");
        assert!(b.generic_selectors(&["generic-ad".into()], &[], &n.exceptions).is_empty(), "#@# exception");
    }

    #[test]
    fn hide_css_drops_anything_that_could_escape_the_rule() {
        let css = hide_css(&[
            ".ad".into(),
            "div > .x".into(),
            "a{color:red}".into(),
            "x</style><script>".into(),
            "@import".into(),
        ]);
        assert_eq!(css, ".ad,div > .x{display:none!important}\n");
        assert_eq!(hide_css(&[]), "");
    }

    #[test]
    fn store_rebuild_and_cached_load() {
        let dir = std::env::temp_dir().join(format!("nova-adblock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let b = Blocker::new(&dir);
        assert!(!b.load(&default_lists()).unwrap(), "nothing downloaded yet");
        b.store_list("easylist", LIST).unwrap();
        assert!(b.store_list("evil", LIST).is_err());
        assert!(b.rebuild(&default_lists()).unwrap());
        assert!(b.should_block("https://ads.example/a.js", "https://n.example/", "script"));
        let again = Blocker::new(&dir);
        assert!(again.load(&["easylist".into()]).unwrap(), "from engine.bin");
        assert!(again.should_block("https://ads.example/a.js", "https://n.example/", "script"));
        let st = again.status(&["easylist".into()]);
        assert!(st.iter().any(|s| s.id == "easylist" && s.enabled && s.rules == 7 && s.updated_at.is_some()));
        std::fs::remove_dir_all(dir).ok();
    }

    /// Matching speed with the real downloaded lists. Run with
    /// `NOVA_ADBLOCK_DIR=<data>/AdBlock cargo test -p nova-adblock --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_real_lists() {
        let dir = std::env::var("NOVA_ADBLOCK_DIR").expect("NOVA_ADBLOCK_DIR");
        let b = Blocker::new(Path::new(&dir));
        let ids: Vec<String> = default_lists();
        let t = std::time::Instant::now();
        assert!(b.load(&ids).unwrap());
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;
        let page = "https://news.example.com/article";
        let urls = [
            ("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js", "script"),
            ("https://www.googletagmanager.com/gtm.js?id=GTM-XXXX", "script"),
            ("https://news.example.com/style.css", "stylesheet"),
            ("https://upload.wikimedia.org/wikipedia/commons/a/a9/Example.jpg", "image"),
            ("https://cdn.jsdelivr.net/npm/vue@3/dist/vue.global.js", "script"),
            ("https://fonts.gstatic.com/s/roboto/v30/font.woff2", "font"),
        ];
        let t = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..5000 {
            for (u, k) in urls {
                n += b.should_block(u, page, k) as u32;
            }
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / (5000.0 * urls.len() as f64);
        println!("engine load {load_ms:.1} ms, matching {us:.2} us/request, blocked {n}");
    }
}
