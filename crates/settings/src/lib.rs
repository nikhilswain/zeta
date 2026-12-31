// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings: one JSON file, one typed schema, sanitized on decode.
//!
//! Storage rules that exist for safety, not style:
//!   * nothing is written to the registry or to any system directory; the
//!     root is `%LOCALAPPDATA%\Zeta` unless `ZETA_DATA_DIR` says
//!     otherwise (tests and `cargo xtask` always point it at `./.sandbox`);
//!   * writes are atomic (temp file + rename), so a crash cannot truncate the
//!     only copy of a user's settings;
//!   * decoding never fails: unknown keys are dropped with a warning.

#![forbid(unsafe_code)]

mod batteries;
mod focus;
pub use batteries::BatterySettings;
mod store;
pub use focus::FocusSettings;

pub use store::{LoadSource, Loaded, Store, Warning};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zeta_core::{Availability, Feature};

pub const SCHEMA_VERSION: u32 = 4;

/// Features that have a real Windows runtime in this build. This is also the
/// clean-install set: catalog entries without an implementation must never
/// appear installed merely because they belong to an upstream preset.
pub use zeta_core::IMPLEMENTED as IMPLEMENTED_FEATURES;

/// The whole persisted state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    /// Installed features, as upstream ids.
    pub availability: Vec<String>,
    /// Per-feature enable switches (`feature.<id>` in upstream defaults).
    pub enabled: BTreeMap<String, bool>,
    pub keep_awake: KeepAwakeSettings,
    pub window_layout: WindowLayoutSettings,
    pub url_cleaner: UrlCleanerSettings,
    pub scroll: ScrollSettings,
    pub island: IslandSettings,
    pub batteries: BatterySettings,
    pub scratchpad: ScratchpadSettings,
    pub workspace: WorkspaceSettings,
    pub color_picker: ColorPickerSettings,
    pub snippets: SnippetSettings,
    pub launcher: LauncherSettings,
    pub mouse: MouseSettings,
    pub cleaner: CleanerSettings,
    pub command_bar: CommandBarSettings,
    pub screenshot: ScreenshotSettings,
    pub recorder: RecorderSettings,
    pub displays: DisplaySettings,
    pub screen_time: ScreenTimeSettings,
    pub tray_panel: TrayPanelSettings,
    /// Settings window placement; read from the old `panel` key too.
    #[serde(alias = "panel")]
    pub window: WindowSettings,
    pub appearance: Appearance,
    /// The installed app starts when the user signs in to Windows.
    pub start_at_login: bool,
    /// Read the website's version file once a day.
    pub check_for_updates: bool,
}

/// Displays: the owner's names for a monitor's picture modes
/// ("<monitor>/<value>"), and the mode last set from here for each monitor,
/// which many monitors do not report.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub mode_names: BTreeMap<String, String>,
    pub last_mode: BTreeMap<String, u32>,
}

/// Screen time: how long without input counts as away, whether an app
/// playing sound in front still counts then, and the apps left out
/// (program file names in lower case).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenTimeSettings {
    /// Daily reminder in minutes, by executable.
    pub reminders: BTreeMap<String, u32>,
    pub idle_minutes: u32,
    pub count_sound: bool,
    pub skip: Vec<String>,
}

impl Default for ScreenTimeSettings {
    fn default() -> Self {
        ScreenTimeSettings {
            reminders: BTreeMap::new(),
            idle_minutes: 3,
            count_sound: true,
            skip: Vec::new(),
        }
    }
}

/// Command bar: the shortcut that opens it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandBarSettings {
    pub key: String,
}

impl Default for CommandBarSettings {
    fn default() -> Self {
        CommandBarSettings {
            key: "Alt+Space".into(),
        }
    }
}

/// Screenshots: the shortcut that starts one, and copying it straight away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotSettings {
    pub key: String,
    pub copy: bool,
}

impl Default for ScreenshotSettings {
    fn default() -> Self {
        ScreenshotSettings {
            key: "Ctrl+Alt+S".into(),
            copy: true,
        }
    }
}

