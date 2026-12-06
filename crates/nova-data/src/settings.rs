//! Typed application settings stored as one JSON document (key `app`) with a schema version.
//!
//! * Loading tolerates missing fields (defaults fill them) and unknown fields (ignored), so older and
//!   newer stored documents both load.
//! * Updates are JSON merge patches. A patch may only touch known keys, and the merged result must
//!   pass validation before anything is written.

use nova_storage::{rusqlite::params, Database};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::{is_hex_color, now_unix, DataError, Result};

/// 2: the default look became the top bar with a hidden sidebar (D-031); see `migrate`.
pub const SETTINGS_SCHEMA_VERSION: u32 = 2;
const KEY: &str = "app";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Settings {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub sidebar: SidebarSettings,
    pub search: SearchSettings,
    pub startup: StartupSettings,
    pub updates: UpdateSettings,
    pub privacy: PrivacySettings,
    pub vault: VaultSettings,
    pub adblock: AdblockSettings,
    pub performance: PerformanceSettings,
    pub toolbar: ToolbarSettings,
    pub new_tab: NewTabSettings,
    /// Placement of the interface parts (D-027).
    pub arrangement: Arrangement,
    /// User CSS for NOVA's own interface (D-027).
    pub advanced: AdvancedSettings,
    /// Changed keyboard shortcuts (D-028).
    pub keys: crate::keys::KeyBindings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Theme {
    Dark,
    Light,
    System,
}

/// Main window layout (D-013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Layout {
    /// Navigation, address bar and tabs in the sidebar.
    Vertical,
    /// Tabs in the sidebar, navigation and address bar in a top bar.
    TopBar,
    /// Tabs in a strip across the top of the window, the top bar under them, no sidebar (D-035).
    Tabs,
}

/// Where the window's caption buttons sit in the vertical layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CaptionPlacement {
    /// A 32 px strip above the page (Windows convention).
    AbovePage,
    /// The top row of the sidebar (page keeps full height).
    Sidebar,
}

/// How the window's caption buttons look (D-029).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CaptionStyle {
    /// Windows 11 buttons: minimize, maximize, close, in the right corner.
    Windows,
    /// Three coloured dots (close, minimize, maximize), on the left.
    Mac,
}

/// The easing of NOVA's own animations (D-029).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Motion {
    /// Quick start, soft stop.
    Smooth,
    /// A small overshoot, as with a spring.
    Spring,
}

/// Window background behind the browser chrome (pages are always opaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Backdrop {
    /// Windows 11 Mica: a tint of the desktop wallpaper shows through the sidebar.
    Mica,
    /// Mica Alt (DWM "tabbed"): a stronger wallpaper colour (D-023).
    MicaAlt,
    /// Acrylic (DWM "transient"): blurred see-through background (D-023).
    Acrylic,
    /// Plain theme colour.
    Solid,
}

/// Built-in colour themes (D-023); `Custom` uses [`CustomTheme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ThemePreset {
    Halpha,
    Graphite,
    Forest,
    Ocean,
    Paper,
    Contrast,
    Custom,
}

/// Five base colours of a user theme (`#rrggbb`); the UI derives the rest of the palette. Light or dark follows the
/// background. The accent comes from `Appearance::accent_color`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct CustomTheme {
    pub name: String,
    pub background: String,
    pub surface: String,
    pub line: String,
    pub text: String,
    pub muted: String,
}

impl Default for CustomTheme {
    fn default() -> Self {
        Self {
            name: "Mój motyw".into(),
            background: "#18202b".into(),
            surface: "#232d3b".into(),
            line: "#2b3646".into(),
            text: "#e6eaf0".into(),
            muted: "#8b97a9".into(),
        }
    }
}

impl CustomTheme {
    pub fn validate(&self) -> Result<()> {
        let n = self.name.trim().chars().count();
        if n == 0 || n > 40 {
            return Err(DataError::invalid("appearance.customTheme.name", "1–40 characters"));
        }
        for c in [&self.background, &self.surface, &self.line, &self.text, &self.muted] {
            if !is_hex_color(c) {
                return Err(DataError::invalid("appearance.customTheme", "expected #rrggbb colours"));
            }
        }
        Ok(())
    }

    /// Light background (relative luminance above the midpoint)?
    pub fn is_light(&self) -> bool {
        luminance(&self.background) > 0.4
    }
}

/// WCAG relative luminance of `#rrggbb` (0 for malformed input).
pub fn luminance(hex: &str) -> f64 {
    let Some(h) = hex.strip_prefix('#').filter(|h| h.len() == 6) else { return 0.0 };
    let ch = |i: usize| {
        let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(0) + 0.7152 * ch(2) + 0.0722 * ch(4)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TabDensity {
    /// 34 px rows.
    Comfortable,
    /// 28 px rows.
    Compact,
}

/// How the active tab is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum TabStyle {
    /// Filled background with the glowing marker (D-013).
    Filled,
    Outline,
    /// Marker only.
    Minimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum AnimationSpeed {
    Normal,
    Fast,
    /// Twice the normal duration (D-027).
    Slow,
}

/// What fills the window behind the sidebar and bars (D-027).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChromeFill {
    /// The theme colour (over the backdrop).
    Theme,
    /// A soft gradient from the accent colour.
    Gradient,
    /// The picked image (`ui-background` in the data folder), dimmed by `image_dim`.
    Image,
}

/// Switch between light and dark at fixed times of day (D-027).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ThemeSchedule {
    pub enabled: bool,
    /// `HH:MM`, local time.
    pub light_from: String,
    pub dark_from: String,
}

impl Default for ThemeSchedule {
    fn default() -> Self {
        Self { enabled: false, light_from: "07:00".into(), dark_from: "19:00".into() }
    }
}

