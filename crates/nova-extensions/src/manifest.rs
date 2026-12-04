//! `manifest.json` reading: name (with `_locales`), version, icons, popup, update URL and a permission summary
//! for the consent screen (D-022).

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::{ExtError, Result};

/// What an extension may do, grouped for the consent screen. The UI words them (Polish).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Permission {
    /// Read and change all sites (`<all_urls>`, `*://*/*`, broad content scripts).
    AllSites,
    /// Read and change listed sites (see `Manifest::sites`).
    SomeSites,
    Tabs,
    History,
    Bookmarks,
    Downloads,
    Cookies,
    /// Block or change network requests (`declarativeNetRequest`, `webRequest`).
    Requests,
    Clipboard,
    Notifications,
    Storage,
    Scripting,
    /// Talk to programs on the computer (`nativeMessaging`).
    NativeMessaging,
    Debugger,
    Management,
    Privacy,
    Proxy,
    Geolocation,
    SidePanel,
    /// Everything else the manifest asks for (listed in `Manifest::other_permissions`).
    Other,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub manifest_version: u32,
    /// Popup page of the toolbar button, relative to the extension root.
    pub popup: Option<String>,
    /// Best icon for 32 px, relative path.
    pub icon: Option<String>,
    pub update_url: Option<String>,
    pub permissions: Vec<Permission>,
    /// Hosts the extension asks for when not all sites (e.g. "*.example.com").
    pub sites: Vec<String>,
    pub other_permissions: Vec<String>,
}

fn localized(root: &Path, m: &Value, s: &str) -> String {
    let Some(key) = s.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) else { return s.to_string() };
    let mut langs = vec!["pl".to_string()];
    if let Some(d) = m["default_locale"].as_str() {
        langs.push(d.to_string());
    }
    langs.push("en".into());
    for l in langs {
        let Ok(raw) = std::fs::read_to_string(root.join("_locales").join(&l).join("messages.json")) else { continue };
        let Ok(msgs) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else { continue };
        // Message keys are case-insensitive.
        if let Some(obj) = msgs.as_object() {
            if let Some((_, v)) = obj.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
                if let Some(t) = v["message"].as_str() {
                    return t.to_string();
                }
            }
        }
    }
    key.to_string()
}

fn best_icon(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_string());
    }
    let obj = v.as_object()?;
    let mut sizes: Vec<(u32, &str)> = obj.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_str()?))).collect();
    sizes.sort_by_key(|(s, _)| (*s < 32, s.abs_diff(32)));
    sizes.first().map(|(_, p)| p.to_string())
}

fn is_all_sites(p: &str) -> bool {
    matches!(p, "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" | "*://*/" | "https://*/" | "http://*/")
}

/// Host part of a match pattern, for the consent screen ("*.example.com").
fn pattern_host(p: &str) -> Option<String> {
    let (_, rest) = p.split_once("://")?;
    let host = rest.split('/').next()?;
    (!host.is_empty() && host != "*").then(|| host.to_string())
}