/// Screen recorder: the shortcut, the pointer in the video, and copying the
/// file when it stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecorderSettings {
    pub key: String,
    pub pointer: bool,
    pub copy: bool,
}

impl Default for RecorderSettings {
    fn default() -> Self {
        RecorderSettings {
            key: "Ctrl+Alt+Shift+R".into(),
            pointer: true,
            copy: true,
        }
    }
}

/// Cleaner: where it looks for projects.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanerSettings {
    /// Folders to look in; empty means the user folder and the other fixed drives.
    pub roots: Vec<String>,
}

/// Mouse side buttons.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseSettings {
    /// Programs (comma-separated, like `discord.exe`) where the side buttons
    /// go Back and Forward.
    pub back_forward_apps: String,
    /// Scroll by moving the mouse while a trigger is held.
    pub drag_scroll: bool,
    /// right (also when empty), middle, back, or keys (Ctrl+Alt).
    pub drag_trigger: String,
    /// swipe (also when empty) or circle.
    pub drag_gesture: String,
    /// -1 slow, 0 normal, 1 fast.
    pub drag_speed: i8,
    pub drag_reverse: bool,
}

/// Pins, shown first in the command bar, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettings {
    pub pins: Vec<Pin>,
}

/// An app, file, folder (a full path) or site (an http(s) address).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub name: String,
    pub target: String,
}

/// Text snippets: typing a trigger types its text instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnippetSettings {
    pub items: Vec<Snippet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

impl Default for SnippetSettings {
    fn default() -> Self {
        let item = |trigger: &str, text: &str| Snippet {
            trigger: trigger.into(),
            text: text.into(),
        };
        Self {
            items: vec![item(";date", "{{date}}"), item(";now", "{{datetime}}")],
        }
    }
}

/// The color picker: how colors are copied, and the last ones picked.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorPickerSettings {
    /// 0 HEX, 1 RGB, 2 HSL.
    pub format: u8,
    /// Newest first, as HEX.
    pub history: Vec<String>,
}

/// The scratchpad's notes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadSettings {
    /// Clear notes left unchanged this many days; 0 keeps them.
    pub retention_days: u32,
}

/// The island's Workspace: notes, tasks and calendars.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSettings {
    /// Calendar feeds (.ics addresses), shown read-only.
    pub calendars: Vec<CalendarFeed>,
    /// Columns of tall cards instead of the bento grid.
    pub board: bool,
    /// Text and links dropped on the island go to the Drops note.
    pub drops: bool,
    /// A hotkey opens the island to add a task from anywhere.
    pub capture: bool,
    pub capture_key: String,
    /// Undone tasks from past days show on Today.
    pub carry_over: bool,
    /// In the evening, offer to move what is left to tomorrow.
    pub evening_prompt: bool,
    /// The day's first use shows its tasks and first meeting in the pill.
    pub morning_glance: bool,
    /// A due task plays a sound.
    pub chime: bool,
    /// The Calendar's picked-day panel is open.
    pub day_panel: bool,
    /// Move notes unchanged this many days to Recently deleted; 0 never.
    pub clear_after_days: u32,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            calendars: Vec::new(),
            board: false,
            drops: true,
            capture: true,
            capture_key: "Ctrl+Alt+Space".into(),
            carry_over: true,
            evening_prompt: true,
            morning_glance: true,
            chime: true,
            day_panel: false,
            clear_after_days: 0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarFeed {
    pub name: String,
    /// The private https address; it works like a password.
    pub url: String,
    /// One of the six event colours.
    pub color: u8,
}