fn is_hh_mm(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && s[..2].parse::<u8>().is_ok_and(|h| h < 24 && b[0].is_ascii_digit() && b[1].is_ascii_digit())
        && s[3..].parse::<u8>().is_ok_and(|m| m < 60 && b[3].is_ascii_digit() && b[4].is_ascii_digit())
}

/// Which side of the window the sidebar sits on (D-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SidebarSide {
    Left,
    Right,
}

/// Corner rounding of tabs, fields and panels (D-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Corners {
    Sharp,
    Normal,
    Round,
}

/// Typeface of NOVA's own interface (pages keep theirs). Only fonts that ship with Windows 11 (D-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiFont {
    /// Segoe UI Variable.
    System,
    /// Bahnschrift.
    Narrow,
    /// Georgia.
    Serif,
    /// Cascadia Mono / Consolas.
    Mono,
}

/// Interface text size (D-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum UiTextSize {
    Small,
    Normal,
    Large,
}

/// When a tab shows its close button (D-026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum CloseButton {
    /// On the hovered and the active tab.
    Hover,
    Always,
    /// Never (close with the middle button, Ctrl+W or the tab menu).
    Never,
}

pub const TINT_MAX: u32 = 90;
pub const PAGE_GAP_MAX: u32 = 24;
/// Blur of the background image, logical pixels (D-035).
pub const IMAGE_BLUR_MAX: u32 = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Appearance {
    pub theme: Theme,
    /// `#rrggbb`
    pub accent_color: String,
    pub animations: bool,
    pub layout: Layout,
    pub caption_placement: CaptionPlacement,
    pub backdrop: Backdrop,
    /// Colour theme (D-023). `theme` still picks the light or dark variant of a preset.
    pub preset: ThemePreset,
    pub custom_theme: CustomTheme,
    /// Use `accent_color` instead of the preset's own accent (always on for the custom theme).
    pub custom_accent: bool,
    /// How much of the theme colour covers a see-through backdrop, percent `0..=TINT_MAX`.
    pub tint: u32,
    pub tab_density: TabDensity,
    pub tab_style: TabStyle,
    pub animation_speed: AnimationSpeed,
    pub sidebar_side: SidebarSide,
    pub corners: Corners,
    pub font: UiFont,
    pub text_size: UiTextSize,
    pub close_button: CloseButton,
    /// Any installed font for the interface; empty = `font` (D-027).
    pub font_family: String,
    /// Bolder interface text.
    pub bold: bool,
    /// Shadows under panels and menus.
    pub shadows: bool,
    pub chrome_fill: ChromeFill,
    /// How much the theme colour covers the background image, percent `0..=TINT_MAX`.
    pub image_dim: u32,
    pub schedule: ThemeSchedule,
    /// The accent follows the colour of the active workspace (D-028).
    pub workspace_accent: bool,
    pub caption_style: CaptionStyle,
    pub motion: Motion,
    /// Space between the page and the window chrome, logical pixels `0..=PAGE_GAP_MAX` (D-029).
    pub page_gap: u32,
    /// Blur of the background image, logical pixels `0..=IMAGE_BLUR_MAX` (D-035).
    pub image_blur: u32,
    /// How much of the background image shows through the bars, percent `10..=100` (D-035).
    pub image_opacity: u32,
}

