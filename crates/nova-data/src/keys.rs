//! Keyboard shortcuts the user can change (D-028). A binding is a chord string such as `Ctrl+Shift+KeyT`
//! (modifiers in the order Ctrl, Shift, Alt, then a physical key code as in `KeyboardEvent.code`).
//!
//! Only the single-chord commands are remappable. The numbered ones (Ctrl+1..9 tabs, Ctrl+Alt+1..9 workspaces)
//! and the keys WebView2 handles itself (reload, back, find, zoom, devtools) stay fixed, and so do the editing
//! keys every text field relies on: those are reserved and cannot be taken.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{DataError, Result};

/// Overrides, one per command: empty = the default chords, `none` = off, otherwise one chord.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct KeyBindings {
    pub new_tab: String,
    pub close_tab: String,
    pub reopen_closed_tab: String,
    pub next_tab: String,
    pub previous_tab: String,
    pub focus_address: String,
    pub bookmark: String,
    pub history: String,
    pub search_tabs: String,
    pub passwords: String,
    pub palette: String,
    pub downloads: String,
    pub reader: String,
    pub focus_mode: String,
}

/// The value that turns a command's shortcut off.
pub const OFF: &str = "none";

/// Remappable commands with their default chords (the first one is the one shown). Must match the engine's
/// `shortcut_for` and the UI's `shortcuts.ts`; a test in the app crate checks the engine side.
pub const DEFAULTS: [(&str, &[&str]); 14] = [
    ("newTab", &["Ctrl+KeyT"]),
    ("closeTab", &["Ctrl+KeyW"]),
    ("reopenClosedTab", &["Ctrl+Shift+KeyT"]),
    ("nextTab", &["Ctrl+Tab"]),
    ("previousTab", &["Ctrl+Shift+Tab"]),
    ("focusAddress", &["Ctrl+KeyL", "Alt+KeyD", "F6"]),
    ("bookmark", &["Ctrl+KeyD"]),
    ("history", &["Ctrl+KeyH"]),
    ("searchTabs", &["Ctrl+Shift+KeyA"]),
    ("passwords", &["Ctrl+Shift+KeyL"]),
    ("palette", &["Ctrl+KeyK"]),
    ("downloads", &["Ctrl+KeyJ"]),
    ("reader", &["F9"]),
    ("focusMode", &["Ctrl+Shift+KeyF"]),
];

/// Chords that stay with text fields, pages and WebView2 (editing, find, print, reload, devtools, …).
const RESERVED: [&str; 17] = [
    "Ctrl+KeyA",
    "Ctrl+KeyC",
    "Ctrl+KeyV",
    "Ctrl+KeyX",
    "Ctrl+KeyZ",
    "Ctrl+KeyY",
    "Ctrl+Shift+KeyZ",
    "Ctrl+KeyF",
    "Ctrl+KeyR",
    "Ctrl+KeyP",
    "Ctrl+KeyS",
    "Ctrl+KeyG",
    "Ctrl+Shift+KeyI",
    "F5",
    "F7",
    "F12",
    "Alt+F4",
];

/// A parsed chord. `key` is a code: `KeyA`..`KeyZ`, `Digit0`..`Digit9`, `F1`..`F12` or `Tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: String,
}

impl Chord {
    pub fn parse(s: &str) -> Option<Chord> {
        let mut parts: Vec<&str> = s.split('+').collect();
        let key = parts.pop()?.to_string();
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        let mut order = 0;
        for p in parts {
            // Modifiers once each, in the canonical order, so one chord has one spelling.
            let (flag, rank) = match p {
                "Ctrl" => (&mut ctrl, 1),
                "Shift" => (&mut shift, 2),
                "Alt" => (&mut alt, 3),
                _ => return None,
            };
            if rank <= order {
                return None;
            }
            order = rank;
            *flag = true;
        }
        let valid_key = matches!(key.strip_prefix("Key"), Some(c) if c.len() == 1 && c.as_bytes()[0].is_ascii_uppercase())
            || matches!(key.strip_prefix("Digit"), Some(d) if d.len() == 1 && d.as_bytes()[0].is_ascii_digit())
            || key == "Tab"
            || function_number(&key).is_some();
        valid_key.then_some(Chord { ctrl, shift, alt, key })
    }

    /// The Windows virtual-key code of the key.
    pub fn vk(&self) -> u32 {
        if let Some(n) = function_number(&self.key) {
            return 0x6F + n;
        }
        match self.key.as_str() {
            "Tab" => 0x09,
            k => u32::from(*k.as_bytes().last().unwrap_or(&0)),
        }
    }

    /// Problems that make a chord unusable, as a short reason; None when it can be used.
    fn problem(&self, text: &str) -> Option<&'static str> {
        if self.ctrl && self.alt {
            // On Polish (and many other) layouts Ctrl+Alt is AltGr, which types characters such as ą and @.
            return Some("Ctrl+Alt is AltGr on many keyboards");
        }
        if function_number(&self.key).is_none() && !self.ctrl && !self.alt {
            return Some("needs Ctrl or Alt");
        }
        if self.key.starts_with("Digit") && (self.ctrl || self.alt) && !self.shift {
            return Some("Ctrl+digit selects tabs");
        }
        if RESERVED.contains(&text) {
            return Some("reserved for text editing or the page");
        }
        None
    }
}

fn function_number(key: &str) -> Option<u32> {
    key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n))
}

