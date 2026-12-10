//! The panel that opens from the tray icon: a few buttons, the volume and
//! brightness sliders, today's screen time and, if wanted, the last few
//! clipboard entries. What it shows is the owner's choice.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString, VecModel};
use zeta_clipboard::History;
use zeta_core::Feature;

/// The buttons the panel can show: (key, name, icon, the feature behind
/// it, pressed rather than switched).
pub const BUTTONS: [(&str, &str, &str, Feature, bool); 7] = [
    ("island", "Island", "\u{E8BD}", Feature::Notch, false),
    ("awake", "Keep awake", "\u{E708}", Feature::KeepAwake, false),
    ("mic", "Mute mic", "\u{E720}", Feature::MicMute, false),
    (
        "screenshot",
        "Screenshot",
        "\u{E722}",
        Feature::Screenshot,
        true,
    ),
    (
        "record",
        "Record screen",
        "\u{E714}",
        Feature::ScreenRecorder,
        true,
    ),
    (
        "links",
        "Clean links",
        "\u{E71B}",
        Feature::UrlCleaner,
        false,
    ),
    (
        "scroll",
        "Reverse scroll",
        "\u{E962}",
        Feature::ScrollInverter,
        false,
    ),
];

/// The sections under the buttons: (key, name, the feature behind it).
pub const SECTIONS: [(&str, &str, Option<Feature>); 4] = [
    ("volume", "Volume", None),
    ("brightness", "Brightness", Some(Feature::Brightness)),
    ("screentime", "Screen time", Some(Feature::ScreenTime)),
    (
        "clipboard",
        "Recent clipboard",
        Some(Feature::ClipboardHistory),
    ),
];

/// A button; `on` is what the feature is actually doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub key: &'static str,
    pub label: String,
    pub icon: &'static str,
    pub on: bool,
    /// It does something once (a screenshot) instead of staying on.
    pub action: bool,
}

/// Something the panel can show, for the list in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub key: &'static str,
    pub label: &'static str,
    pub on: bool,
}

/// The panel shows this section: its feature is installed and the owner
/// has not taken it out.
pub fn shows(key: &str, installed: &[Feature], hidden: &[String]) -> bool {
    SECTIONS.iter().any(|(k, _, feature)| {
        *k == key
            && feature.is_none_or(|f| installed.contains(&f))
            && !hidden.iter().any(|h| h == k)
    })
}

/// What Settings offers to show or hide: the buttons, then the sections.
/// Only what an installed feature can fill is offered.
pub fn choices(installed: &[Feature], hidden: &[String]) -> (Vec<Choice>, Vec<Choice>) {
    let on = |key: &str| !hidden.iter().any(|h| h == key);
    let buttons = BUTTONS
        .iter()
        .filter(|b| installed.contains(&b.3))
        .map(|b| Choice {
            key: b.0,
            label: b.1,
            on: on(b.0),
        })
        .collect();
    let sections = SECTIONS
        .iter()
        .filter(|s| s.2.is_none_or(|f| installed.contains(&f)))
        .map(|s| Choice {
            key: s.0,
            label: s.1,
            on: on(s.0),
        })
        .collect();
    (buttons, sections)
}

/// Show or hide a button or a section.
pub fn set_hidden(hidden: &mut Vec<String>, key: &str, hide: bool) {
    let known = BUTTONS
        .iter()
        .map(|b| b.0)
        .chain(SECTIONS.iter().map(|s| s.0));
    let known: Vec<&str> = known.collect();
    hidden.retain(|h| h != key && known.contains(&h.as_str()));
    if hide && known.contains(&key) {
        hidden.push(key.into());
    }
}

/// One clipboard row; (index, at) name the entry to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    pub index: usize,
    pub at: u64,
    pub label: String,
}

/// The buttons for installed features the owner has not hidden, in a fixed
/// order. `on` says whether each one is really on.
pub fn tiles(installed: &[Feature], hidden: &[String], on: impl Fn(&str) -> bool) -> Vec<Tile> {
    BUTTONS
        .iter()
        .filter(|b| installed.contains(&b.3) && !hidden.iter().any(|h| h == b.0))
        .map(|&(key, label, icon, _, action)| {
            let on = on(key);
            Tile {
                key,
                label: if key == "record" && on {
                    "Stop recording".into()
                } else {
                    label.into()
                },
                icon,
                on,
                action,
            }
        })
        .collect()
}

/// Today's screen time for the panel: the total, and the apps on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageLine {
    pub total: String,
    pub detail: String,
}