impl Appearance {
    /// Light or dark as shown: the custom theme decides by its background; `System` stays system.
    pub fn effective_theme(&self) -> Theme {
        match self.preset {
            ThemePreset::Custom if self.custom_theme.is_light() => Theme::Light,
            ThemePreset::Custom => Theme::Dark,
            _ => self.theme,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct SidebarSettings {
    /// Logical pixels, `SIDEBAR_MIN..=SIDEBAR_MAX`.
    pub width: u32,
    pub collapsed: bool,
    /// Hidden until the pointer reaches the window edge, then shown above the page (D-029).
    pub auto_hide: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct SearchSettings {
    pub engine_name: String,
    /// `https://…{query}…`
    pub url_template: String,
    /// Search shortcuts typed before the query, e.g. `yt koty` (D-029).
    pub keywords: Vec<SearchKeyword>,
}

/// A search shortcut: `keyword query` (or `!keyword query`) in the address bar searches `url_template`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SearchKeyword {
    /// Lowercase letters and digits, 1–`KEYWORD_MAX` characters.
    pub keyword: String,
    pub name: String,
    /// `https://…{query}…`
    pub url_template: String,
}

pub const KEYWORD_MAX: usize = 12;
pub const KEYWORDS_MAX: usize = 40;

fn keyword(keyword: &str, name: &str, url_template: &str) -> SearchKeyword {
    SearchKeyword { keyword: keyword.into(), name: name.into(), url_template: url_template.into() }
}

impl SearchSettings {
    /// The search shortcut that `input` starts with, and the rest of the text: `("yt", "koty")` for `yt koty`.
    pub fn keyword_query<'a>(&'a self, input: &'a str) -> Option<(&'a SearchKeyword, &'a str)> {
        let text = input.trim();
        let (first, rest) = text.split_once(char::is_whitespace)?;
        let first = first.strip_prefix('!').unwrap_or(first).to_lowercase();
        let rest = rest.trim();
        if rest.is_empty() {
            return None;
        }
        self.keywords.iter().find(|k| k.keyword == first).map(|k| (k, rest))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct StartupSettings {
    pub restore_session: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct PrivacySettings {
    pub block_third_party_cookies: bool,
    pub send_do_not_track: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct VaultSettings {
    /// Lock the password vault after this many minutes without keyboard or mouse input (D-020).
    pub autolock_minutes: u32,
}

impl Default for VaultSettings {
    fn default() -> Self {
        Self { autolock_minutes: 15 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct AdblockSettings {
    /// Block ads and trackers (D-021). On by default.
    pub enabled: bool,
    /// Ids of enabled filter lists (known ids are defined in `nova-adblock`).
    pub lists: Vec<String>,
}

impl Default for AdblockSettings {
    fn default() -> Self {
        Self { enabled: true, lists: vec!["easylist".into(), "easyprivacy".into(), "polish".into()] }
    }
}

/// Tab memory and CPU (D-025).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct PerformanceSettings {
    /// Pages kept loaded at most, the visible ones included (`LIVE_TABS_MIN..=LIVE_TABS_MAX`). Other tabs are
    /// unloaded and load again when opened.
    pub live_tabs: u32,
    /// Put a loaded tab to sleep (WebView2 suspend: no scripts or timers, memory trimmed) after it has been in the
    /// background this many minutes; 0 = never. Tabs playing sound stay awake.
    pub sleep_after_minutes: u32,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self { live_tabs: 4, sleep_after_minutes: 5 }
    }
}

/// Which buttons and sections are shown (D-026). Everything they open stays reachable from the command palette
/// (Ctrl+K) and keyboard shortcuts, so hiding a button never hides a feature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct ToolbarSettings {
    pub forward: bool,
    pub reload: bool,
    pub reader: bool,
    pub shield: bool,
    pub logins: bool,
    pub bookmark_star: bool,
    pub extensions: bool,
    pub tabs_label: bool,
    pub workspaces: bool,
    pub history: bool,
    pub downloads: bool,
    pub bookmarks: bool,
    pub passwords: bool,
    pub settings: bool,
    /// The bookmarks bar under the top bar (D-031).
    pub bookmarks_bar: bool,
}

impl Default for ToolbarSettings {
    fn default() -> Self {
        Self {
            forward: true,
            reload: true,
            reader: true,
            shield: true,
            logins: true,
            bookmark_star: true,
            extensions: true,
            tabs_label: true,
            workspaces: true,
            history: true,
            downloads: true,
            bookmarks: true,
            passwords: true,
            settings: true,
            bookmarks_bar: true,
        }
    }
}

/// Background of the new-tab page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum NewTabBackground {
    /// The theme's page colour.
    Theme,
    /// A soft gradient from the accent colour.
    Accent,
    /// `NewTabSettings::color`.
    Color,
    /// The background image picked in "Dostosuj" (D-035), with its blur and dimming.
    Image,
}

/// The new tab page's clock face (D-036).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClockStyle {
    Digital,
    Analog,
}

/// Where the new tab page's clock stands (D-036).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClockPlace {
    /// Above the greeting, in the middle.
    Center,
    /// The top left corner.
    TopLeft,
    /// The bottom left corner.
    BottomLeft,
    /// The bottom right corner.
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ClockSize {
    Small,
    Medium,
    Large,
}

/// The page shown in an empty tab (D-026).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct NewTabSettings {
    /// Heading; empty = no heading.
    pub greeting: String,
    pub clock: bool,
    /// How the clock is drawn and where (D-036).
    pub clock_style: ClockStyle,
    pub clock_place: ClockPlace,
    pub clock_size: ClockSize,
    pub clock_seconds: bool,
    /// The date under the clock.
    pub clock_date: bool,
    /// Tiles with the first bookmarks.
    pub shortcuts: bool,
    pub background: NewTabBackground,
    /// `#rrggbb`, used when `background` is `Color`.
    pub color: String,
    /// Cards below the tiles, in this order; each kind at most once (D-028).
    pub widgets: Vec<WidgetKind>,
    /// Columns of the card grid, 1–3.
    pub columns: u32,
}

/// A card on the new tab page (D-028). Everything is local: notes and tasks are stored in `nova.db`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WidgetKind {
    /// Pages visited last.
    Recent,
    /// Pages visited most often.
    Top,
    Notes,
    Todo,
    /// This month's calendar.
    Calendar,
    /// A search field (D-035).
    Search,
    /// An analog clock with the date (D-035).
    Clock,
    /// A countdown timer (D-035).
    Timer,
}

pub const WIDGET_KINDS: [WidgetKind; 8] = [
    WidgetKind::Recent,
    WidgetKind::Top,
    WidgetKind::Notes,
    WidgetKind::Todo,
    WidgetKind::Calendar,
    WidgetKind::Search,
    WidgetKind::Clock,
    WidgetKind::Timer,
];

impl Default for NewTabSettings {
    fn default() -> Self {
        Self {
            greeting: "Dokąd dziś?".into(),
            clock: false,
            clock_style: ClockStyle::Digital,
            clock_place: ClockPlace::Center,
            clock_size: ClockSize::Medium,
            clock_seconds: false,
            clock_date: true,
            shortcuts: true,
            background: NewTabBackground::Theme,
            color: "#22314a".into(),
            widgets: Vec::new(),
            columns: 2,
        }
    }
}

pub const GREETING_MAX: usize = 60;
pub const FONT_FAMILY_MAX: usize = 60;
pub const CUSTOM_CSS_MAX: usize = 64 * 1024;
pub const AUTO_COLLAPSE_MIN: u32 = 500;
pub const AUTO_COLLAPSE_MAX: u32 = 2000;

/// A part of the vertical sidebar; the order of these is user-defined (D-027).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SidebarBlock {
    /// Back, forward, reload (and the caption buttons when they sit in the sidebar).
    Navigation,
    Address,
    Tabs,
    Workspaces,
    /// Profile, panels, settings.
    Footer,
}

pub const SIDEBAR_BLOCKS: [SidebarBlock; 5] = [
    SidebarBlock::Navigation,
    SidebarBlock::Address,
    SidebarBlock::Tabs,
    SidebarBlock::Workspaces,
    SidebarBlock::Footer,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum BarPosition {
    Top,
    Bottom,
}

/// Placement of the interface parts (D-027). Every order keeps every part, so no layout can hide a basic function.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Arrangement {
    /// Top-to-bottom order of the vertical sidebar: each block exactly once.
    pub sidebar_order: Vec<SidebarBlock>,
    /// Where the top bar sits in the top-bar layout.
    pub bar_position: BarPosition,
    /// Collapse the sidebar to its rail while the window is narrower than this many pixels; 0 = never.
    pub auto_collapse_below: u32,
    /// Focus mode: the page fills the window, only a thin bar with the window buttons stays.
    pub focus_mode: bool,
}

impl Default for Arrangement {
    fn default() -> Self {
        Self {
            sidebar_order: SIDEBAR_BLOCKS.to_vec(),
            bar_position: BarPosition::Top,
            auto_collapse_below: 0,
            focus_mode: false,
        }
    }
}

/// User CSS applied to NOVA's own interface, never to web pages (D-027). The UI's content security policy keeps it
/// from loading anything from the network; safe mode (`--safe-mode`) turns it off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct AdvancedSettings {
    pub css_enabled: bool,
    pub custom_css: String,
}