impl KeyBindings {
    fn get(&self, id: &str) -> &str {
        match id {
            "newTab" => &self.new_tab,
            "closeTab" => &self.close_tab,
            "reopenClosedTab" => &self.reopen_closed_tab,
            "nextTab" => &self.next_tab,
            "previousTab" => &self.previous_tab,
            "focusAddress" => &self.focus_address,
            "bookmark" => &self.bookmark,
            "history" => &self.history,
            "searchTabs" => &self.search_tabs,
            "passwords" => &self.passwords,
            "palette" => &self.palette,
            "downloads" => &self.downloads,
            "reader" => &self.reader,
            "focusMode" => &self.focus_mode,
            _ => "",
        }
    }

    /// The chords that trigger each command: overrides where set, defaults elsewhere.
    pub fn effective(&self) -> Vec<(&'static str, Vec<String>)> {
        DEFAULTS
            .iter()
            .map(|(id, defaults)| {
                let chords = match self.get(id) {
                    "" => defaults.iter().map(|c| c.to_string()).collect(),
                    OFF => Vec::new(),
                    c => vec![c.to_string()],
                };
                (*id, chords)
            })
            .collect()
    }

    /// Only the overridden commands: `(id, Some(chord))` for a new chord, `(id, None)` for off.
    pub fn overrides(&self) -> Vec<(&'static str, Option<Chord>)> {
        DEFAULTS
            .iter()
            .filter_map(|(id, _)| match self.get(id) {
                "" => None,
                OFF => Some((*id, None)),
                c => Some((*id, Chord::parse(c))),
            })
            .collect()
    }

    pub fn validate(&self) -> Result<()> {
        let mut seen: Vec<(String, &str)> = Vec::new();
        for (id, _) in DEFAULTS {
            let value = self.get(id);
            if value.is_empty() || value == OFF {
                continue;
            }
            let field = format!("keys.{id}");
            let Some(chord) = Chord::parse(value) else {
                return Err(DataError::invalid(&field, "a shortcut such as Ctrl+Shift+KeyT"));
            };
            if let Some(why) = chord.problem(value) {
                return Err(DataError::invalid(&field, why));
            }
        }
        for (id, chords) in self.effective() {
            for c in chords {
                if let Some((_, other)) = seen.iter().find(|(s, _)| *s == c) {
                    return Err(DataError::invalid(&format!("keys.{id}"), format!("{c} is already used by {other}")));
                }
                seen.push((c, id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_canonical_chords_only() {
        let c = Chord::parse("Ctrl+Shift+KeyT").unwrap();
        assert!(c.ctrl && c.shift && !c.alt);
        assert_eq!(c.vk(), u32::from(b'T'));
        assert_eq!(Chord::parse("F9").unwrap().vk(), 0x78);
        assert_eq!(Chord::parse("Ctrl+Tab").unwrap().vk(), 0x09);
        assert_eq!(Chord::parse("Alt+Digit3").unwrap().vk(), u32::from(b'3'));
        for bad in [
            "Shift+Ctrl+KeyT",
            "Ctrl+Ctrl+KeyT",
            "Ctrl+Keyt",
            "Ctrl+KeyTT",
            "Win+KeyT",
            "F13",
            "Ctrl+",
            "",
            "Ctrl+Space",
        ] {
            assert!(Chord::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn defaults_are_valid_and_unique() {
        assert!(KeyBindings::default().validate().is_ok());
        for (_, chords) in DEFAULTS {
            for c in chords {
                let chord = Chord::parse(c).unwrap();
                assert!(chord.problem(c).is_none(), "{c}");
            }
        }
    }

    #[test]
    fn rejects_conflicts_reserved_and_unsafe_chords() {
        let with = |f: fn(&mut KeyBindings)| {
            let mut k = KeyBindings::default();
            f(&mut k);
            k.validate()
        };
        assert!(with(|k| k.palette = "Ctrl+KeyT".into()).is_err(), "taken by newTab");
        assert!(
            with(|k| {
                k.palette = "Ctrl+KeyT".into();
                k.new_tab = "Ctrl+KeyN".into();
            })
            .is_ok(),
            "a swap is fine"
        );
        assert!(with(|k| k.new_tab = OFF.into()).is_ok());
        assert!(with(|k| k.palette = "Ctrl+KeyC".into()).is_err(), "copy");
        assert!(with(|k| k.palette = "Ctrl+Alt+KeyK".into()).is_err(), "AltGr");
        assert!(with(|k| k.palette = "KeyK".into()).is_err(), "plain letter");
        assert!(with(|k| k.palette = "Shift+KeyK".into()).is_err());
        assert!(with(|k| k.palette = "Ctrl+Digit4".into()).is_err());
        assert!(with(|k| k.palette = "Ctrl+Shift+Digit4".into()).is_ok());
        assert!(with(|k| k.palette = "F2".into()).is_ok());
        assert!(with(|k| k.palette = "F5".into()).is_err());
        assert!(with(|k| k.palette = "nonsense".into()).is_err());

        let mut k = KeyBindings { focus_address: "Ctrl+KeyE".into(), ..Default::default() };
        let eff = k.effective();
        assert_eq!(eff.iter().find(|(id, _)| *id == "focusAddress").unwrap().1, vec!["Ctrl+KeyE".to_string()]);
        k.reader = OFF.into();
        assert_eq!(k.overrides().len(), 2);
        assert!(k.overrides().iter().any(|(id, c)| *id == "reader" && c.is_none()));
    }
}
