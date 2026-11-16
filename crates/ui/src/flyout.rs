//! The tray flyout: quick toggles and the last few clipboard entries.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, SharedString, VecModel};
use zeta_clipboard::History;
use zeta_core::Feature;

use crate::status::FeatureStatus;

const MAX_TILES: usize = 6;

/// A quick toggle; `on` is what the feature is actually doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub feature: Feature,
    pub label: String,
    pub on: bool,
}

/// One clipboard row; (index, at) name the entry to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    pub index: usize,
    pub at: u64,
    pub label: String,
}

/// Toggles for installed features, in a fixed order. `status` says whether
/// each one is really running (the app maps auto-clean and reverse scroll).
pub fn tiles(installed: &[Feature], status: impl Fn(Feature) -> FeatureStatus) -> Vec<Tile> {
    [
        (Feature::KeepAwake, "Keep awake"),
        (Feature::UrlCleaner, "Clean links"),
        (Feature::ScrollInverter, "Reverse scroll"),
    ]
    .into_iter()
    .filter(|(feature, _)| installed.contains(feature))
    .take(MAX_TILES)
    .map(|(feature, label)| Tile {
        feature,
        label: label.into(),
        on: status(feature) == FeatureStatus::Running,
    })
    .collect()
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

fn tile_icon(feature: Feature) -> &'static str {
    match feature {
        Feature::KeepAwake => "\u{E708}",
        Feature::UrlCleaner => "\u{E71B}",
        _ => "\u{E962}",
    }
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
}

impl FlyoutUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = crate::Flyout::new()?;
        WINDOW.with(|w| *w.borrow_mut() = Some(window.as_weak()));
        SCREENS.with(|s| s.borrow_mut().clear());
        Ok(Self {
            window,
            shown: Rc::default(),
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

    pub fn set_content(&self, tiles: Vec<Tile>, recent: Vec<RecentItem>) {
        let mut shown = self.shown.borrow_mut();
        if shown.tiles != tiles {
            let rows: Vec<_> = tiles
                .iter()
                .enumerate()
                .map(|(id, tile)| crate::TileData {
                    id: id as i32,
                    label: tile.label.as_str().into(),
                    icon: tile_icon(tile.feature).into(),
                    on: tile.on,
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

    pub fn on_toggle(&self, f: impl Fn(Feature, bool) + 'static) {
        let shown = self.shown.clone();
        self.window.on_toggle(move |id, on| {
            let feature = shown.borrow().tiles.get(id as usize).map(|t| t.feature);
            if let Some(feature) = feature {
                f(feature, on);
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
    fn tiles_only_installed() {
        let tiles = tiles(
            &[
                Feature::SmoothScroll,
                Feature::ScrollInverter,
                Feature::KeepAwake,
            ],
            |_| FeatureStatus::Off,
        );
        let features: Vec<_> = tiles.iter().map(|tile| tile.feature).collect();
        assert_eq!(features, [Feature::KeepAwake, Feature::ScrollInverter]);
        assert_eq!(tiles[0].label, "Keep awake");
        assert!(tiles.len() <= 6);
    }

    #[test]
    fn tile_for_failed_service_is_off() {
        let failed = tiles(&[Feature::KeepAwake], |_| {
            FeatureStatus::Failed("no power request".into())
        });
        assert!(!failed[0].on);
        let running = tiles(&[Feature::KeepAwake], |_| FeatureStatus::Running);
        assert!(running[0].on);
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