// Kept explicit: user CSS is off until the user writes some.
#[allow(clippy::derivable_impls)]
impl Default for AdvancedSettings {
    fn default() -> Self {
        Self { css_enabled: false, custom_css: String::new() }
    }
}

pub const LIVE_TABS_MIN: u32 = 2;
pub const LIVE_TABS_MAX: u32 = 16;
pub const SLEEP_AFTER_MAX_MINUTES: u32 = 240;

pub const AUTOLOCK_MAX_MINUTES: u32 = 240;

pub const SIDEBAR_MIN: u32 = 180;
pub const SIDEBAR_MAX: u32 = 480;

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            appearance: Appearance::default(),
            sidebar: SidebarSettings::default(),
            search: SearchSettings::default(),
            startup: StartupSettings::default(),
            updates: UpdateSettings::default(),
            privacy: PrivacySettings::default(),
            vault: VaultSettings::default(),
            adblock: AdblockSettings::default(),
            performance: PerformanceSettings::default(),
            toolbar: ToolbarSettings::default(),
            new_tab: NewTabSettings::default(),
            arrangement: Arrangement::default(),
            advanced: AdvancedSettings::default(),
            keys: crate::keys::KeyBindings::default(),
        }
    }
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent_color: "#ff6b81".into(),
            animations: true,
            layout: Layout::TopBar,
            caption_placement: CaptionPlacement::AbovePage,
            backdrop: Backdrop::Mica,
            preset: ThemePreset::Halpha,
            custom_theme: CustomTheme::default(),
            custom_accent: false,
            tint: 45,
            tab_density: TabDensity::Comfortable,
            tab_style: TabStyle::Filled,
            animation_speed: AnimationSpeed::Normal,
            sidebar_side: SidebarSide::Left,
            corners: Corners::Normal,
            font: UiFont::System,
            text_size: UiTextSize::Normal,
            close_button: CloseButton::Hover,
            font_family: String::new(),
            bold: false,
            shadows: true,
            chrome_fill: ChromeFill::Theme,
            image_dim: 55,
            schedule: ThemeSchedule::default(),
            workspace_accent: false,
            caption_style: CaptionStyle::Windows,
            motion: Motion::Smooth,
            page_gap: 8,
            image_blur: 0,
            image_opacity: 100,
        }
    }
}
impl Default for SidebarSettings {
    fn default() -> Self {
        Self { width: 260, collapsed: false, auto_hide: true }
    }
}
impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            engine_name: "DuckDuckGo".into(),
            url_template: "https://duckduckgo.com/?q={query}".into(),
            keywords: vec![
                keyword("g", "Google", "https://www.google.com/search?q={query}"),
                keyword("d", "DuckDuckGo", "https://duckduckgo.com/?q={query}"),
                keyword("b", "Bing", "https://www.bing.com/search?q={query}"),
                keyword("yt", "YouTube", "https://www.youtube.com/results?search_query={query}"),
                keyword("w", "Wikipedia", "https://pl.wikipedia.org/w/index.php?search={query}"),
                keyword("gh", "GitHub", "https://github.com/search?q={query}"),
                keyword("m", "Mapy Google", "https://www.google.com/maps/search/{query}"),
                keyword("t", "Tłumacz Google", "https://translate.google.com/?sl=auto&tl=pl&text={query}"),
            ],
        }
    }
}
/// Update check (D-030): once a day NOVA asks GitHub for the number of the newest release. Nothing else is sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateSettings {
    pub check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { check: true }
    }
}