/// Reads `manifest.json` from an unpacked extension.
pub fn read_manifest(root: &Path) -> Result<Manifest> {
    let raw = std::fs::read_to_string(root.join("manifest.json")).map_err(|e| ExtError::Manifest(e.to_string()))?;
    let m: Value =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| ExtError::Manifest(e.to_string()))?;
    let mv = m["manifest_version"].as_u64().unwrap_or(0) as u32;
    if mv != 3 {
        return Err(ExtError::Unsupported(format!("manifest version {mv} (only Manifest V3 runs in this engine)")));
    }
    let name = localized(root, &m, m["name"].as_str().unwrap_or(""));
    let version = m["version"].as_str().unwrap_or("").to_string();
    if name.trim().is_empty() || version.is_empty() {
        return Err(ExtError::Manifest("name and version are required".into()));
    }
    let action = &m["action"];
    let mut perms = BTreeSet::new();
    let mut sites = BTreeSet::new();
    let mut other = BTreeSet::new();
    let mut host = |p: &str, perms: &mut BTreeSet<Permission>| {
        if is_all_sites(p) {
            perms.insert(Permission::AllSites);
        } else if let Some(h) = pattern_host(p) {
            sites.insert(h);
        }
    };
    let strings = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(str::to_string).collect::<Vec<_>>())
            .unwrap_or_default()
    };
    for p in strings(&m["host_permissions"]) {
        host(&p, &mut perms);
    }
    for cs in m["content_scripts"].as_array().into_iter().flatten() {
        for p in strings(&cs["matches"]) {
            host(&p, &mut perms);
        }
    }
    for p in strings(&m["permissions"]) {
        let k = match p.as_str() {
            "tabs" | "activeTab" | "tabGroups" => Some(Permission::Tabs),
            "history" | "topSites" | "sessions" => Some(Permission::History),
            "bookmarks" | "readingList" => Some(Permission::Bookmarks),
            "downloads" | "downloads.open" => Some(Permission::Downloads),
            "cookies" | "browsingData" => Some(Permission::Cookies),
            "declarativeNetRequest"
            | "declarativeNetRequestWithHostAccess"
            | "declarativeNetRequestFeedback"
            | "webRequest"
            | "webRequestBlocking"
            | "webNavigation" => Some(Permission::Requests),
            "clipboardRead" | "clipboardWrite" => Some(Permission::Clipboard),
            "notifications" => Some(Permission::Notifications),
            "storage" | "unlimitedStorage" => Some(Permission::Storage),
            "scripting" | "userScripts" => Some(Permission::Scripting),
            "nativeMessaging" => Some(Permission::NativeMessaging),
            "debugger" => Some(Permission::Debugger),
            "management" => Some(Permission::Management),
            "privacy" => Some(Permission::Privacy),
            "proxy" => Some(Permission::Proxy),
            "geolocation" => Some(Permission::Geolocation),
            "sidePanel" => Some(Permission::SidePanel),
            // Harmless or internal: no line on the consent screen.
            "alarms" | "contextMenus" | "idle" | "offscreen" | "runtime" | "i18n" | "commands" | "power"
            | "fontSettings" | "tts" | "search" | "contentSettings" | "favicon" => None,
            p if p.contains("://") || p == "<all_urls>" => {
                host(p, &mut perms); // MV2-style host in "permissions"
                None
            }
            _ => {
                other.insert(p.clone());
                Some(Permission::Other)
            }
        };
        if let Some(k) = k {
            perms.insert(k);
        }
    }
    if !sites.is_empty() && !perms.contains(&Permission::AllSites) {
        perms.insert(Permission::SomeSites);
    }
    if perms.contains(&Permission::AllSites) {
        sites.clear();
    }
    let rel = |s: Option<String>| s.map(|p| p.trim_start_matches('/').to_string()).filter(|p| !p.contains(".."));
    Ok(Manifest {
        name,
        version,
        description: localized(root, &m, m["description"].as_str().unwrap_or("")),
        manifest_version: mv,
        popup: rel(action["default_popup"].as_str().map(str::to_string)),
        icon: rel(best_icon(&action["default_icon"]).or_else(|| best_icon(&m["icons"]))),
        update_url: m["update_url"].as_str().map(str::to_string),
        permissions: perms.into_iter().collect(),
        sites: sites.into_iter().collect(),
        other_permissions: other.into_iter().collect(),
    })
}

/// Permissions in `new` that `old` did not have (an update asking for more needs consent again).
pub fn added_permissions(old: &Manifest, new: &Manifest) -> Vec<Permission> {
    let mut out: Vec<Permission> = new.permissions.iter().filter(|p| !old.permissions.contains(p)).copied().collect();
    let new_sites = new.sites.iter().any(|s| !old.sites.contains(s));
    if !old.permissions.contains(&Permission::AllSites) && new_sites && !out.contains(&Permission::SomeSites) {
        out.push(Permission::SomeSites);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, manifest: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
    }

    #[test]
    fn reads_permissions_names_and_icons() {
        let d = std::env::temp_dir().join(format!("nova-ext-m-{}", std::process::id()));
        write(
            &d,
            r#"{"manifest_version":3,"name":"__MSG_appName__","version":"1.2.3","default_locale":"en",
            "action":{"default_popup":"popup.html","default_icon":{"16":"i16.png","32":"i32.png","128":"i128.png"}},
            "permissions":["storage","tabs","alarms","declarativeNetRequest","weirdThing"],
            "host_permissions":["https://*.example.com/*"],
            "content_scripts":[{"matches":["https://news.example/*"],"js":["c.js"]}],
            "update_url":"https://clients2.google.com/service/update2/crx"}"#,
        );
        std::fs::create_dir_all(d.join("_locales/en")).unwrap();
        std::fs::write(d.join("_locales/en/messages.json"), r#"{"appname":{"message":"Test Ext"}}"#).unwrap();
        let m = read_manifest(&d).unwrap();
        assert_eq!(m.name, "Test Ext");
        assert_eq!(m.popup.as_deref(), Some("popup.html"));
        assert_eq!(m.icon.as_deref(), Some("i32.png"));
        assert_eq!(m.sites, vec!["*.example.com", "news.example"]);
        assert!(m.permissions.contains(&Permission::SomeSites));
        assert!(!m.permissions.contains(&Permission::AllSites));
        assert!(m.permissions.contains(&Permission::Requests));
        assert_eq!(m.other_permissions, vec!["weirdThing"]);

        write(
            &d,
            r#"{"manifest_version":3,"name":"X","version":"2","content_scripts":[{"matches":["<all_urls>"]}],"permissions":["storage"]}"#,
        );
        let n = read_manifest(&d).unwrap();
        assert!(n.permissions.contains(&Permission::AllSites));
        assert!(added_permissions(&m, &n).contains(&Permission::AllSites));
        assert!(added_permissions(&n, &n).is_empty());

        write(&d, r#"{"manifest_version":2,"name":"Old","version":"1"}"#);
        assert!(matches!(read_manifest(&d), Err(ExtError::Unsupported(_))));
        let _ = std::fs::remove_dir_all(&d);
    }
}