/// `apps`: (name, seconds), the most used first.
pub fn usage_line(total_secs: u32, apps: &[(String, u32)]) -> UsageLine {
    let span = crate::island::usage::span;
    let top: Vec<String> = apps
        .iter()
        .take(2)
        .map(|(name, secs)| format!("{name} {}", span(*secs)))
        .collect();
    UsageLine {
        total: if total_secs == 0 {
            "0m".into()
        } else {
            span(total_secs)
        },
        detail: if top.is_empty() {
            "Nothing counted yet today".into()
        } else {
            top.join(" \u{b7} ")
        },
    }
}

/// Up to `n` entries: pinned ones first, then the newest.
pub fn recent(history: &History, n: usize) -> Vec<RecentItem> {
    let pinned = history.entries.iter().enumerate().filter(|(_, e)| e.pinned);
    let others = history
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.pinned);
    pinned
        .chain(others)
        .take(n)
        .map(|(index, entry)| RecentItem {
            index,
            at: entry.at,
            label: match &entry.image {
                Some(image) => format!("Picture {} \u{d7} {}", image.width, image.height),
                None => entry.label(80),
            },
        })
        .collect()
}

/// A screen whose brightness can be set; `index` is its place among all screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub index: usize,
    pub name: String,
    pub now: u32,
    pub max: u32,
}

thread_local! {
    static WINDOW: RefCell<Option<slint::Weak<crate::Flyout>>> = const { RefCell::new(None) };
    static SCREENS: RefCell<Vec<Screen>> = const { RefCell::new(Vec::new()) };
}

fn show_screens(screens: Vec<Screen>) {
    if SCREENS.with(|s| *s.borrow() == screens) {
        return;
    }
    if let Some(window) = WINDOW.with(|w| w.borrow().as_ref().and_then(|w| w.upgrade())) {
        let rows: Vec<_> = screens
            .iter()
            .map(|s| crate::ScreenLevel {
                name: s.name.as_str().into(),
                level: s.now as i32,
                top: s.max as i32,
            })
            .collect();
        window.set_screens(Rc::new(VecModel::from(rows)).into());
    }
    SCREENS.with(|s| *s.borrow_mut() = screens);
}

/// A screen rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Top-left for a flyout of `size`: against the taskbar edge the icon is on,
/// centred on it, kept `margin` inside the work area. An icon that is not on
/// a taskbar edge (hidden in the overflow) puts it bottom-right.
pub fn flyout_origin(icon: Option<Rect>, work: Rect, size: (i32, i32), margin: i32) -> (i32, i32) {
    let (width, height) = size;
    let max_x = (work.right - width - margin).max(work.left);
    let bottom = (max_x, work.bottom - height - margin);
    let Some(icon) = icon.filter(|i| i.right > i.left && i.bottom > i.top) else {
        return bottom;
    };
    let y = if icon.top >= work.bottom - 1 {
        work.bottom - height - margin
    } else if icon.bottom <= work.top + 1 {
        work.top + margin
    } else {
        return bottom;
    };
    let centre = (icon.left + icon.right) / 2 - width / 2;
    (centre.clamp(work.left + margin, max_x), y)
}

#[derive(Default)]
struct Shown {
    tiles: Vec<Tile>,
    recent: Vec<RecentItem>,
}

/// The flyout window. Rows are kept so clicks map back to features and entries.
pub struct FlyoutUi {
    window: crate::Flyout,
    shown: Rc<RefCell<Shown>>,
    /// The volume on show, in percent, and whether it is muted: the slider
    /// is only moved from here when the reading differs.
    volume: Rc<RefCell<Option<(i32, bool)>>>,
}