impl Default for StartupSettings {
    fn default() -> Self {
        Self { restore_session: true }
    }
}
// Kept explicit on purpose: privacy defaults are a product decision and should be visible here.
#[allow(clippy::derivable_impls)]
impl Default for PrivacySettings {
    fn default() -> Self {
        Self { block_third_party_cookies: false, send_do_not_track: false }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !is_hex_color(&self.appearance.accent_color) {
            return Err(DataError::invalid("appearance.accentColor", "expected #rrggbb"));
        }
        self.appearance.custom_theme.validate()?;
        if self.appearance.tint > TINT_MAX {
            return Err(DataError::invalid("appearance.tint", format!("must be 0–{TINT_MAX}")));
        }
        if !(SIDEBAR_MIN..=SIDEBAR_MAX).contains(&self.sidebar.width) {
            return Err(DataError::invalid("sidebar.width", format!("must be {SIDEBAR_MIN}–{SIDEBAR_MAX}")));
        }
        if !(1..=AUTOLOCK_MAX_MINUTES).contains(&self.vault.autolock_minutes) {
            return Err(DataError::invalid("vault.autolockMinutes", format!("must be 1–{AUTOLOCK_MAX_MINUTES}")));
        }
        if self.new_tab.greeting.chars().count() > GREETING_MAX || self.new_tab.greeting.chars().any(char::is_control) {
            return Err(DataError::invalid("newTab.greeting", format!("at most {GREETING_MAX} characters")));
        }
        if !is_hex_color(&self.new_tab.color) {
            return Err(DataError::invalid("newTab.color", "expected #rrggbb"));
        }
        let w = &self.new_tab.widgets;
        if (1..w.len()).any(|i| w[..i].contains(&w[i])) {
            return Err(DataError::invalid("newTab.widgets", "each card at most once"));
        }
        if !(1..=3).contains(&self.new_tab.columns) {
            return Err(DataError::invalid("newTab.columns", "must be 1–3"));
        }
        self.keys.validate()?;
        let a = &self.appearance;
        let family = a.font_family.trim();
        if family.chars().count() > FONT_FAMILY_MAX
            || !family.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
        {
            return Err(DataError::invalid("appearance.fontFamily", "a font name: letters, digits, spaces, - _ ."));
        }
        if a.page_gap > PAGE_GAP_MAX {
            return Err(DataError::invalid("appearance.pageGap", format!("must be 0–{PAGE_GAP_MAX}")));
        }
        if a.image_blur > IMAGE_BLUR_MAX {
            return Err(DataError::invalid("appearance.imageBlur", format!("must be 0–{IMAGE_BLUR_MAX}")));
        }
        if !(10..=100).contains(&a.image_opacity) {
            return Err(DataError::invalid("appearance.imageOpacity", "must be 10–100"));
        }
        if a.image_dim > TINT_MAX {
            return Err(DataError::invalid("appearance.imageDim", format!("must be 0–{TINT_MAX}")));
        }
        if !is_hh_mm(&a.schedule.light_from) || !is_hh_mm(&a.schedule.dark_from) {
            return Err(DataError::invalid("appearance.schedule", "times as HH:MM"));
        }
        if a.schedule.light_from == a.schedule.dark_from {
            return Err(DataError::invalid("appearance.schedule", "light and dark need different times"));
        }
        let ar = &self.arrangement;
        if ar.sidebar_order.len() != SIDEBAR_BLOCKS.len()
            || !SIDEBAR_BLOCKS.iter().all(|b| ar.sidebar_order.contains(b))
        {
            return Err(DataError::invalid("arrangement.sidebarOrder", "every sidebar part exactly once"));
        }
        if ar.auto_collapse_below != 0 && !(AUTO_COLLAPSE_MIN..=AUTO_COLLAPSE_MAX).contains(&ar.auto_collapse_below) {
            return Err(DataError::invalid(
                "arrangement.autoCollapseBelow",
                format!("0 or {AUTO_COLLAPSE_MIN}–{AUTO_COLLAPSE_MAX}"),
            ));
        }
        if self.advanced.custom_css.len() > CUSTOM_CSS_MAX {
            return Err(DataError::invalid("advanced.customCss", "at most 64 KB"));
        }
        let perf = &self.performance;
        if !(LIVE_TABS_MIN..=LIVE_TABS_MAX).contains(&perf.live_tabs) {
            return Err(DataError::invalid("performance.liveTabs", format!("must be {LIVE_TABS_MIN}–{LIVE_TABS_MAX}")));
        }
        if perf.sleep_after_minutes > SLEEP_AFTER_MAX_MINUTES {
            return Err(DataError::invalid(
                "performance.sleepAfterMinutes",
                format!("must be 0–{SLEEP_AFTER_MAX_MINUTES}"),
            ));
        }
        let l = &self.adblock.lists;
        let well_formed = |id: &String| {
            !id.is_empty()
                && id.len() <= 32
                && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        };
        if l.len() > 20 || !l.iter().all(well_formed) || (1..l.len()).any(|i| l[..i].contains(&l[i])) {
            return Err(DataError::invalid("adblock.lists", "list ids"));
        }
        let name = self.search.engine_name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(DataError::invalid("search.engineName", "1–40 characters"));
        }
        let t = &self.search.url_template;
        let parsed = url::Url::parse(&t.replace("{query}", "test"));
        if !t.contains("{query}") || !matches!(parsed.as_ref().map(|u| u.scheme()), Ok("https")) {
            return Err(DataError::invalid("search.urlTemplate", "must be an https URL containing {query}"));
        }
        let kw = &self.search.keywords;
        if kw.len() > KEYWORDS_MAX {
            return Err(DataError::invalid("search.keywords", format!("at most {KEYWORDS_MAX}")));
        }
        for (i, k) in kw.iter().enumerate() {
            let well_formed = !k.keyword.is_empty()
                && k.keyword.chars().count() <= KEYWORD_MAX
                && k.keyword.chars().all(|c| c.is_lowercase() || c.is_ascii_digit());
            if !well_formed || kw[..i].iter().any(|o| o.keyword == k.keyword) {
                return Err(DataError::invalid("search.keywords", "keywords: lowercase letters and digits, each once"));
            }
            let name = k.name.trim();
            if name.is_empty() || name.chars().count() > 40 {
                return Err(DataError::invalid("search.keywords", "names: 1–40 characters"));
            }
            let parsed = url::Url::parse(&k.url_template.replace("{query}", "test"));
            if !k.url_template.contains("{query}") || !matches!(parsed.as_ref().map(|u| u.scheme()), Ok("https")) {
                return Err(DataError::invalid("search.keywords", "addresses: https with {query}"));
            }
        }
        Ok(())
    }
}

/// Result of loading: `recovered` is true when the stored document could not be read and defaults are used.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub settings: Settings,
    pub recovered: bool,
}