/// The island and its shelf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandSettings {
    /// Show the island at the top of the screen.
    pub enabled: bool,
    /// Hide it while an app fills the monitor (games, video).
    pub hide_fullscreen: bool,
    /// Shaking the mouse during a drag opens the shelf at the cursor.
    pub shake: bool,
    /// The user allowed looking up lyrics on lrclib.net. Off until they say
    /// so, from the island or from this page.
    pub lyrics_online: bool,
    /// top, top-left, top-right, left, right, bottom, bottom-left or
    /// bottom-right.
    pub position: String,
    /// With several screens, move to the one the app in front is on.
    /// Dragging the island to a screen turns this off.
    pub follow_app: bool,
    /// Top-left of the screen it stays on when `follow_app` is off.
    pub screen: [i32; 2],
    /// off, line or gradient: a line around it, so it shows on dark screens.
    pub border: String,
    /// The line's colour: white, blue, purple, green, orange or pink.
    pub border_color: String,
    /// The gradient turns slowly around the island.
    pub border_animated: bool,
    /// Open on a click (and close on a click outside) instead of on hover.
    pub open_on_click: bool,
    /// Scrolling on the closed island changes the volume; a sideways swipe
    /// skips a track.
    pub gestures: bool,
    pub show_recording: bool,
    pub show_jobs: bool,
    pub show_controls: bool,
    /// pill, drop, or auto (the pill on an edge, the drop in a corner).
    pub look: String,
    /// tabs (a row of tabs in the header) or grid (an Explore button that
    /// opens a grid of the sections).
    pub menu: String,
    pub last_section: String,
    /// Round buttons around the open island.
    pub quick: bool,
    /// What each side's buttons open, up to three a side; "" leaves a gap.
    pub quick_left: Vec<String>,
    pub quick_right: Vec<String>,
    pub quick_bottom: Vec<String>,
    /// The owner's own names for buttons, by what they open.
    pub quick_names: BTreeMap<String, String>,
    /// How wide the open island is, 520 to 660.
    pub width: u32,
    /// The sections in the owner's order; any not named follow in the
    /// usual order.
    pub sections: Vec<String>,
    /// Sections kept out of the island.
    pub hidden_sections: Vec<String>,
}

impl Default for IslandSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hide_fullscreen: true,
            shake: true,
            lyrics_online: false,
            position: "top".into(),
            follow_app: true,
            screen: [0, 0],
            border: "line".into(),
            border_color: "white".into(),
            border_animated: false,
            open_on_click: false,
            gestures: true,
            show_recording: false,
            show_jobs: false,
            show_controls: false,
            look: "auto".into(),
            menu: "grid".into(),
            last_section: "shelf".into(),
            quick: true,
            quick_left: vec!["explore".into(), "timer".into()],
            quick_right: vec!["settings".into(), "mixer".into()],
            quick_bottom: vec!["music".into()],
            quick_names: BTreeMap::new(),
            width: 520,
            sections: Vec::new(),
            hidden_sections: Vec::new(),
        }
    }
}

/// The panel that opens from the tray icon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrayPanelSettings {
    /// Buttons and sections the owner took out, by key.
    pub hidden: Vec<String>,
}

impl Default for TrayPanelSettings {
    fn default() -> Self {
        Self {
            hidden: vec!["clipboard".into()],
        }
    }
}

/// App theme. `System` follows Windows' "Choose your app mode".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Lenient: a value from a newer build (or a typo) means `System`, so one bad
/// field never makes the whole settings file unreadable.
impl<'de> Deserialize<'de> for Appearance {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("light") => Appearance::Light,
            Some("dark") => Appearance::Dark,
            _ => Appearance::System,
        })
    }
}

/// Last settings window placement, in physical pixels. Unset on a clean
/// install so Windows chooses the first location.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

/// The wheel hook's switches. Off by default: it observes every wheel event in
/// every application, so it is a deliberate choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrollSettings {
    pub enabled: bool,
    pub invert_vertical: bool,
    pub invert_horizontal: bool,
    pub linear: bool,
    /// Spread one notch over several frames.
    pub smooth: bool,
    /// Frames per notch when smoothing (1-30).
    pub frames_per_notch: u32,
    /// Held key that turns the vertical wheel horizontal: off|ctrl|alt|shift|win.
    pub horizontal_modifier: String,
    /// Comma-separated executable names left untouched.
    pub excluded: String,
}