impl FlyoutUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = crate::Flyout::new()?;
        WINDOW.with(|w| *w.borrow_mut() = Some(window.as_weak()));
        SCREENS.with(|s| s.borrow_mut().clear());
        Ok(Self {
            window,
            shown: Rc::default(),
            volume: Rc::default(),
        })
    }

    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    pub fn set_look(&self, backdrop: bool, dark: bool) {
        self.window.set_backdrop(backdrop);
        self.window.set_dark(dark);
    }

    /// Logical height the content needs at its fixed 360 px width.
    pub fn wanted_height(&self) -> f32 {
        self.window.get_wanted_height()
    }

    /// `clipboard`: the Recent clipboard section is on show at all.
    pub fn set_content(&self, tiles: Vec<Tile>, recent: Vec<RecentItem>, clipboard: bool) {
        self.window.set_show_clipboard(clipboard);
        let mut shown = self.shown.borrow_mut();
        if shown.tiles != tiles {
            let rows: Vec<_> = tiles
                .iter()
                .enumerate()
                .map(|(id, tile)| crate::TileData {
                    id: id as i32,
                    label: tile.label.as_str().into(),
                    icon: tile.icon.into(),
                    on: tile.on,
                    action: tile.action,
                })
                .collect();
            self.window.set_tiles(Rc::new(VecModel::from(rows)).into());
            shown.tiles = tiles;
        }
        if shown.recent != recent {
            let labels: Vec<SharedString> =
                recent.iter().map(|row| row.label.as_str().into()).collect();
            self.window
                .set_recent(Rc::new(VecModel::from(labels)).into());
            shown.recent = recent;
        }
    }

    /// The output's volume (0..1) and mute; none hides the slider.
    pub fn set_volume(&self, level: Option<(f32, bool)>) {
        let level = level.map(|(v, muted)| ((v.clamp(0.0, 1.0) * 100.0).round() as i32, muted));
        self.window.set_show_volume(level.is_some());
        if *self.volume.borrow() != level
            && let Some((percent, muted)) = level
        {
            self.window.set_volume(percent as f32);
            self.window.set_muted(muted);
        }
        *self.volume.borrow_mut() = level;
    }

    /// `f(level)`, 0..1: the volume slider moved.
    pub fn on_volume(&self, f: impl Fn(f32) + 'static) {
        let shown = self.volume.clone();
        self.window.on_volume_moved(move |percent| {
            let percent = percent.round().clamp(0.0, 100.0) as i32;
            if let Some(level) = shown.borrow_mut().as_mut() {
                level.0 = percent;
            }
            f(percent as f32 / 100.0);
        });
    }

    /// `f(muted)`: the speaker was pressed.
    pub fn on_mute(&self, f: impl Fn(bool) + 'static) {
        let (shown, weak) = (self.volume.clone(), self.window.as_weak());
        self.window.on_mute_pressed(move || {
            let muted = !shown.borrow().is_some_and(|level| level.1);
            if let Some(level) = shown.borrow_mut().as_mut() {
                level.1 = muted;
            }
            if let Some(window) = weak.upgrade() {
                window.set_muted(muted);
            }
            f(muted);
        });
    }

    /// Today's screen time; none hides the line.
    pub fn set_usage(&self, line: Option<UsageLine>) {
        self.window.set_show_usage(line.is_some());
        if let Some(line) = line {
            self.window.set_usage_total(line.total.into());
            self.window.set_usage_detail(line.detail.into());
        }
    }

    /// The screen time line was pressed.
    pub fn on_usage(&self, f: impl Fn() + 'static) {
        self.window.on_usage(f);
    }

    /// The brightness sliders; none hides the section.
    pub fn set_screens(&self, screens: Vec<Screen>) {
        show_screens(screens);
    }

    /// The same, from the thread that asked the monitors.
    pub fn screens_sink(&self) -> impl Fn(Vec<Screen>) + Send + Clone + 'static {
        |screens| {
            let _ = slint::invoke_from_event_loop(move || show_screens(screens));
        }
    }

    /// `f(index, value)`: a slider moved; `index` as in [`Screen`].
    pub fn on_brightness(&self, f: impl Fn(usize, u32) + 'static) {
        self.window.on_brightness(move |row, value| {
            let Ok(value) = u32::try_from(value) else {
                return;
            };
            // Remembered without touching the model, so the drag goes on.
            let index = SCREENS.with(|s| {
                let mut s = s.borrow_mut();
                let screen = s.get_mut(row as usize)?;
                screen.now = value.min(screen.max);
                Some(screen.index)
            });
            if let Some(index) = index {
                f(index, value);
            }
        });
    }

    pub fn on_resized(&self, f: impl Fn() + 'static) {
        self.window.on_resized(f);
    }

    /// `f(key, on)`: a button was pressed; `on` is what a switch should
    /// now be.
    pub fn on_press(&self, f: impl Fn(&'static str, bool) + 'static) {
        let shown = self.shown.clone();
        self.window.on_toggle(move |id, on| {
            let key = shown.borrow().tiles.get(id as usize).map(|t| t.key);
            if let Some(key) = key {
                f(key, on);
            }
        });
    }

    /// `f(index, at)` names the history entry to put back on the clipboard.
    pub fn on_copy(&self, f: impl Fn(usize, u64) + 'static) {
        let shown = self.shown.clone();
        self.window.on_copy(move |row| {
            let item = shown.borrow().recent.get(row as usize).cloned();
            if let Some(item) = item {
                f(item.index, item.at);
            }
        });
    }

    pub fn on_settings(&self, f: impl Fn() + 'static) {
        self.window.on_settings(f);
    }

    pub fn on_dismiss(&self, f: impl Fn() + 'static) {
        self.window.on_dismiss(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_are_the_installed_ones_the_owner_kept() {
        let installed = [
            Feature::SmoothScroll,
            Feature::ScrollInverter,
            Feature::KeepAwake,
            Feature::ScreenRecorder,
        ];
        let all = tiles(&installed, &[], |key| key == "awake");
        let keys: Vec<_> = all.iter().map(|tile| tile.key).collect();
        assert_eq!(keys, ["awake", "record", "scroll"]);
        assert!(all[0].on && !all[1].on);
        assert!(all[1].action && !all[0].action);
        let fewer = tiles(&installed, &["scroll".into()], |_| true);
        assert_eq!(fewer.len(), 2);
        assert_eq!(fewer[1].label, "Stop recording");
        let island = tiles(&[Feature::KeepAwake, Feature::Notch], &[], |key| {
            key == "island"
        });
        assert_eq!(island[0].key, "island", "the island's switch leads");
        assert!(island[0].on && !island[0].action);
    }

    #[test]
    fn sections_need_their_feature_and_can_be_hidden() {
        let installed = [Feature::Brightness];
        assert!(shows("volume", &installed, &[]));
        assert!(shows("brightness", &installed, &[]));
        assert!(!shows("screentime", &installed, &[]), "not installed");
        assert!(!shows("brightness", &installed, &["brightness".into()]));
        assert!(!shows("nope", &installed, &[]));
        let (buttons, sections) = choices(&installed, &["volume".into()]);
        assert!(buttons.is_empty());
        let listed: Vec<_> = sections.iter().map(|c| (c.key, c.on)).collect();
        assert_eq!(listed, [("volume", false), ("brightness", true)]);
    }

    #[test]
    fn hiding_and_showing_keeps_the_list_clean() {
        let mut hidden = vec!["clipboard".to_string(), "gone".into()];
        set_hidden(&mut hidden, "mic", true);
        set_hidden(&mut hidden, "mic", true);
        assert_eq!(hidden, ["clipboard", "mic"]);
        set_hidden(&mut hidden, "clipboard", false);
        set_hidden(&mut hidden, "nope", true);
        assert_eq!(hidden, ["mic"]);
    }

    #[test]
    fn the_screen_time_line_names_the_top_two_apps() {
        let apps = [
            ("Chrome".to_string(), 6_000),
            ("Code".into(), 3_120),
            ("Slack".into(), 60),
        ];
        let line = usage_line(9_180, &apps);
        assert_eq!(line.total, "2h 33m");
        assert_eq!(line.detail, "Chrome 1h 40m \u{b7} Code 52m");
        let none = usage_line(0, &[]);
        assert_eq!(
            (none.total.as_str(), none.detail.as_str()),
            ("0m", "Nothing counted yet today")
        );
    }

    #[test]
    fn recent_pinned_first() {
        let mut history = History::default();
        history.push("first", 1);
        history.push("second", 2);
        history.push("third", 3);
        history.set_pinned(2, true); // "first"

        let labels: Vec<_> = recent(&history, 5).into_iter().map(|r| r.label).collect();
        assert_eq!(labels, ["first", "third", "second"]);
        assert_eq!(recent(&history, 2).len(), 2);
        let top = &recent(&history, 1)[0];
        assert_eq!((top.index, top.at), (2, 1), "rows say which entry to copy");
    }
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    const WORK: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };

    #[test]
    fn sits_above_the_icon_centred() {
        let icon = Rect {
            left: 1700,
            top: 1040,
            right: 1724,
            bottom: 1072,
        };
        assert_eq!(flyout_origin(Some(icon), WORK, (360, 400), 12), (1532, 620));
    }

    #[test]
    fn stays_inside_the_work_area() {
        let icon = Rect {
            left: 1890,
            top: 1040,
            right: 1914,
            bottom: 1072,
        };
        assert_eq!(flyout_origin(Some(icon), WORK, (360, 400), 12), (1548, 620));
    }

    #[test]
    fn without_an_icon_goes_bottom_right() {
        assert_eq!(flyout_origin(None, WORK, (360, 400), 12), (1548, 620));
    }

    #[test]
    fn icon_off_the_work_area_edge_falls_back() {
        // An icon in the hidden overflow reports a rect nowhere near the taskbar.
        let icon = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        assert_eq!(flyout_origin(Some(icon), WORK, (360, 400), 12), (1548, 620));
    }
}