pub fn load(db: &Database) -> Result<Loaded> {
    let raw: Option<String> = {
        let conn = db.conn();
        let mut stmt = conn.prepare("SELECT value_json FROM settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![KEY])?;
        match rows.next()? {
            Some(r) => Some(r.get(0)?),
            None => None,
        }
    };
    let Some(raw) = raw else {
        return Ok(Loaded { settings: Settings::default(), recovered: false });
    };
    match serde_json::from_str::<Value>(&raw)
        .map(migrate)
        .and_then(serde_json::from_value::<Settings>)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            s.validate().map_err(|e| e.to_string())?;
            Ok(s)
        }) {
        Ok(mut s) => {
            s.schema_version = SETTINGS_SCHEMA_VERSION;
            Ok(Loaded { settings: s, recovered: false })
        }
        Err(e) => {
            // Never crash on a bad settings row; keep the row untouched until the user saves.
            tracing::warn!(error = %e, "stored settings unreadable, using defaults");
            Ok(Loaded { settings: Settings::default(), recovered: true })
        }
    }
}

/// Brings an older stored document up to the current schema before it is read.
///
/// Version 2 (D-031) changed the default look from the vertical layout to the top bar with a hidden sidebar.
/// A document that still had the old default look adopts the new one; any other look is kept, with the old
/// defaults written out so the new defaults do not fill in missing fields.
fn migrate(mut doc: Value) -> Value {
    let version = doc.get("schemaVersion").and_then(Value::as_u64).unwrap_or(1);
    if version >= 2 {
        return doc;
    }
    let Value::Object(root) = &mut doc else { return doc };
    let field = |root: &serde_json::Map<String, Value>, section: &str, key: &str| {
        root.get(section).and_then(|s| s.get(key)).cloned()
    };
    let layout = field(root, "appearance", "layout").unwrap_or_else(|| Value::from("vertical"));
    let captions = field(root, "appearance", "captionPlacement").unwrap_or_else(|| Value::from("abovePage"));
    let collapsed = field(root, "sidebar", "collapsed").unwrap_or(Value::Bool(false));
    let auto_hide = field(root, "sidebar", "autoHide").unwrap_or(Value::Bool(false));
    let old_default = layout == "vertical" && captions == "abovePage" && collapsed == false && auto_hide == false;
    let (layout, auto_hide) =
        if old_default { (Value::from("topBar"), Value::Bool(true)) } else { (layout, auto_hide) };
    for (section, key, value) in [("appearance", "layout", layout), ("sidebar", "autoHide", auto_hide)] {
        let entry = root.entry(section).or_insert_with(|| Value::Object(Default::default()));
        if let Value::Object(m) = entry {
            m.insert(key.into(), value);
        }
    }
    doc
}

pub fn save(db: &Database, settings: &Settings) -> Result<()> {
    settings.validate()?;
    let json = serde_json::to_string(settings).map_err(|e| DataError::invalid("settings", e.to_string()))?;
    db.conn().execute(
        "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![KEY, json, now_unix()],
    )?;
    Ok(())
}

/// Applies a JSON merge patch (only known keys) to `current`, validates and persists the result.
pub fn update(db: &Database, current: &Settings, patch: &Value) -> Result<Settings> {
    let next = patched(current, patch)?;
    save(db, &next)?;
    Ok(next)
}

/// `current` with a JSON merge patch (only known keys) applied and validated, without saving it.
pub fn patched(current: &Settings, patch: &Value) -> Result<Settings> {
    let template = serde_json::to_value(Settings::default()).expect("settings serialize");
    check_known_keys(&template, patch, "")?;
    let mut merged = serde_json::to_value(current).expect("settings serialize");
    merge(&mut merged, patch);
    let mut next: Settings =
        serde_json::from_value(merged).map_err(|e| DataError::invalid("settings", e.to_string()))?;
    next.schema_version = SETTINGS_SCHEMA_VERSION;
    next.validate()?;
    Ok(next)
}

fn check_known_keys(template: &Value, patch: &Value, path: &str) -> Result<()> {
    let Value::Object(p) = patch else {
        return Err(DataError::invalid(if path.is_empty() { "settings" } else { path }, "expected an object"));
    };
    for (k, v) in p {
        let field = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
        if k == "schemaVersion" {
            return Err(DataError::invalid(&field, "read-only"));
        }
        match template.get(k) {
            None => return Err(DataError::invalid(&field, "unknown setting")),
            Some(t @ Value::Object(_)) => check_known_keys(t, v, &field)?,
            Some(_) => {}
        }
    }
    Ok(())
}