impl Default for ScrollSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            invert_vertical: false,
            invert_horizontal: false,
            linear: false,
            smooth: false,
            frames_per_notch: zeta_scroll::DEFAULT_FRAMES_PER_NOTCH,
            horizontal_modifier: String::new(),
            excluded: String::new(),
        }
    }
}

/// Link cleaning. Upstream ships its switch off; here it is on, because the
/// point of the feature is that a copied link arrives clean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UrlCleanerSettings {
    /// Rewrite the clipboard when it holds a link with tracking parameters.
    pub auto_clean: bool,
    /// Names stripped everywhere, comma separated (`utm`, `v`).
    pub global_params: String,
    /// `host|name` pairs added for one site.
    pub site_params: String,
    /// `host|name` pairs switched off; an empty host means global, and
    /// `|utm_*` switches the whole prefix rule off.
    pub disabled_params: String,
}

impl Default for UrlCleanerSettings {
    fn default() -> Self {
        Self {
            auto_clean: true,
            global_params: String::new(),
            site_params: String::new(),
            disabled_params: String::new(),
        }
    }
}

/// Placement gaps and repeat behaviour, mirroring upstream's Window Layout
/// options. Defaults are upstream's: flush edges, no repeat cycling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowLayoutSettings {
    pub focus: FocusSettings,
    /// Total distance between two neighbouring windows.
    pub window_gap: f64,
    /// Inset of the whole layout from the screen edges.
    pub screen_gap: f64,
    /// Percentage margin for `marginMaximize`.
    pub margin_percent: f64,
    /// A repeated side key cycles half/two thirds/third instead of crossing.
    pub side_repeat_cycles_thirds: bool,
}