fn merge(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(t), Value::Object(p)) => {
            for (k, v) in p {
                merge(t.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (t, p) => *t = p.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_storage::APP_MIGRATIONS;
    use serde_json::json;

    fn db() -> Database {
        Database::open_in_memory(APP_MIGRATIONS).unwrap()
    }

    #[test]
    fn defaults_when_empty_and_defaults_are_valid() {
        let l = load(&db()).unwrap();
        assert_eq!(l.settings, Settings::default());
        assert!(!l.recovered);
        Settings::default().validate().unwrap();
    }

    #[test]
    fn update_persists_and_merges() {
        let db = db();
        let s =
            update(&db, &Settings::default(), &json!({"appearance": {"theme": "light"}, "sidebar": {"width": 300}}))
                .unwrap();
        assert_eq!(s.appearance.theme, Theme::Light);
        assert_eq!(s.appearance.accent_color, Appearance::default().accent_color); // untouched sibling kept
        assert_eq!(s.sidebar.width, 300);
        assert_eq!(load(&db).unwrap().settings, s);
    }

    #[test]
    fn rejects_unknown_readonly_and_invalid_values() {
        let db = db();
        let cur = Settings::default();
        let cases = [
            json!({"appearance": {"themeX": "light"}}),
            json!({"nope": 1}),
            json!({"schemaVersion": 9}),
            json!({"appearance": {"theme": "purple"}}),
            json!({"appearance": {"accentColor": "red"}}),
            json!({"sidebar": {"width": 50}}),
            json!({"sidebar": {"width": "wide"}}),
            json!({"performance": {"liveTabs": 1}}),
            json!({"performance": {"liveTabs": 17}}),
            json!({"performance": {"sleepAfterMinutes": 241}}),
            json!({"newTab": {"color": "blue"}}),
            json!({"newTab": {"greeting": "x".repeat(61)}}),
            json!({"appearance": {"corners": "wavy"}}),
            json!({"toolbar": {"teleport": true}}),
            json!({"search": {"urlTemplate": "http://evil.example/?q={query}"}}),
            json!({"appearance": {"pageGap": 25}}),
            json!({"appearance": {"captionStyle": "amiga"}}),
            json!({"search": {"keywords": [{"keyword": "Yt", "name": "Y", "urlTemplate": "https://y.example/?q={query}"}]}}),
            json!({"search": {"keywords": [{"keyword": "x", "name": "X", "urlTemplate": "http://x.example/?q={query}"}]}}),
            json!({"search": {"keywords": [{"keyword": "x", "name": "X", "urlTemplate": "https://x.example/?q={query}"}, {"keyword": "x", "name": "Y", "urlTemplate": "https://y.example/?q={query}"}]}}),
            json!({"search": {"urlTemplate": "https://example.com/"}}),
            json!("not an object"),
        ];
        for patch in cases {
            assert!(update(&db, &cur, &patch).is_err(), "should reject {patch}");
        }
        // nothing was written
        assert_eq!(load(&db).unwrap().settings, cur);
    }

    #[test]
    fn tolerates_missing_and_unknown_fields_in_storage() {
        let db = db();
        db.conn()
            .execute(
                "INSERT INTO settings (key, value_json, updated_at) VALUES ('app', ?1, 0)",
                params![r#"{"appearance":{"theme":"light"},"futureThing":{"x":1}}"#],
            )
            .unwrap();
        let l = load(&db).unwrap();
        assert!(!l.recovered);
        assert_eq!(l.settings.appearance.theme, Theme::Light);
        assert_eq!(l.settings.sidebar, SidebarSettings::default());
    }

    #[test]
    fn corrupt_row_falls_back_to_defaults_without_overwriting() {
        let db = db();
        db.conn()
            .execute("INSERT INTO settings (key, value_json, updated_at) VALUES ('app', '{broken', 0)", [])
            .unwrap();
        let l = load(&db).unwrap();
        assert!(l.recovered);
        assert_eq!(l.settings, Settings::default());
        let raw: String = db.conn().query_row("SELECT value_json FROM settings", [], |r| r.get(0)).unwrap();
        assert_eq!(raw, "{broken");
    }

    #[test]
    fn stage2_document_loads_with_new_layout_defaults() {
        let db = db();
        let stage2 = r##"{"schemaVersion":1,"appearance":{"theme":"light","accentColor":"#7c6cff","animations":false},"sidebar":{"width":300,"collapsed":true}}"##;
        db.conn()
            .execute(
                "INSERT INTO settings(key, value_json, updated_at) VALUES ('app', ?1, 0)",
                nova_storage::rusqlite::params![stage2],
            )
            .unwrap();
        let loaded = load(&db).unwrap();
        assert!(!loaded.recovered);
        let a = &loaded.settings.appearance;
        assert_eq!((a.theme, a.animations), (Theme::Light, false));
        assert_eq!((a.layout, a.caption_placement), (Layout::Vertical, CaptionPlacement::AbovePage));
        assert_eq!(loaded.settings.sidebar.width, 300);
        let s = update(
            &db,
            &loaded.settings,
            &serde_json::json!({"appearance": {"layout": "topBar", "captionPlacement": "sidebar"}}),
        )
        .unwrap();
        assert_eq!((s.appearance.layout, s.appearance.caption_placement), (Layout::TopBar, CaptionPlacement::Sidebar));
        assert!(update(&db, &s, &serde_json::json!({"appearance": {"layout": "diagonal"}})).is_err());
    }

    fn stored(db: &Database, json: &str) {
        db.conn()
            .execute(
                "INSERT INTO settings(key, value_json, updated_at) VALUES ('app', ?1, 0)",
                nova_storage::rusqlite::params![json],
            )
            .unwrap();
    }

    #[test]
    fn version1_with_the_old_default_look_moves_to_the_top_bar() {
        let db = db();
        stored(
            &db,
            r#"{"schemaVersion":1,"appearance":{"layout":"vertical","captionPlacement":"abovePage"},"sidebar":{"width":300,"collapsed":false,"autoHide":false}}"#,
        );
        let s = load(&db).unwrap().settings;
        assert_eq!((s.appearance.layout, s.sidebar.auto_hide, s.sidebar.width), (Layout::TopBar, true, 300));
        assert_eq!(s.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(s.toolbar.bookmarks_bar);
    }

    #[test]
    fn version1_with_a_chosen_look_keeps_it() {
        let db = db();
        stored(&db, r#"{"schemaVersion":1,"appearance":{"captionPlacement":"sidebar"}}"#);
        let s = load(&db).unwrap().settings;
        assert_eq!((s.appearance.layout, s.sidebar.auto_hide), (Layout::Vertical, false));
    }

    #[test]
    fn version2_documents_are_not_migrated() {
        let db = db();
        stored(&db, r#"{"schemaVersion":2,"appearance":{"layout":"vertical"},"sidebar":{"autoHide":false}}"#);
        let s = load(&db).unwrap().settings;
        assert_eq!((s.appearance.layout, s.sidebar.auto_hide), (Layout::Vertical, false));
    }

    #[test]
    fn backdrop_defaults_to_mica_and_switches() {
        let db = db();
        // A Stage 3 document has no backdrop field: the default fills it.
        let old = serde_json::json!({"schemaVersion": 1, "appearance": {"theme": "dark"}}).to_string();
        db.conn()
            .execute(
                "INSERT INTO settings(key, value_json, updated_at) VALUES ('app', ?1, 0)",
                nova_storage::rusqlite::params![old],
            )
            .unwrap();
        let loaded = load(&db).unwrap().settings;
        assert_eq!(loaded.appearance.backdrop, Backdrop::Mica);
        let s = update(&db, &loaded, &serde_json::json!({"appearance": {"backdrop": "solid"}})).unwrap();
        assert_eq!(s.appearance.backdrop, Backdrop::Solid);
        assert!(update(&db, &s, &serde_json::json!({"appearance": {"backdrop": "glass"}})).is_err());
    }

    #[test]
    fn customization_defaults_and_old_documents() {
        let s = Settings::default();
        assert_eq!((s.appearance.sidebar_side, s.appearance.corners), (SidebarSide::Left, Corners::Normal));
        assert!(s.toolbar.downloads && s.toolbar.forward && s.new_tab.shortcuts);
        // A Stage 12 document loads with the new defaults and accepts the new keys.
        let old: Settings = serde_json::from_str(r##"{"schemaVersion":1,"performance":{"liveTabs":3}}"##).unwrap();
        assert_eq!((old.performance.live_tabs, old.toolbar.clone()), (3, ToolbarSettings::default()));
        let db = db();
        let n = update(
            &db,
            &old,
            &json!({"appearance": {"sidebarSide": "right", "font": "serif"}, "toolbar": {"history": false}, "newTab": {"greeting": ""}}),
        )
        .unwrap();
        assert_eq!((n.appearance.sidebar_side, n.appearance.font), (SidebarSide::Right, UiFont::Serif));
        assert!(!n.toolbar.history && n.toolbar.downloads && n.new_tab.greeting.is_empty());
    }

    #[test]
    fn customize_center_defaults_and_validation() {
        let s = Settings::default();
        assert_eq!(s.arrangement.sidebar_order, SIDEBAR_BLOCKS.to_vec());
        assert!(!s.advanced.css_enabled && s.appearance.font_family.is_empty() && s.appearance.shadows);
        let old: Settings = serde_json::from_str(r##"{"schemaVersion":1,"appearance":{"corners":"round"}}"##).unwrap();
        assert_eq!(old.arrangement, Arrangement::default());
        let ok = patched(
            &s,
            &json!({"arrangement": {"sidebarOrder": ["tabs", "navigation", "address", "footer", "workspaces"], "autoCollapseBelow": 900},
                    "appearance": {"fontFamily": "Comic Sans MS", "chromeFill": "image", "animationSpeed": "slow",
                                   "schedule": {"enabled": true, "lightFrom": "06:30", "darkFrom": "21:00"}},
                    "advanced": {"cssEnabled": true, "customCss": ".tab { color: red }"}}),
        )
        .unwrap();
        assert_eq!(ok.arrangement.sidebar_order[0], SidebarBlock::Tabs);
        assert_eq!(ok.appearance.animation_speed, AnimationSpeed::Slow);
        let bad = [
            json!({"arrangement": {"sidebarOrder": ["tabs", "tabs", "address", "footer", "workspaces"]}}),
            json!({"arrangement": {"sidebarOrder": ["tabs"]}}),
            json!({"arrangement": {"autoCollapseBelow": 100}}),
            json!({"appearance": {"fontFamily": "x; } body { display:none"}}),
            json!({"appearance": {"schedule": {"lightFrom": "25:00"}}}),
            json!({"appearance": {"schedule": {"lightFrom": "19:00"}}}),
            json!({"appearance": {"imageDim": 91}}),
            json!({"advanced": {"customCss": "a".repeat(CUSTOM_CSS_MAX + 1)}}),
        ];
        for b in bad {
            assert!(patched(&s, &b).is_err(), "{b}");
        }
    }

    #[test]
    fn personalization_defaults_validation_and_mode() {
        let s = Settings::default();
        assert_eq!((s.appearance.preset, s.appearance.tint), (ThemePreset::Halpha, 45));
        assert_eq!(s.appearance.effective_theme(), Theme::Dark);
        let mut a = s.clone();
        a.appearance.tint = TINT_MAX + 1;
        assert!(a.validate().is_err());
        let mut b = s.clone();
        b.appearance.custom_theme.text = "white".into();
        assert!(b.validate().is_err());
        let mut c = s.clone();
        c.appearance.custom_theme.name = " ".into();
        assert!(c.validate().is_err());
        let mut d = s;
        d.appearance.preset = ThemePreset::Custom;
        d.appearance.custom_theme.background = "#f4efe6".into();
        assert_eq!(d.appearance.effective_theme(), Theme::Light, "light custom background");
        assert!((luminance("#ffffff") - 1.0).abs() < 1e-9 && luminance("#000000") == 0.0 && luminance("bad") == 0.0);
        // A document from before Stage 10 loads with the new defaults.
        let old: Settings =
            serde_json::from_str(r##"{"schemaVersion":1,"appearance":{"theme":"light","backdrop":"solid"}}"##).unwrap();
        assert_eq!((old.appearance.tab_style, old.appearance.backdrop), (TabStyle::Filled, Backdrop::Solid));
    }

    #[test]
    fn search_keywords_take_the_first_word() {
        let s = SearchSettings::default();
        let (k, q) = s.keyword_query("yt  koty na deskorolce ").unwrap();
        assert_eq!((k.name.as_str(), q), ("YouTube", "koty na deskorolce"));
        assert_eq!(s.keyword_query("!W Kraków").map(|(k, q)| (k.keyword.as_str(), q)), Some(("w", "Kraków")));
        assert!(s.keyword_query("yt").is_none(), "a keyword alone is an ordinary search");
        assert!(s.keyword_query("youtube koty").is_none());
        assert!(s.keyword_query("yt.com").is_none());
    }
}