impl Default for WindowLayoutSettings {
    fn default() -> Self {
        Self {
            focus: FocusSettings::default(),
            window_gap: 0.0,
            screen_gap: 0.0,
            margin_percent: 5.0,
            side_repeat_cycles_thirds: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeepAwakeSettings {
    /// `None` = indefinite.
    pub duration_minutes: Option<u32>,
    /// Whether the display may stay on too (`ES_DISPLAY_REQUIRED`).
    pub include_display: bool,
    /// Never let the timer run on battery below this percentage.
    pub battery_floor: Option<u8>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut availability = Availability::new();
        for feature in IMPLEMENTED_FEATURES {
            availability.install(feature);
        }
        Self {
            schema_version: SCHEMA_VERSION,
            availability: availability
                .to_ids()
                .into_iter()
                .map(str::to_string)
                .collect(),
            enabled: BTreeMap::new(),
            keep_awake: KeepAwakeSettings::default(),
            window_layout: WindowLayoutSettings::default(),
            url_cleaner: UrlCleanerSettings::default(),
            scroll: ScrollSettings::default(),
            island: IslandSettings::default(),
            batteries: BatterySettings::default(),
            scratchpad: ScratchpadSettings::default(),
            workspace: WorkspaceSettings::default(),
            color_picker: ColorPickerSettings::default(),
            snippets: SnippetSettings::default(),
            launcher: LauncherSettings::default(),
            mouse: MouseSettings::default(),
            cleaner: CleanerSettings::default(),
            command_bar: CommandBarSettings::default(),
            screen_time: ScreenTimeSettings::default(),
            tray_panel: TrayPanelSettings::default(),
            screenshot: ScreenshotSettings::default(),
            recorder: RecorderSettings::default(),
            displays: DisplaySettings::default(),
            window: WindowSettings::default(),
            appearance: Appearance::default(),
            start_at_login: true,
            check_for_updates: true,
        }
    }
}

impl Default for KeepAwakeSettings {
    fn default() -> Self {
        Self {
            duration_minutes: None,
            include_display: true,
            battery_floor: None,
        }
    }
}

impl Settings {
    pub fn availability(&self) -> (Availability, Vec<String>) {
        Availability::from_ids(self.availability.iter().map(String::as_str))
    }

    pub fn set_availability(&mut self, availability: &Availability) {
        self.availability = availability
            .to_ids()
            .into_iter()
            .map(str::to_string)
            .collect();
    }

    pub fn is_installed(&self, feature: Feature) -> bool {
        self.availability
            .iter()
            .any(|installed| installed == feature.id())
    }

    pub fn is_enabled(&self, feature: Feature) -> bool {
        self.enabled.get(feature.id()).copied().unwrap_or(false)
    }

    pub fn set_enabled(&mut self, feature: Feature, on: bool) {
        self.enabled.insert(feature.id().to_string(), on);
    }

    /// Clamp and drop anything this build does not understand. Called on every
    /// load, never on save (a user's file is only rewritten with valid data).
    pub fn sanitize(&mut self) -> Vec<Warning> {
        let mut warnings = Vec::new();
        let picker = &mut self.color_picker;
        picker.format = picker.format.min(2);
        picker.history.retain(|hex| {
            hex.len() == 7
                && hex.starts_with('#')
                && hex[1..].bytes().all(|b| b.is_ascii_hexdigit())
        });
        picker.history.truncate(12);
        // Snippets: usable triggers, each once, and text of a sane size.
        let mut seen = std::collections::BTreeSet::new();
        self.snippets.items.retain(|s| {
            let n = s.trigger.chars().count();
            (2..=32).contains(&n)
                && !s.trigger.chars().any(char::is_whitespace)
                && s.text.chars().count() <= 10_000
                && seen.insert(s.trigger.clone())
        });
        self.snippets.items.truncate(500);
        self.launcher.pins.retain(|p| !p.target.trim().is_empty());
        self.launcher.pins.truncate(60);

        let loaded_schema = self.schema_version;
        if loaded_schema > SCHEMA_VERSION {
            warnings.push(Warning::NewerSchema {
                found: loaded_schema,
                supported: SCHEMA_VERSION,
            });
        }

        // Schema 1 persisted an upstream preset but did not use availability
        // to gate any Windows service. Installing every implemented runtime
        // preserves that behaviour while making future uninstall operations
        // authoritative.
        if loaded_schema < 2 {
            for feature in IMPLEMENTED_FEATURES {
                if !self.is_installed(feature) {
                    self.availability.push(feature.id().to_string());
                }
            }
        }
        // Schema 3 split lyrics and the output picker out of the island's
        // Music card; whoever had the island keeps them.
        if (2..3).contains(&loaded_schema) && self.is_installed(Feature::Notch) {
            for feature in [Feature::NotchLyrics, Feature::SoundOutputSwitcher] {
                if !self.is_installed(feature) {
                    self.availability.push(feature.id().to_string());
                }
            }
        }
        for feature in Feature::ALL {
            let Some(into) = zeta_core::merged_into(feature) else {
                continue;
            };
            if self.is_installed(feature) {
                self.availability.retain(|id| id != feature.id());
                if !self.is_installed(into) {
                    self.availability.push(into.id().to_string());
                }
            }
        }
        if loaded_schema < 4 {
            self.window_layout.focus.upgrade_shortcuts();
            let mut inherit = |parent, child: Feature| {
                if self.is_installed(parent) && !self.is_installed(child) {
                    self.availability.push(child.id().into());
                }
            };
            inherit(Feature::WindowLayout, Feature::MonitorFocus);
            inherit(Feature::CommandBar, Feature::WindowPicker);
            inherit(Feature::MonitorPower, Feature::BatteryTracker);
            inherit(Feature::ConnectedDevices, Feature::BatteryTracker);
        }
        self.schema_version = SCHEMA_VERSION;
        // Clearing old notes moved from the scratchpad to the Workspace,
        // where it offers 30 or 90 days.
        let days = std::mem::take(&mut self.scratchpad.retention_days);
        if days > 0 && self.workspace.clear_after_days == 0 {
            self.workspace.clear_after_days = if days <= 30 { 30 } else { 90 };
        }
        for feed in &mut self.workspace.calendars {
            feed.color %= 6;
        }

        let before = self.availability.len();
        self.availability
            .retain(|id| Feature::from_id(id).is_some());
        self.availability.dedup();
        if self.availability.len() != before {
            warnings.push(Warning::DroppedUnknownAvailability(
                before - self.availability.len(),
            ));
        }

        let unknown_enabled: Vec<String> = self
            .enabled
            .keys()
            .filter(|id| Feature::from_id(id).is_none())
            .cloned()
            .collect();
        for id in unknown_enabled {
            self.enabled.remove(&id);
            warnings.push(Warning::DroppedUnknownSwitch(id));
        }

        if let Some(minutes) = self.keep_awake.duration_minutes {
            let clamped = minutes.min(24 * 60);
            if clamped != minutes {
                self.keep_awake.duration_minutes = Some(clamped);
                warnings.push(Warning::ClampedField {
                    field: "keep_awake.duration_minutes",
                    max: 24 * 60,
                });
            }
        }

        // Gaps are pixel presets upstream; 128 is the largest. Clamp rather
        // than reject so a hand-edited file still runs.
        for (field, value) in [
            (
                "window_layout.window_gap",
                &mut self.window_layout.window_gap,
            ),
            (
                "window_layout.screen_gap",
                &mut self.window_layout.screen_gap,
            ),
        ] {
            if !value.is_finite() {
                *value = 0.0;
                warnings.push(Warning::ClampedField { field, max: 128 });
            } else if *value < 0.0 || *value > 128.0 {
                *value = value.clamp(0.0, 128.0);
                warnings.push(Warning::ClampedField { field, max: 128 });
            }
        }

        for (field, value) in [
            (
                "url_cleaner.global_params",
                &mut self.url_cleaner.global_params,
            ),
            ("url_cleaner.site_params", &mut self.url_cleaner.site_params),
            (
                "url_cleaner.disabled_params",
                &mut self.url_cleaner.disabled_params,
            ),
        ] {
            if value.chars().count() > 4096 {
                value.truncate(4096);
                warnings.push(Warning::ClampedField { field, max: 4096 });
            }
            value.retain(|c| !c.is_control());
        }

        if self.scroll.excluded.chars().count() > 4096 {
            self.scroll.excluded.truncate(4096);
            warnings.push(Warning::ClampedField {
                field: "scroll.excluded",
                max: 4096,
            });
        }
        self.scroll.excluded.retain(|c| !c.is_control());
        if !(1..=zeta_scroll::MAX_FRAMES).contains(&self.scroll.frames_per_notch) {
            self.scroll.frames_per_notch = self
                .scroll
                .frames_per_notch
                .clamp(1, zeta_scroll::MAX_FRAMES);
            warnings.push(Warning::ClampedField {
                field: "scroll.frames_per_notch",
                max: zeta_scroll::MAX_FRAMES,
            });
        }

        if let Some(floor) = self.keep_awake.battery_floor
            && !(1..=100).contains(&floor)
        {
            self.keep_awake.battery_floor = None;
            warnings.push(Warning::ClampedField {
                field: "keep_awake.battery_floor",
                max: 100,
            });
        }

        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_island_is_on_and_hides_for_fullscreen_by_default() {
        let settings = Settings::default();
        assert!(settings.is_installed(Feature::Notch));
        assert!(settings.is_installed(Feature::Shelf));
        assert!(settings.island.enabled);
        assert!(settings.island.hide_fullscreen);
        assert!(settings.island.shake);
        let old: Settings = serde_json::from_str("{\"schema_version\":2}").unwrap();
        assert_eq!(old.island, IslandSettings::default());
    }

    #[test]
    fn island_defaults_to_grid_and_buttons_without_overriding_saved_choices() {
        let fresh = Settings::default().island;
        assert_eq!(fresh.menu, "grid");
        assert!(fresh.quick);
        let saved: Settings =
            serde_json::from_str(r#"{"island":{"menu":"tabs","quick":false}}"#).unwrap();
        assert_eq!(saved.island.menu, "tabs");
        assert!(!saved.island.quick);
    }

    #[test]
    fn old_settings_load() {
        let mut old: Settings = serde_json::from_str(
            r#"{"schema_version":3,"scratchpad":{"retention_days":30},
                "workspace":{"calendars":[{"name":"Work","url":"https://x.io/a.ics"}],
                "cards":[{"kind":"tasks","on":true,"wide":true}]}}"#,
        )
        .unwrap();
        old.sanitize();
        let ws = &old.workspace;
        assert_eq!(ws.clear_after_days, 30);
        assert_eq!(old.scratchpad.retention_days, 0, "moved, not kept twice");
        assert_eq!(ws.calendars[0].color, 0);
        assert!(ws.drops && ws.capture && ws.carry_over && ws.evening_prompt);
        assert!(ws.morning_glance && ws.chime && !ws.board && !ws.day_panel);
        assert_eq!(ws.capture_key, "Ctrl+Alt+Space");
        let mut week: Settings =
            serde_json::from_str(r#"{"scratchpad":{"retention_days":7}}"#).unwrap();
        week.sanitize();
        assert_eq!(week.workspace.clear_after_days, 30, "snapped to a choice");
    }

    #[test]
    fn defaults_install_only_features_with_a_windows_runtime() {
        let settings = Settings::default();
        let (availability, unknown) = settings.availability();
        assert!(unknown.is_empty());
        assert_eq!(availability.len(), IMPLEMENTED_FEATURES.len());
        for feature in IMPLEMENTED_FEATURES {
            assert!(availability.is_installed(feature));
            assert!(settings.is_installed(feature));
        }
        for feature in Feature::ALL
            .into_iter()
            .filter(|f| !IMPLEMENTED_FEATURES.contains(f))
        {
            assert!(!availability.is_installed(feature), "{feature:?}");
        }
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        assert!(settings.keep_awake.include_display);
    }

    #[test]
    fn the_quick_launcher_becomes_the_command_bar() {
        let mut settings = Settings {
            availability: vec![Feature::QuickLauncher.id().into()],
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(settings.availability, vec![Feature::CommandBar.id()]);

        let mut both = Settings::default();
        both.availability.push(Feature::QuickLauncher.id().into());
        both.sanitize();
        assert!(!both.is_installed(Feature::QuickLauncher));
        assert!(both.is_installed(Feature::CommandBar));
    }

    #[test]
    fn sanitize_drops_unknown_ids_and_keeps_known_ones() {
        let mut settings = Settings {
            availability: vec!["keepAwake".into(), "notAFeature".into(), "keepAwake".into()],
            ..Settings::default()
        };
        settings.enabled.insert("notAFeature".into(), true);
        settings.enabled.insert("switcher".into(), true);
        let warnings = settings.sanitize();

        assert_eq!(settings.availability, vec!["keepAwake"]);
        assert!(!settings.enabled.contains_key("notAFeature"));
        assert_eq!(settings.enabled.get("switcher"), Some(&true));
        assert!(warnings.iter().any(|w| matches!(
            w,
            Warning::DroppedUnknownSwitch(id) if id == "notAFeature"
        )));
    }

    #[test]
    fn sanitize_clamps_out_of_range_values() {
        let mut settings = Settings {
            keep_awake: KeepAwakeSettings {
                duration_minutes: Some(9_999),
                include_display: false,
                battery_floor: Some(0),
            },
            ..Settings::default()
        };
        settings.sanitize();
        assert_eq!(settings.keep_awake.duration_minutes, Some(24 * 60));
        assert_eq!(settings.keep_awake.battery_floor, None);
        assert!(!settings.keep_awake.include_display);
    }

    #[test]
    fn url_cleaning_defaults_to_on() {
        assert!(Settings::default().url_cleaner.auto_clean);
        let decoded: Settings = serde_json::from_str("{}").unwrap();
        assert!(decoded.url_cleaner.auto_clean);
    }

    #[test]
    fn layout_gaps_are_clamped_and_nan_falls_back() {
        let mut settings = Settings::default();
        settings.window_layout.window_gap = 500.0;
        settings.window_layout.screen_gap = f64::NAN;
        let warnings = settings.sanitize();

        assert_eq!(settings.window_layout.window_gap, 128.0);
        assert_eq!(settings.window_layout.screen_gap, 0.0);
        assert_eq!(
            warnings
                .iter()
                .filter(|w| matches!(w, Warning::ClampedField { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn schema_two_keeps_the_music_cards_extras_with_the_island() {
        let mut settings = Settings {
            schema_version: 2,
            availability: vec![Feature::Notch.id().into()],
            ..Settings::default()
        };
        settings.sanitize();
        assert!(settings.is_installed(Feature::NotchLyrics));
        assert!(settings.is_installed(Feature::SoundOutputSwitcher));
        let mut without = Settings {
            schema_version: 2,
            availability: vec![Feature::KeepAwake.id().into()],
            ..Settings::default()
        };
        without.sanitize();
        assert!(!without.is_installed(Feature::NotchLyrics));
    }

    #[test]
    fn upgrades_inherit_related_tools_once_and_respect_removals() {
        let mut s = Settings {
            schema_version: 3,
            availability: vec!["windowLayout".into(), "connectedDevices".into()],
            ..Settings::default()
        };
        s.sanitize();
        assert!(s.is_installed(Feature::MonitorFocus));
        assert!(s.is_installed(Feature::BatteryTracker));
        assert!(!s.is_installed(Feature::WindowPicker));
        s.availability.retain(|id| id != "monitorFocus");
        s.sanitize();
        assert!(!s.is_installed(Feature::MonitorFocus));
        let mut full = Settings {
            schema_version: 3,
            ..Settings::default()
        };
        full.availability.retain(|id| {
            !matches!(
                id.as_str(),
                "monitorFocus" | "batteryTracker" | "windowPicker"
            )
        });
        full.sanitize();
        assert_eq!(full.availability.len(), 43);
        assert!(full.is_installed(Feature::WindowPicker));
    }

    #[test]
    fn newer_schema_is_kept_readable_not_rejected() {
        let mut settings = Settings {
            schema_version: SCHEMA_VERSION + 7,
            ..Settings::default()
        };
        let warnings = settings.sanitize();
        assert!(matches!(warnings[0], Warning::NewerSchema { .. }));
        assert_eq!(settings.schema_version, SCHEMA_VERSION);
    }

    #[test]
    fn schema_one_migration_preserves_the_services_that_used_to_run() {
        let mut settings = Settings {
            schema_version: 1,
            availability: vec![Feature::KeepAwake.id().into()],
            ..Settings::default()
        };

        settings.sanitize();

        assert_eq!(settings.schema_version, SCHEMA_VERSION);
        for feature in IMPLEMENTED_FEATURES {
            assert!(settings.is_installed(feature));
        }
    }

    #[test]
    fn json_round_trip_is_lossless() {
        let mut original = Settings::default();
        original.set_enabled(Feature::KeepAwake, true);
        original.keep_awake.duration_minutes = Some(30);
        original.keep_awake.battery_floor = Some(20);

        let json = serde_json::to_string(&original).unwrap();
        let decoded: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, original);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let decoded: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(decoded, Settings::default());
    }

    #[test]
    fn old_panel_key_still_loads() {
        let settings: Settings = serde_json::from_str(r#"{"panel":{"x":10,"y":20}}"#).unwrap();
        assert_eq!((settings.window.x, settings.window.y), (Some(10), Some(20)));
        assert!(
            serde_json::to_string(&settings)
                .unwrap()
                .contains(r#""window":"#)
        );
    }

    #[test]
    fn appearance_round_trips() {
        for appearance in [Appearance::System, Appearance::Light, Appearance::Dark] {
            let settings = Settings {
                appearance,
                ..Settings::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let back: Settings = serde_json::from_str(&text).unwrap();
            assert_eq!(back.appearance, appearance);
        }
        assert_eq!(Settings::default().appearance, Appearance::System);
    }

    #[test]
    fn unknown_appearance_sanitizes_to_system() {
        let settings: Settings = serde_json::from_str(r#"{"appearance":"purple"}"#).unwrap();
        assert_eq!(settings.appearance, Appearance::System);
    }
}
