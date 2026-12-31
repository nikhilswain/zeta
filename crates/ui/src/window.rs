// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings window: sidebar, search and page frame.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use zeta_core::{Feature, FeatureGroup};

use crate::features::{FeaturesTab, RowState, feature_rows};
use crate::home::{HomeCard, version_text};
use crate::nav::{self, Page, PageId};
use crate::notes::{NOTES, parse_notes};
use crate::pages::clean_url::{CleanUrlChange, CleanUrlView, LinkPicker, RuleGroupView};
use crate::pages::clipboard::{ClipRow, ClipboardAction, Thumbnail, clipboard_rows};
use crate::pages::island::{IslandChange, IslandView, shelf_status};
use crate::pages::keep_awake::{
    KeepAwakeChange, KeepAwakeView, battery_floor_at, battery_floor_options, duration_at,
    duration_options,
};
use crate::pages::monitor::MonitorView;
use crate::pages::ports::{PortInput, PortRow, port_rows, summary};
mod batteries;
pub use batteries::{BatteryChange, BatteryView};
mod cleaner;
mod displays;
mod focus;
pub use focus::{FocusChange, FocusView};
mod screen_time;
mod uninstaller;
mod updates;
pub use cleaner::{CleanerAction, CleanerNews};
pub use displays::{DisplayControl, DisplayView, DisplaysAction, DisplaysNews, ListView};
pub use screen_time::{ScreenTimeChange, skipped_name};
pub use uninstaller::{AppsAction, AppsNews};
pub use updates::{UpdatesAction, UpdatesNews};

use crate::pages::processes::{Line as ProcLine, ProcInput, ProcRow};
use crate::pages::scrolling::{
    ScrollChange, ScrollSection, ScrollView, frames_value, modifier_at, modifier_options,
};
use crate::pages::window_layout::{
    WindowLayoutChange, WindowLayoutView, gap_at, gap_options, margin_value,
};
use crate::search::{self, SearchEntry, SearchHit};
use crate::{
    Awake, CleanUrl, ClipRowData, Clips, Crumb, FeatureGroupData, FeatureRowData, Features,
    FeedRowData, Gauges, General, GroupFeatureData, Home, HomeCardData, MeasureData, Motion, Nav,
    NavEntry, Notch, Pad, PickerParamData, PortRowData, Ports, ProcRowData, Procs, ReleaseData,
    RuleGroupData, RuleRowData, SearchRow, SettingsWindow, ShortcutData, Wheel, WindowLayout,
};

/// How long a card stays highlighted after a search jump.
const HIGHLIGHT: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct State {
    installed: Vec<Feature>,
    settings_kept: Vec<Feature>,
    tab: Option<FeaturesTab>,
    awake: KeepAwakeView,
    layout: WindowLayoutView,
    focus: Option<FocusView>,
    batteries: Option<BatteryView>,
    clip_rows: Vec<ClipRow>,
    clip_total: usize,
    on_clip_search: Option<Rc<dyn Fn()>>,
    /// The last read of the listening ports; `None` when it failed.
    ports: Option<Vec<PortInput>>,
    port_rows: Vec<PortRow>,
    /// The last read of the running processes; `None` when it failed.
    procs: Option<Vec<ProcInput>>,
    /// Processor time per PID at the read before, and the time between.
    proc_before: std::collections::HashMap<u32, u64>,
    proc_elapsed: u64,
    proc_read_at: Option<std::time::Instant>,
    proc_rows: Vec<ProcRow>,
    /// What each line on the page is, and which apps are opened up.
    proc_lines: Vec<ProcLine>,
    proc_open: std::collections::HashSet<String>,
    /// What the question on screen will end: PIDs, force, name.
    proc_pending: Option<(Vec<u32>, bool, String)>,
    url_groups: Vec<RuleGroupView>,
    url_group_model: Option<Rc<VecModel<RuleGroupData>>>,
    picker: Option<LinkPicker>,
    picker_strip: Vec<bool>,
    scroll: ScrollView,
    /// What each setter last put on screen; an equal refresh is skipped so
    /// models are not replaced under focus or an open list.
    shown_installed: Option<Vec<Feature>>,
    shown_home: Option<Vec<HomeCard>>,
    shown_awake: bool,
    shown_layout: bool,
    shown_scroll: bool,
    /// Set only during a periodic refresh: after a user's own change the page
    /// is always rewritten, so a refused click never stays on screen.
    reuse: bool,
    index: Vec<SearchEntry>,
    hits: Vec<SearchHit>,
    on_navigate: Option<Rc<dyn Fn(Page)>>,
}

pub struct SettingsUi {
    window: SettingsWindow,
    state: Rc<RefCell<State>>,
    /// The Screen time page's rows, by app key.
    usage_keys: Rc<RefCell<Vec<String>>>,
}

impl SettingsUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = SettingsWindow::new()?;
        window
            .global::<crate::Shortcuts>()
            .on_chord(|text, ctrl, alt, shift, win| {
                crate::shortcut::chord(&text, ctrl, alt, shift, win)
                    .unwrap_or_default()
                    .into()
            });
        let state = Rc::new(RefCell::new(State {
            index: search::default_index(),
            ..State::default()
        }));
        let nav = window.global::<Nav>();

        nav.on_navigate({
            let (weak, state) = (window.as_weak(), state.clone());
            move |key| {
                if let (Some(window), Some(page)) = (weak.upgrade(), Page::from_key(&key)) {
                    navigate(&window, &state, page);
                }
            }
        });
        nav.on_step({
            let (weak, state) = (window.as_weak(), state.clone());
            move |delta| {
                let Some(window) = weak.upgrade() else { return };
                let keys: Vec<SharedString> = window
                    .global::<Nav>()
                    .get_entries()
                    .iter()
                    .filter(|entry| !entry.separator)
                    .map(|entry| entry.key)
                    .collect();
                let current = window.global::<Nav>().get_section();
                let at = keys.iter().position(|key| *key == current).unwrap_or(0) as i32;
                let next = (at + delta).clamp(0, keys.len() as i32 - 1) as usize;
                if let Some(page) = keys.get(next).and_then(|key| Page::from_key(key)) {
                    navigate(&window, &state, page);
                }
            }
        });
        nav.on_search({
            let (weak, state) = (window.as_weak(), state.clone());
            move |query| {
                let Some(window) = weak.upgrade() else { return };
                let mut state = state.borrow_mut();
                let installed = state.installed.clone();
                state.hits = search::search(&state.index, &query)
                    .into_iter()
                    .filter(|hit| page_visible(&hit.page, &installed))
                    .filter(|hit| match hit.setting.as_deref() {
                        Some("Window picker") => installed.contains(&Feature::WindowPicker),
                        Some("Battery tracker") => installed.contains(&Feature::BatteryTracker),
                        _ => true,
                    })
                    .collect();
                let rows: Vec<SearchRow> = state
                    .hits
                    .iter()
                    .map(|hit| SearchRow {
                        label: hit.label.as_str().into(),
                        setting: hit.setting.clone().unwrap_or_default().into(),
                    })
                    .collect();
                window.global::<Nav>().set_results(model(rows));
            }
        });
        nav.on_pick({
            let (weak, state) = (window.as_weak(), state.clone());
            move |index| {
                let Some(window) = weak.upgrade() else { return };
                let hit = state.borrow().hits.get(index as usize).cloned();
                let Some(hit) = hit else { return };
                let nav = window.global::<Nav>();
                nav.set_query(SharedString::new());
                nav.set_results(model(Vec::new()));
                state.borrow_mut().hits.clear();
                navigate(&window, &state, hit.page);
                if let Some(setting) = hit.setting {
                    nav.set_highlight(setting.into());
                    let weak = window.as_weak();
                    slint::Timer::single_shot(HIGHLIGHT, move || {
                        if let Some(window) = weak.upgrade() {
                            window.global::<Nav>().set_highlight(SharedString::new());
                        }
                    });
                }
            }
        });

        let home = window.global::<Home>();
        home.set_version(version_text().into());
        window
            .global::<General>()
            .set_version(version_text().into());
        let releases = parse_notes(NOTES);
        if let Some(latest) = releases.first() {
            home.set_latest_summary(latest.bullets.join(" · ").into());
        }
        home.set_releases(model(
            releases
                .into_iter()
                .map(|release| ReleaseData {
                    version: release.version.into(),
                    bullets: model(release.bullets.into_iter().map(Into::into).collect()),
                })
                .collect(),
        ));

        window.global::<Features>().on_select_tab({
            let (weak, state) = (window.as_weak(), state.clone());
            move |tab| {
                state.borrow_mut().tab = Some(match tab {
                    1 => FeaturesTab::Installed,
                    2 => FeaturesTab::Available,
                    3 => FeaturesTab::ComingLater,
                    _ => FeaturesTab::All,
                });
                if let Some(window) = weak.upgrade() {
                    refresh_features(&window, &state.borrow());
                }
            }
        });

        let ui = Self {
            window,
            state,
            usage_keys: Rc::default(),
        };
        ui.set_installed(&[]);
        ui.set_page(Page::Home);
        Ok(ui)
    }

    pub fn show(&self, page: Page) {
        self.set_page(page);
        let _ = self.window.show();
    }

    pub fn hide(&self) {
        let _ = self.window.hide();
    }

    pub fn set_installed(&self, installed: &[Feature]) {
        let unchanged = {
            let state = self.state.borrow();
            state.reuse && state.shown_installed.as_deref() == Some(installed)
        };
        if !unchanged {
            {
                let mut state = self.state.borrow_mut();
                state.installed = installed.to_vec();
                state.shown_installed = Some(installed.to_vec());
            }
            refresh_features(&self.window, &self.state.borrow());
            self.window
                .global::<Gauges>()
                .set_measures(model(measures(installed)));
            self.window
                .global::<Home>()
                .set_group_features(model(group_features(installed)));
            self.window
                .global::<Nav>()
                .set_entries(model(sidebar_entries(installed)));
        }
        let current = Page::from_key(&self.window.global::<Nav>().get_current());
        if !current.is_some_and(|page| page_visible(&page, installed)) {
            self.set_page(Page::Home);
        }
    }

    /// For the periodic refresh: inside `f`, views equal to what is already
    /// shown leave their models alone (keeps focus and open lists).
    pub fn refresh_unchanged(&self, f: impl FnOnce()) {
        self.state.borrow_mut().reuse = true;
        f();
        self.state.borrow_mut().reuse = false;
    }

    pub fn set_home(&self, cards: &[HomeCard]) {
        if self.state.borrow().reuse && self.state.borrow().shown_home.as_deref() == Some(cards) {
            return;
        }
        self.state.borrow_mut().shown_home = Some(cards.to_vec());
        let rows = cards
            .iter()
            .map(|card| HomeCardData {
                key: Page::Feature(card.page).key().into(),
                group: nav::group_of(card.page).id().into(),
                icon: page_icon(card.page).into(),
                title: card.title.as_str().into(),
                status: card.status.as_str().into(),
                failed: card.failed,
                keys: model(
                    card.shortcut
                        .as_deref()
                        .map(|keys| keys.split('+').map(Into::into).collect())
                        .unwrap_or_default(),
                ),
                has_switch: card.switch.is_some(),
                on: card.switch.unwrap_or(false),
            })
            .collect();
        self.window.global::<Home>().set_cards(model(rows));
    }

    /// The color picker page: the copy format (0 HEX, 1 RGB, 2 HSL) and the
    /// recent colors as HEX, newest first.
    pub fn set_color_picker(&self, format: u8, history: &[String]) {
        let swatches = self.window.global::<crate::Swatches>();
        let shown: Vec<String> = swatches
            .get_recent()
            .iter()
            .map(|s| s.hex.to_string())
            .collect();
        if swatches.get_format() != i32::from(format) {
            swatches.set_format(i32::from(format));
        }
        if shown != history {
            let rows = history
                .iter()
                .filter_map(|hex| {
                    let c = crate::color::Rgb::parse_hex(hex)?;
                    Some(crate::SwatchData {
                        hex: hex.as_str().into(),
                        color: slint::Color::from_rgb_u8(c.r, c.g, c.b),
                    })
                })
                .collect();
            swatches.set_recent(model(rows));
        }
    }

    /// The Scrolling page's side-button apps; hidden when `show` is false.
    pub fn set_side_buttons(&self, show: bool, apps: &[String]) {
        let wheel = self.window.global::<Wheel>();
        wheel.set_show_side(show);
        let shown: Vec<String> = wheel
            .get_side_apps()
            .iter()
            .map(|a| a.to_string())
            .collect();
        if shown != apps {
            wheel.set_side_apps(model(apps.iter().map(|a| a.as_str().into()).collect()));
        }
    }

    /// `f` returns why an add was refused.
    pub fn on_side_buttons(&self, f: impl Fn(SideChange) -> Option<String> + 'static) {
        let f = Rc::new(f);
        let wheel = self.window.global::<Wheel>();
        let g = f.clone();
        let weak = self.window.as_weak();
        wheel.on_side_add(move |entry| {
            let error = g(SideChange::Add(entry.to_string()));
            if let Some(window) = weak.upgrade() {
                let wheel = window.global::<Wheel>();
                if error.is_none() {
                    wheel.set_side_new("".into());
                }
                wheel.set_side_error(error.unwrap_or_default().into());
            }
        });
        let g = f.clone();
        wheel.on_side_remove(move |app| {
            g(SideChange::Remove(app.to_string()));
        });
        wheel.on_side_browse(move || {
            f(SideChange::Browse);
        });
    }

    /// For the Open dialog's thread: adds the program it picked.
    pub fn side_sender(&self) -> impl Fn(String) + Send + 'static {
        let weak = self.window.as_weak();
        move |path| {
            let _ = weak.upgrade_in_event_loop(move |window| {
                window.global::<Wheel>().invoke_side_add(path.into());
            });
        }
    }

    /// The pins on the command bar page: (name, target, missing).
    pub fn set_pins(&self, pins: &[(String, String, bool)]) {
        let global = self.window.global::<crate::Pins>();
        let shown: Vec<(String, String, bool)> = global
            .get_items()
            .iter()
            .map(|r| (r.name.to_string(), r.target.to_string(), r.missing))
            .collect();
        if shown == pins {
            return;
        }
        let rows = pins
            .iter()
            .map(|(name, target, missing)| {
                let glyph = if crate::launcher::is_link(target) {
                    "\u{E774}"
                } else if target.to_ascii_lowercase().ends_with(".exe")
                    || target.to_ascii_lowercase().ends_with(".lnk")
                {
                    "\u{E7AC}"
                } else if std::path::Path::new(target).is_dir() {
                    "\u{E8B7}"
                } else {
                    "\u{E8A5}"
                };
                crate::PinRowData {
                    name: name.as_str().into(),
                    target: target.as_str().into(),
                    glyph: glyph.into(),
                    missing: *missing,
                }
            })
            .collect();
        global.set_items(model(rows));
    }

    /// `f` returns why an add was refused, shown under the form.
    pub fn on_pins(&self, f: impl Fn(PinChange) -> Option<String> + 'static) {
        let f = Rc::new(f);
        let global = self.window.global::<crate::Pins>();
        let g = f.clone();
        global.on_browse(move || {
            g(PinChange::Browse);
        });
        let g = f.clone();
        global.on_browse_folder(move || {
            g(PinChange::BrowseFolder);
        });
        let g = f.clone();
        let weak = self.window.as_weak();
        global.on_add(move |name, address| {
            let error = g(PinChange::Add {
                name: name.trim().to_string(),
                address: address.to_string(),
            });
            if let Some(window) = weak.upgrade() {
                window
                    .global::<crate::Pins>()
                    .set_error(error.unwrap_or_default().into());
            }
        });
        let g = f.clone();
        global.on_remove(move |i| {
            if let Ok(i) = usize::try_from(i) {
                g(PinChange::Remove(i));
            }
        });
        global.on_up(move |i| {
            if let Ok(i) = usize::try_from(i) {
                f(PinChange::Up(i));
            }
        });
    }

    /// The website form under the pins is open.
    pub fn pin_form_open(&self) -> bool {
        self.window.global::<crate::Pins>().get_adding()
    }

    /// For the Open dialog's thread: pins the file it picked.
    pub fn pin_sender(&self) -> impl Fn(String) + Send + 'static {
        let weak = self.window.as_weak();
        move |path| {
            let _ = weak.upgrade_in_event_loop(move |window| {
                window
                    .global::<crate::Pins>()
                    .invoke_add("".into(), path.into());
            });
        }
    }

    /// The snippets page's list, as (trigger, text).
    pub fn set_snippets(&self, items: &[(String, String)]) {
        let snips = self.window.global::<crate::Snips>();
        let shown: Vec<(String, String)> = snips
            .get_items()
            .iter()
            .map(|r| (r.trigger.to_string(), r.text.to_string()))
            .collect();
        if shown == items {
            return;
        }
        let rows = items
            .iter()
            .map(|(trigger, text)| crate::SnippetRowData {
                trigger: trigger.as_str().into(),
                text: text.as_str().into(),
                preview: text.split_whitespace().collect::<Vec<_>>().join(" ").into(),
            })
            .collect();
        snips.set_items(model(rows));
    }

    /// `f` returns why a save was refused, shown under the form.
    pub fn on_snippets(&self, f: impl Fn(SnippetChange) -> Option<String> + 'static) {
        let f = Rc::new(f);
        let snips = self.window.global::<crate::Snips>();
        let g = f.clone();
        let weak = self.window.as_weak();
        snips.on_save(move |index, trigger, text| {
            let error = g(SnippetChange::Save {
                index: usize::try_from(index).ok(),
                trigger: trigger.trim().to_string(),
                text: text.to_string(),
            });
            if let Some(window) = weak.upgrade() {
                window
                    .global::<crate::Snips>()
                    .set_error(error.unwrap_or_default().into());
            }
        });
        snips.on_remove(move |index| {
            if let Ok(index) = usize::try_from(index) {
                f(SnippetChange::Remove(index));
            }
        });
    }

    pub fn on_color_picker(&self, f: impl Fn(ColorPickerChange) + 'static) {
        let f = Rc::new(f);
        let swatches = self.window.global::<crate::Swatches>();
        let g = f.clone();
        swatches.on_format_picked(move |i| g(ColorPickerChange::Format(i.clamp(0, 2) as u8)));
        let g = f.clone();
        swatches.on_copy(move |hex| g(ColorPickerChange::Copy(hex.to_string())));
        swatches.on_clear(move || f(ColorPickerChange::Clear));
    }

    pub fn set_keep_awake(&self, view: &KeepAwakeView) {
        {
            let mut state = self.state.borrow_mut();
            if state.reuse && state.shown_awake && state.awake == *view {
                return;
            }
            state.shown_awake = true;
        }
        let awake = self.window.global::<Awake>();
        awake.set_on(view.on);
        awake.set_status(view.status.as_str().into());
        awake.set_failed(view.failed);
        awake.set_include_display(view.include_display);
        let (labels, index) = duration_options(view.duration_minutes);
        awake.set_durations(model(labels.into_iter().map(Into::into).collect()));
        awake.set_duration(index as i32);
        let (labels, index) = battery_floor_options(view.battery_floor);
        awake.set_floors(model(labels.into_iter().map(Into::into).collect()));
        awake.set_floor(index as i32);
        self.state.borrow_mut().awake = view.clone();
    }

    pub fn on_keep_awake(&self, f: impl Fn(KeepAwakeChange) + 'static) {
        let f = Rc::new(f);
        let awake = self.window.global::<Awake>();
        awake.on_toggled({
            let f = f.clone();
            move |on| f(KeepAwakeChange::On(on))
        });
        awake.on_include_display_toggled({
            let f = f.clone();
            move |on| f(KeepAwakeChange::IncludeDisplay(on))
        });
        awake.on_duration_picked({
            let (f, state) = (f.clone(), self.state.clone());
            move |index| {
                let current = state.borrow().awake.duration_minutes;
                f(KeepAwakeChange::Duration(duration_at(
                    index as usize,
                    current,
                )));
            }
        });
        awake.on_floor_picked({
            let state = self.state.clone();
            move |index| {
                let current = state.borrow().awake.battery_floor;
                f(KeepAwakeChange::BatteryFloor(battery_floor_at(
                    index as usize,
                    current,
                )));
            }
        });
    }

    pub fn set_window_layout(&self, view: &WindowLayoutView) {
        {
            let mut state = self.state.borrow_mut();
            if state.reuse && state.shown_layout && state.layout == *view {
                return;
            }
            state.shown_layout = true;
        }
        let layout = self.window.global::<WindowLayout>();
        let (labels, index) = gap_options(view.window_gap);
        layout.set_window_gaps(model(labels.into_iter().map(Into::into).collect()));
        layout.set_window_gap(index as i32);
        let (labels, index) = gap_options(view.screen_gap);
        layout.set_screen_gaps(model(labels.into_iter().map(Into::into).collect()));
        layout.set_screen_gap(index as i32);
        layout.set_margin(view.margin_percent.round() as i32);
        layout.set_cycles(view.cycles_thirds);
        layout.set_shortcuts(model(
            view.shortcuts
                .iter()
                .map(|row| ShortcutData {
                    action: row.action.as_str().into(),
                    keys: model(row.keys.iter().map(|k| k.as_str().into()).collect()),
                    unavailable: row.unavailable,
                })
                .collect(),
        ));
        layout
            .set_unavailable_count(view.shortcuts.iter().filter(|r| r.unavailable).count() as i32);
        self.state.borrow_mut().layout = view.clone();
    }

    pub fn on_window_layout(&self, f: impl Fn(WindowLayoutChange) + 'static) {
        let f = Rc::new(f);
        let layout = self.window.global::<WindowLayout>();
        layout.on_window_gap_picked({
            let (f, state) = (f.clone(), self.state.clone());
            move |index| {
                let current = state.borrow().layout.window_gap;
                f(WindowLayoutChange::WindowGap(gap_at(
                    index as usize,
                    current,
                )));
            }
        });
        layout.on_screen_gap_picked({
            let (f, state) = (f.clone(), self.state.clone());
            move |index| {
                let current = state.borrow().layout.screen_gap;
                f(WindowLayoutChange::ScreenGap(gap_at(
                    index as usize,
                    current,
                )));
            }
        });
        layout.on_margin_edited({
            let f = f.clone();
            move |value| f(WindowLayoutChange::MarginPercent(margin_value(value)))
        });
        layout.on_cycles_toggled(move |on| f(WindowLayoutChange::CyclesThirds(on)));
    }

    /// Rows for the Clipboard page, filtered by its search box. `thumb` loads a
    /// picture entry's thumbnail.
    /// Which parts of the Clipboard page to show.
    pub fn set_clipboard_parts(&self, history: bool, paste_plain: bool) {
        let clips = self.window.global::<Clips>();
        clips.set_history_on(history);
        clips.set_paste_plain_on(paste_plain);
    }

    pub fn set_clipboard(
        &self,
        history: Option<&zeta_clipboard::History>,
        now: u64,
        thumb: &dyn Fn(&zeta_clipboard::ImageMeta) -> Option<Rc<Thumbnail>>,
    ) {
        let clips = self.window.global::<Clips>();
        let query = clips.get_query().to_string();
        let (rows, total, pinned) = match history {
            Some(history) => (
                clipboard_rows(history, &query, now, thumb),
                history.len(),
                history.iter().filter(|entry| entry.pinned).count(),
            ),
            None => (Vec::new(), 0, 0),
        };
        clips.set_total(total as i32);
        clips.set_pinned_count(pinned as i32);
        let mut state = self.state.borrow_mut();
        if state.clip_rows == rows && state.clip_total == total {
            return;
        }
        clips.set_rows(model(rows.iter().map(clip_row_data).collect()));
        state.clip_rows = rows;
        state.clip_total = total;
    }

    pub fn on_clipboard(&self, f: impl Fn(ClipboardAction) + 'static) {
        let f = Rc::new(f);
        let clips = self.window.global::<Clips>();
        let row = {
            let state = self.state.clone();
            move |position: i32| {
                let state = state.borrow();
                let row = state.clip_rows.get(usize::try_from(position).ok()?)?;
                Some((row.index, row.at))
            }
        };
        clips.on_copy({
            let (f, row) = (f.clone(), row.clone());
            move |position| {
                if let Some((index, at)) = row(position) {
                    f(ClipboardAction::Copy(index, at));
                }
            }
        });
        clips.on_pin({
            let (f, row) = (f.clone(), row.clone());
            move |position, pinned| {
                if let Some((index, at)) = row(position) {
                    f(ClipboardAction::Pin(index, at, pinned));
                }
            }
        });
        clips.on_delete({
            let f = f.clone();
            move |position| {
                if let Some((index, at)) = row(position) {
                    f(ClipboardAction::Delete(index, at));
                }
            }
        });
        clips.on_clear_unpinned(move || f(ClipboardAction::ClearUnpinned));
        let state = self.state.clone();
        clips.on_search(move |_| {
            let hook = state.borrow().on_clip_search.clone();
            if let Some(hook) = hook {
                hook();
            }
        });
    }

    /// The page shown is `page`.
    pub fn showing(&self, page: PageId) -> bool {
        self.window.global::<Nav>().get_current() == Page::Feature(page).key()
    }

    /// How long the scratchpad keeps notes, in days (0 keeps them).
    pub fn set_scratchpad(&self, view: &WorkspaceView) {
        let index = crate::scratchpad::RETENTION_DAYS
            .iter()
            .position(|days| *days == view.retention_days)
            .unwrap_or(0);
        let pad = self.window.global::<Pad>();
        pad.set_retention(index as i32);
        pad.set_board(view.board);
        pad.set_drops(view.drops);
        pad.set_capture(view.capture);
        pad.set_capture_key(view.capture_key.as_str().into());
        pad.set_carry(view.carry);
        pad.set_evening(view.evening);
        pad.set_glance(view.glance);
        pad.set_chime(view.chime);
    }

    /// Sample processes with Discord opened up (a smoke shot).
    pub fn smoke_processes(&self) {
        let p = |pid, parent, name: &str, cpu_time, mb: u64| ProcInput {
            pid,
            parent,
            name: name.into(),
            path: Some(format!("C:\\Apps\\{name}")),
            cpu_time,
            memory: mb * 1024 * 1024,
        };
        let before = [
            p(36776, 1, "Dia.exe", 0, 4100),
            p(30296, 36776, "Dia.exe", 0, 254),
            p(50448, 1, "Discord.exe", 0, 423),
            p(14212, 50448, "Discord.exe", 0, 62),
            p(14300, 50448, "Discord.exe", 0, 40),
            p(13020, 1, "node.exe", 0, 286),
            p(std::process::id(), 1, "zeta.exe", 0, 175),
            p(700, 1, "csrss.exe", 0, 6),
        ];
        self.set_processes(Some(before.to_vec()));
        let mut later = before.to_vec();
        for (item, used) in later
            .iter_mut()
            .zip([700_000, 8_000, 44_000, 26_000, 2_000, 10_000, 8_000, 0])
        {
            item.cpu_time = used;
        }
        self.state.borrow_mut().proc_read_at =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(250));
        self.set_processes(Some(later));
        self.window.global::<Procs>().invoke_act(1, 6);
    }

    /// Only the Calendars section, with sample feeds (a smoke shot).
    pub fn smoke_calendars(&self) {
        self.window.global::<Pad>().set_calendars_only(true);
        let row = |name: &str, detail: &str, failed: bool, color: u8| FeedRow {
            name: name.into(),
            detail: detail.into(),
            failed,
            color,
        };
        self.set_calendars(&[
            row(
                "Work",
                "Updated 5 min ago · outlook.office365.com",
                false,
                0,
            ),
            row("Family", "Updated just now · calendar.google.com", false, 2),
            row(
                "Holidays",
                "The calendar did not answer; showing the copy from 2 h ago",
                true,
                4,
            ),
        ]);
    }

    /// The OCR languages Windows has, for the Screen text capture page.
    pub fn set_screen_text_languages(&self, languages: &str) {
        self.window
            .global::<crate::ScreenText>()
            .set_languages(languages.into());
    }

    pub fn set_command_tools(&self, bar: bool, picker: bool) {
        let controls = self.window.global::<crate::Commands>();
        controls.set_bar(bar);
        controls.set_picker(picker);
    }

    pub fn set_command_bar_key(&self, key: &str, error: &str) {
        let bar = self.window.global::<crate::Commands>();
        bar.set_key(key.into());
        bar.set_key_error(error.into());
    }

    pub fn on_command_bar_key(&self, f: impl Fn(String) + 'static) {
        self.window
            .global::<crate::Commands>()
            .on_set_key(move |key| f(key.to_string()));
    }

    /// A shortcut box started (true) or stopped (false) listening for keys.
    pub fn on_shortcut_recording(&self, f: impl Fn(bool) + 'static) {
        self.window.global::<crate::Shortcuts>().on_recording(f);
    }

    pub fn set_screenshot_key(&self, key: &str, error: &str) {
        let snaps = self.window.global::<crate::Snaps>();
        snaps.set_key(key.into());
        snaps.set_key_error(error.into());
    }

    pub fn on_screenshot_key(&self, f: impl Fn(String) + 'static) {
        self.window
            .global::<crate::Snaps>()
            .on_set_key(move |key| f(key.to_string()));
    }

    pub fn set_screenshot_copy(&self, on: bool) {
        self.window.global::<crate::Snaps>().set_copy(on);
    }

    pub fn on_screenshot_copy(&self, f: impl Fn(bool) + 'static) {
        self.window.global::<crate::Snaps>().on_set_copy(f);
    }

    pub fn set_recorder_key(&self, key: &str, error: &str) {
        let recorder = self.window.global::<crate::Recorder>();
        recorder.set_key(key.into());
        recorder.set_key_error(error.into());
    }

    pub fn set_recorder(&self, pointer: bool, copy: bool, folder: &str) {
        let recorder = self.window.global::<crate::Recorder>();
        recorder.set_pointer(pointer);
        recorder.set_copy(copy);
        recorder.set_folder(folder.into());
    }

    pub fn on_recorder(&self, f: impl Fn(RecorderChange) + 'static) {
        let f = Rc::new(f);
        let recorder = self.window.global::<crate::Recorder>();
        let g = f.clone();
        recorder.on_set_key(move |key| g(RecorderChange::Key(key.to_string())));
        let g = f.clone();
        recorder.on_set_pointer(move |on| g(RecorderChange::Pointer(on)));
        let g = f.clone();
        recorder.on_set_copy(move |on| g(RecorderChange::Copy(on)));
        recorder.on_open_folder(move || f(RecorderChange::OpenFolder));
    }

    pub fn set_capture_error(&self, error: &str) {
        self.window.global::<Pad>().set_capture_error(error.into());
    }

    /// The calendar feeds on the Workspace page.
    pub fn set_calendars(&self, feeds: &[FeedRow]) {
        let pad = self.window.global::<Pad>();
        let rows: Vec<FeedRowData> = feeds
            .iter()
            .map(|f| FeedRowData {
                name: f.name.as_str().into(),
                detail: f.detail.as_str().into(),
                failed: f.failed,
                color: i32::from(f.color),
            })
            .collect();
        if pad.get_feeds().iter().ne(rows.iter().cloned()) {
            pad.set_feeds(ModelRc::new(VecModel::from(rows)));
        }
    }

    /// Why the address typed could not be added; "" clears it.
    pub fn set_feed_error(&self, error: &str) {
        self.window.global::<Pad>().set_feed_error(error.into());
    }

    pub fn on_scratchpad(&self, f: impl Fn(ScratchpadChange) + 'static) {
        let f = Rc::new(f);
        let pad = self.window.global::<Pad>();
        pad.on_open({
            let f = f.clone();
            move || f(ScratchpadChange::Open)
        });
        pad.on_add_feed({
            let f = f.clone();
            move |name, url| {
                f(ScratchpadChange::AddFeed {
                    name: name.to_string(),
                    url: url.to_string(),
                })
            }
        });
        pad.on_remove_feed({
            let f = f.clone();
            move |index| {
                if let Ok(index) = usize::try_from(index) {
                    f(ScratchpadChange::RemoveFeed(index));
                }
            }
        });
        pad.on_refresh_feeds({
            let f = f.clone();
            move || f(ScratchpadChange::RefreshFeeds)
        });
        pad.on_cycle_color({
            let f = f.clone();
            move |index| {
                if let Ok(index) = usize::try_from(index) {
                    f(ScratchpadChange::CycleColor(index));
                }
            }
        });
        pad.on_set_board({
            let f = f.clone();
            move |on| f(ScratchpadChange::Board(on))
        });
        pad.on_set_switch({
            let f = f.clone();
            move |key, on| {
                let switch = match key.as_str() {
                    "drops" => WorkspaceSwitch::Drops,
                    "capture" => WorkspaceSwitch::Capture,
                    "carry" => WorkspaceSwitch::Carry,
                    "evening" => WorkspaceSwitch::Evening,
                    "glance" => WorkspaceSwitch::Glance,
                    "chime" => WorkspaceSwitch::Chime,
                    _ => return,
                };
                f(ScratchpadChange::Switch(switch, on));
            }
        });
        pad.on_set_capture_key({
            let f = f.clone();
            move |key| f(ScratchpadChange::CaptureKey(key.to_string()))
        });
        pad.on_set_retention(move |index| {
            let days = usize::try_from(index)
                .ok()
                .and_then(|i| crate::scratchpad::RETENTION_DAYS.get(i).copied())
                .unwrap_or(0);
            f(ScratchpadChange::Retention(days));
        });
    }

    /// A new read of the listening ports, `None` when it failed.
    /// Port rows offer Stop while Kill process is installed.
    pub fn set_ports_can_stop(&self, on: bool) {
        self.window.global::<Ports>().set_can_stop(on);
    }

    pub fn set_ports(&self, listeners: Option<Vec<PortInput>>) {
        self.state.borrow_mut().ports = listeners;
        show_ports(&self.window, &self.state);
    }

    pub fn on_ports(&self, f: impl Fn(PortsAction) + 'static) {
        let f = Rc::new(f);
        let ports = self.window.global::<Ports>();
        ports.on_refresh({
            let f = f.clone();
            move || f(PortsAction::Refresh)
        });
        let (state, g) = (self.state.clone(), f.clone());
        ports.on_copy(move |index| {
            let port = usize::try_from(index)
                .ok()
                .and_then(|i| state.borrow().port_rows.get(i).map(|row| row.port));
            if let Some(port) = port {
                g(PortsAction::Copy(port.to_string()));
            }
        });
        let (state, g) = (self.state.clone(), f);
        ports.on_stop(move |index| {
            let row = usize::try_from(index)
                .ok()
                .and_then(|i| state.borrow().port_rows.get(i).cloned());
            if let Some(row) = row {
                g(PortsAction::Stop {
                    pid: row.pid,
                    name: row.process,
                });
            }
        });
        let (weak, state) = (self.window.as_weak(), self.state.clone());
        ports.on_search(move |_| {
            if let Some(window) = weak.upgrade() {
                show_ports(&window, &state);
            }
        });
    }

    /// The search text changed; call `set_clipboard` again.
    pub fn on_clipboard_search(&self, f: impl Fn() + 'static) {
        self.state.borrow_mut().on_clip_search = Some(Rc::new(f));
    }

    pub fn set_clean_url(&self, view: &CleanUrlView) {
        let clean = self.window.global::<CleanUrl>();
        clean.set_auto(view.auto_clean);
        let mut state = self.state.borrow_mut();

        // Update groups in place so a group the user opened stays open.
        let rows: Vec<RuleGroupData> = view.groups.iter().map(rule_group_data).collect();
        match &state.url_group_model {
            Some(existing) if existing.row_count() == rows.len() => {
                for (index, (group, row)) in view.groups.iter().zip(rows).enumerate() {
                    if state.url_groups.get(index) != Some(group) {
                        existing.set_row_data(index, row);
                    }
                }
            }
            _ => {
                let fresh = Rc::new(VecModel::from(rows));
                clean.set_groups(ModelRc::from(fresh.clone()));
                state.url_group_model = Some(fresh);
            }
        }
        state.url_groups = view.groups.clone();

        if state.picker != view.picker {
            let picker = view.picker.clone();
            state.picker_strip = picker
                .iter()
                .flat_map(|p| p.params.iter().map(|param| param.tracking))
                .collect();
            clean.set_has_link(picker.is_some());
            clean.set_link(
                picker
                    .as_ref()
                    .map(|p| p.link.as_str())
                    .unwrap_or("")
                    .into(),
            );
            clean.set_host(
                picker
                    .as_ref()
                    .map(|p| p.host.as_str())
                    .unwrap_or("")
                    .into(),
            );
            clean.set_params(model(
                picker
                    .iter()
                    .flat_map(|p| p.params.iter())
                    .map(|param| PickerParamData {
                        name: param.name.as_str().into(),
                        value: param.value.as_str().into(),
                        tracking: param.tracking,
                        strip: param.tracking,
                    })
                    .collect(),
            ));
            state.picker = picker;
        }
    }

    /// Outcome of "Clean now".
    pub fn set_clean_result(&self, text: &str) {
        self.window.global::<CleanUrl>().set_result(text.into());
    }

    /// Message under the add-rule box; an empty `error` also clears the box.
    pub fn set_rule_error(&self, error: &str) {
        let clean = self.window.global::<CleanUrl>();
        clean.set_rule_error(error.into());
        if error.is_empty() {
            clean.set_new_rule("".into());
        }
    }

    pub fn on_clean_url(&self, f: impl Fn(CleanUrlChange) + 'static) {
        let f = Rc::new(f);
        let clean = self.window.global::<CleanUrl>();
        clean.on_auto_toggled({
            let f = f.clone();
            move |on| f(CleanUrlChange::AutoClean(on))
        });
        clean.on_clean_now({
            let (f, state) = (f.clone(), self.state.clone());
            move || {
                let (link, strip) = {
                    let state = state.borrow();
                    let link = state
                        .picker
                        .as_ref()
                        .map(|p| p.link.clone())
                        .unwrap_or_default();
                    (link, state.picker_strip.clone())
                };
                f(CleanUrlChange::CleanNow { link, strip });
            }
        });
        clean.on_strip_toggled({
            let state = self.state.clone();
            move |index, on| {
                if let Some(flag) = state.borrow_mut().picker_strip.get_mut(index as usize) {
                    *flag = on;
                }
            }
        });
        clean.on_always_strip({
            let (f, state) = (f.clone(), self.state.clone());
            move |index| {
                let target = {
                    let state = state.borrow();
                    state.picker.as_ref().and_then(|p| {
                        let param = p.params.get(index as usize)?;
                        Some((p.host.clone(), param.name.clone()))
                    })
                };
                if let Some((host, name)) = target {
                    f(CleanUrlChange::AlwaysStrip { host, name });
                }
            }
        });
        clean.on_rule_toggled({
            let f = f.clone();
            move |site, name, on| {
                f(CleanUrlChange::SetRule {
                    site: site.into(),
                    name: name.into(),
                    on,
                })
            }
        });
        clean.on_rule_deleted({
            let f = f.clone();
            move |site, name| {
                f(CleanUrlChange::DeleteRule {
                    site: site.into(),
                    name: name.into(),
                })
            }
        });
        clean.on_rule_added(move |text| f(CleanUrlChange::AddRule(text.into())));
    }

    pub fn set_scroll(&self, view: &ScrollView) {
        {
            let mut state = self.state.borrow_mut();
            if state.reuse && state.shown_scroll && state.scroll == *view {
                return;
            }
            state.shown_scroll = true;
        }
        let wheel = self.window.global::<Wheel>();
        wheel.set_on(view.on);
        wheel.set_status(view.status.as_str().into());
        wheel.set_failed(view.failed);
        let shows = |section| view.sections.contains(&section);
        wheel.set_show_reverse(shows(ScrollSection::Reverse));
        wheel.set_show_sideways(shows(ScrollSection::Sideways));
        wheel.set_show_smooth(shows(ScrollSection::Smooth));
        wheel.set_show_linear(shows(ScrollSection::Linear));
        wheel.set_vertical(i32::from(view.invert_vertical));
        wheel.set_horizontal(i32::from(view.invert_horizontal));
        let (labels, index) = modifier_options(&view.modifier);
        wheel.set_modifiers(model(labels.into_iter().map(Into::into).collect()));
        wheel.set_modifier(index as i32);
        wheel.set_smooth(view.smooth);
        wheel.set_frames(frames_value(view.frames as i32) as i32);
        wheel.set_linear(view.linear);
        wheel.set_drag_on(view.drag_on);
        wheel.set_drag_failed(view.drag_failed);
        wheel.set_drag_trigger(view.drag_trigger as i32);
        wheel.set_drag_gesture(view.drag_gesture as i32);
        wheel.set_drag_speed(view.drag_speed as i32);
        wheel.set_drag_reverse(view.drag_reverse);
        wheel.set_excluded(model(
            view.excluded
                .iter()
                .map(|app| app.as_str().into())
                .collect(),
        ));
        wheel.set_has_touchpad(view.touchpad_reversed.is_some());
        wheel.set_touchpad_reversed(view.touchpad_reversed.unwrap_or(false));
        self.state.borrow_mut().scroll = view.clone();
    }

    /// The Monitor page's readings; rows change in place so the page does
    /// not redraw from scratch every refresh.
    pub fn set_monitor(&self, view: &MonitorView) {
        let gauges = self.window.global::<Gauges>();
        gauges.set_reading(view.reading);
        let cards = view.cards.iter().map(crate::island::card_data).collect();
        let drives = view.drives.iter().map(crate::island::row_data).collect();
        let chips = view.chips.iter().map(crate::island::row_data).collect();
        let devices = view.devices.iter().map(crate::island::row_data).collect();
        if let Some(fresh) = in_place(gauges.get_devices(), devices) {
            gauges.set_devices(fresh);
        }
        if let Some(fresh) = in_place(gauges.get_cards(), cards) {
            gauges.set_cards(fresh);
        }
        if let Some(fresh) = in_place(gauges.get_drives(), drives) {
            gauges.set_drives(fresh);
        }
        if let Some(fresh) = in_place(gauges.get_chips(), chips) {
            gauges.set_chips(fresh);
        }
    }

    pub fn set_island(&self, view: &IslandView) {
        let notch = self.window.global::<Notch>();
        notch.set_island_installed(view.island_installed);
        notch.set_on(view.on);
        notch.set_hide_fullscreen(view.hide_fullscreen);
        notch.set_gestures(view.gestures);
        notch.set_show_recording(view.show_recording);
        notch.set_show_jobs(view.show_jobs);
        notch.set_show_controls(view.show_controls);
        notch.set_shelf_installed(view.shelf_installed);
        notch.set_shelf_status(shelf_status(view.shelf_count).into());
        notch.set_shelf_empty(view.shelf_count == 0);
        notch.set_shake(view.shake);
        notch.set_lyrics_online(view.lyrics_online);
        notch.set_position(view.position as i32);
        notch.set_look(view.look as i32);
        notch.set_opens(i32::from(view.open_on_click));
        notch.set_follow(view.follow_app);
        notch.set_border(view.border as i32);
        notch.set_border_color(view.border_color as i32);
        notch.set_border_animated(view.border_animated);
        notch.set_menu(view.menu as i32);
        notch.set_quick(view.quick);
        notch.set_quick_slots(model(view.quick_slots.iter().map(|s| *s as i32).collect()));
        notch.set_quick_labels(model(view.quick_labels.iter().map(Into::into).collect()));
        notch.set_island_width(view.width as f32);
        notch.set_quick_names(model(
            std::iter::once("Remove")
                .chain(crate::island::quick::ACTIONS.iter().map(|a| a.1))
                .map(Into::into)
                .collect(),
        ));
        notch.set_quick_icons(model(
            std::iter::once("\u{E74D}")
                .chain(crate::island::quick::ACTIONS.iter().map(|a| a.2))
                .map(Into::into)
                .collect(),
        ));
        let rows: Vec<crate::SectionRow> = view
            .sections
            .iter()
            .map(|s| crate::SectionRow {
                name: s.name.into(),
                icon: s.icon.into(),
                shown: s.shown,
                installed: s.installed,
                tint: slint::Color::from_rgb_u8(s.tint[0], s.tint[1], s.tint[2]),
            })
            .collect();
        if let Some(fresh) = in_place(notch.get_sections(), rows) {
            notch.set_sections(fresh);
        }
        if notch.get_section() >= view.sections.len() as i32 {
            notch.set_section(0);
        }
    }

    /// The row chosen in the Island page's list of sections.
    pub fn island_section(&self) -> usize {
        self.window.global::<Notch>().get_section().max(0) as usize
    }

    /// The picture of the open island beside the list.
    pub fn set_island_preview(&self, image: slint::Image) {
        let (notch, scale) = (
            self.window.global::<Notch>(),
            self.window.window().scale_factor(),
        );
        let size = image.size();
        notch.set_picture_width(size.width as f32 / scale);
        notch.set_picture_height(size.height as f32 / scale);
        notch.set_preview(image);
    }

    /// The room the picture has on the page, in pixels.
    pub fn island_preview_room(&self) -> (u32, u32) {
        let (notch, scale) = (
            self.window.global::<Notch>(),
            self.window.window().scale_factor(),
        );
        let px = |v: f32| (v * scale).floor().max(0.0) as u32;
        (
            px(notch.get_preview_width()),
            px(notch.get_preview_height()),
        )
    }

    /// Another section was chosen in the list.
    pub fn on_island_section(&self, f: impl Fn() + 'static) {
        self.window
            .global::<Notch>()
            .on_section_picked(move |_| f());
    }

    /// Only the list of sections and its preview, with `row` chosen (a
    /// smoke shot).
    pub fn smoke_island_sections(&self, row: usize) {
        let notch = self.window.global::<Notch>();
        notch.set_sections_only(true);
        notch.set_section(row as i32);
    }

    pub fn on_island(&self, f: impl Fn(IslandChange) + 'static) {
        let f = Rc::new(f);
        let notch = self.window.global::<Notch>();
        let send = |make: fn(bool) -> IslandChange| {
            let f = f.clone();
            move |on: bool| f(make(on))
        };
        notch.on_on_toggled(send(IslandChange::On));
        notch.on_hide_fullscreen_toggled(send(IslandChange::HideFullscreen));
        notch.on_gestures_toggled(send(IslandChange::Gestures));
        notch.on_show_recording_toggled(send(IslandChange::ShowRecording));
        notch.on_show_jobs_toggled(send(IslandChange::ShowJobs));
        notch.on_show_controls_toggled(send(IslandChange::ShowControls));
        notch.on_shake_toggled(send(IslandChange::Shake));
        notch.on_lyrics_online_toggled(send(IslandChange::LyricsOnline));
        notch.on_follow_toggled(send(IslandChange::FollowApp));
        notch.on_border_animated_toggled(send(IslandChange::BorderAnimated));
        notch.on_quick_toggled(send(IslandChange::Quick));
        let g = f.clone();
        notch.on_menu_picked(move |i| g(IslandChange::Menu(i.max(0) as usize)));
        let g = f.clone();
        let weak = self.window.as_weak();
        notch.on_quick_picked(move |slot, choice| {
            if choice <= 0
                && let Some(window) = weak.upgrade()
            {
                window.global::<Notch>().set_quick_chosen(-1);
            }
            g(IslandChange::QuickSlot(
                slot.max(0) as usize,
                choice.max(0) as usize,
            ))
        });
        // How many buttons a side has, leaving out the one in `but`.
        let on_side = |notch: &Notch, side: usize, but: Option<usize>| {
            let slots = notch.get_quick_slots();
            (side * 3..side * 3 + 3)
                .filter(|slot| Some(*slot) != but)
                .filter(|slot| slots.row_data(*slot).is_some_and(|choice| choice != 0))
                .count()
        };
        let (g, weak) = (f.clone(), self.window.as_weak());
        notch.on_quick_moved(move |slot, side, at| {
            let Some(window) = weak.upgrade() else { return };
            let notch = window.global::<Notch>();
            let (slot, side, at) = (slot.max(0) as usize, side.clamp(0, 2) as usize, at.max(0));
            let others = on_side(&notch, side, Some(slot));
            if slot / 3 != side && others >= crate::island::quick::PER_SIDE {
                return;
            }
            let at = (at as usize).min(others);
            notch.set_quick_chosen((side * 3 + at) as i32);
            if side * 3 + at != slot {
                g(IslandChange::QuickMove(slot, side, at));
            }
        });
        let g = f.clone();
        notch.on_quick_named(move |slot, name| {
            g(IslandChange::QuickName(
                slot.max(0) as usize,
                name.trim().to_string(),
            ))
        });
        let g = f.clone();
        notch.on_width_picked(move |width| g(IslandChange::Width(width.round().max(0.0) as u32)));
        // The handle on the picture was dragged this far, as the page measures.
        let (g, weak) = (f.clone(), self.window.as_weak());
        notch.on_width_dragged(move |by| {
            let Some(window) = weak.upgrade() else { return };
            let notch = window.global::<Notch>();
            let (width, drawn) = (notch.get_island_width(), notch.get_picture_width());
            if width <= 0.0 || drawn <= 0.0 {
                return;
            }
            // The island grows on both sides, so the edge moves half as far.
            let (least, most) = crate::island::quick::WIDTHS;
            let wanted = (width + 2.0 * by * (width + 6.0) / drawn).clamp(least, most);
            let wanted = (wanted / 10.0).round() * 10.0;
            if wanted != width {
                notch.set_island_width(wanted);
                g(IslandChange::Width(wanted as u32));
            }
        });
        let (g, weak) = (f.clone(), self.window.as_weak());
        notch.on_quick_added(move |side| {
            let Some(window) = weak.upgrade() else { return };
            let notch = window.global::<Notch>();
            let side = side.clamp(0, 2) as usize;
            let there = on_side(&notch, side, None);
            if there < crate::island::quick::PER_SIDE {
                notch.set_quick_chosen((side * 3 + there) as i32);
                g(IslandChange::QuickAdd(side));
            }
        });
        let g = f.clone();
        notch.on_section_toggled(move |at, on| {
            g(IslandChange::SectionShown(at.max(0) as usize, on))
        });
        // The chosen row stays chosen wherever a move leaves it.
        let moved = {
            let (g, weak) = (f.clone(), self.window.as_weak());
            move |from: i32, to: i32| {
                let Some(window) = weak.upgrade() else { return };
                let notch = window.global::<Notch>();
                let rows = notch.get_sections().row_count() as i32;
                if from < 0 || to < 0 || from >= rows || to >= rows || from == to {
                    return;
                }
                let (from, to) = (from as usize, to as usize);
                let chosen = notch.get_section().max(0) as usize;
                notch.set_section(crate::island::quick::follow(chosen, from, to) as i32);
                g(IslandChange::SectionDrop(from, to));
            }
        };
        let g = moved.clone();
        notch.on_section_moved(move |at, up| g(at, if up { at - 1 } else { at + 1 }));
        notch.on_section_dropped(moved);
        let g = f.clone();
        notch.on_border_picked(move |i| g(IslandChange::Border(i.max(0) as usize)));
        let g = f.clone();
        notch.on_border_color_picked(move |i| g(IslandChange::BorderColor(i.max(0) as usize)));
        let g = f.clone();
        notch.on_position_picked(move |i| g(IslandChange::Position(i.max(0) as usize)));
        let g = f.clone();
        notch.on_look_picked(move |i| g(IslandChange::Look(i.max(0) as usize)));
        let g = f.clone();
        notch.on_opens_picked(move |i| g(IslandChange::OpenOnClick(i == 1)));
        notch.on_clear_shelf(move || f(IslandChange::ClearShelf));
    }

    /// Message under the add-app box; an empty `error` also clears the box.
    pub fn set_app_error(&self, error: &str) {
        let wheel = self.window.global::<Wheel>();
        wheel.set_app_error(error.into());
        if error.is_empty() {
            wheel.set_new_app("".into());
        }
    }

    /// For a file picker on another thread: hands a chosen program back to the
    /// page as if it had been typed in.
    pub fn exclude_sender(&self) -> impl Fn(String) + Send + 'static {
        let weak = self.window.as_weak();
        move |path| {
            let _ = weak.upgrade_in_event_loop(move |window| {
                window.global::<Wheel>().invoke_exclude(path.into());
            });
        }
    }

    pub fn on_scroll(&self, f: impl Fn(ScrollChange) + 'static) {
        let f = Rc::new(f);
        let wheel = self.window.global::<Wheel>();
        let send = |make: fn(bool) -> ScrollChange| {
            let f = f.clone();
            move |on: bool| f(make(on))
        };
        wheel.on_toggled(send(ScrollChange::On));
        wheel.on_smooth_toggled(send(ScrollChange::Smooth));
        wheel.on_linear_toggled(send(ScrollChange::Linear));
        wheel.on_drag_toggled(send(ScrollChange::DragOn));
        wheel.on_drag_reverse_toggled(send(ScrollChange::DragReverse));
        let pick = |make: fn(usize) -> ScrollChange| {
            let f = f.clone();
            move |index: i32| f(make(index.max(0) as usize))
        };
        wheel.on_drag_trigger_picked(pick(ScrollChange::DragTrigger));
        wheel.on_drag_gesture_picked(pick(ScrollChange::DragGesture));
        wheel.on_drag_speed_picked(pick(ScrollChange::DragSpeed));
        wheel.on_vertical_picked({
            let f = f.clone();
            move |index| f(ScrollChange::InvertVertical(index == 1))
        });
        wheel.on_horizontal_picked({
            let f = f.clone();
            move |index| f(ScrollChange::InvertHorizontal(index == 1))
        });
        wheel.on_modifier_picked({
            let (f, state) = (f.clone(), self.state.clone());
            move |index| {
                let current = state.borrow().scroll.modifier.clone();
                f(ScrollChange::Modifier(modifier_at(
                    index as usize,
                    &current,
                )));
            }
        });
        wheel.on_frames_edited({
            let f = f.clone();
            move |value| f(ScrollChange::Frames(frames_value(value)))
        });
        wheel.on_exclude({
            let f = f.clone();
            move |text| f(ScrollChange::Exclude(text.into()))
        });
        wheel.on_unexclude({
            let f = f.clone();
            move |app| f(ScrollChange::Unexclude(app.into()))
        });
        wheel.on_browse({
            let f = f.clone();
            move || f(ScrollChange::BrowseForApp)
        });
        wheel.on_flip_touchpad({
            let f = f.clone();
            move || f(ScrollChange::FlipTouchpad)
        });
        wheel.on_touchpad_settings(move || f(ScrollChange::OpenTouchpadSettings));
    }

    /// App theme choice: 0 follow Windows, 1 light, 2 dark.
    pub fn set_appearance(&self, choice: i32) {
        self.window.global::<General>().set_appearance(choice);
    }

    /// The theme actually shown (Rust resolves "follow Windows").
    pub fn set_dark(&self, dark: bool) {
        self.window.set_dark(dark);
    }

    pub fn set_preview(&self, preview: bool) {
        self.window.global::<General>().set_preview(preview);
    }

    pub fn set_data_folder(&self, path: &str) {
        self.window.global::<General>().set_data_folder(path.into());
    }

    /// Start with Windows: the setting, and whether this copy can do it.
    pub fn set_start_at_login(&self, on: bool, available: bool) {
        let general = self.window.global::<General>();
        general.set_start_at_login(on && available);
        general.set_can_start_at_login(available);
    }

    pub fn on_start_at_login(&self, f: impl Fn(bool) + 'static) {
        self.window.global::<General>().on_set_start_at_login(f);
    }

    /// The update check: what it last found, and its daily switch.
    pub fn set_update(&self, title: &str, detail: &str, available: bool, checking: bool) {
        let general = self.window.global::<General>();
        general.set_update_title(title.into());
        general.set_update_detail(detail.into());
        general.set_update_available(available);
        general.set_update_checking(checking);
    }

    /// What the tray panel can show, for the chips on General.
    pub fn set_panel_choices(
        &self,
        buttons: &[crate::flyout::Choice],
        sections: &[crate::flyout::Choice],
    ) {
        let rows = |choices: &[crate::flyout::Choice]| {
            let rows: Vec<crate::PanelOption> = choices
                .iter()
                .map(|c| crate::PanelOption {
                    key: c.key.into(),
                    label: c.label.into(),
                    on: c.on,
                })
                .collect();
            model(rows)
        };
        let general = self.window.global::<General>();
        general.set_panel_buttons(rows(buttons));
        general.set_panel_sections(rows(sections));
    }

    /// `f(key, show)`: a chip was pressed.
    pub fn on_panel_toggled(&self, f: impl Fn(&str, bool) + 'static) {
        self.window
            .global::<General>()
            .on_panel_toggled(move |key, on| f(key.as_str(), on));
    }

    pub fn set_check_updates(&self, on: bool) {
        self.window.global::<General>().set_check_updates(on);
    }

    pub fn on_check_updates(&self, f: impl Fn(bool) + 'static) {
        self.window.global::<General>().on_set_check_updates(f);
    }

    pub fn on_check_now(&self, f: impl Fn() + 'static) {
        self.window.global::<General>().on_check_now(f);
    }

    pub fn on_get_update(&self, f: impl Fn() + 'static) {
        self.window.global::<General>().on_get_update(f);
    }

    pub fn on_appearance(&self, f: impl Fn(i32) + 'static) {
        self.window.global::<General>().on_set_appearance(f);
    }

    pub fn on_open_folder(&self, f: impl Fn() + 'static) {
        self.window.global::<General>().on_open_folder(f);
    }

    /// Removed features whose settings are still stored (shown on the Features page).
    pub fn set_settings_kept(&self, kept: &[Feature]) {
        self.state.borrow_mut().settings_kept = kept.to_vec();
        refresh_features(&self.window, &self.state.borrow());
    }

    /// Install (`true`) or Remove (`false`) was pressed on the Features page.
    pub fn on_set_installed(&self, f: impl Fn(Feature, bool) + 'static) {
        self.window
            .global::<Features>()
            .on_set_installed(move |id, install| {
                if let Some(feature) = Feature::from_id(&id) {
                    f(feature, install);
                }
            });
    }

    /// A switch on a Home card was flipped.
    pub fn on_toggle(&self, f: impl Fn(PageId, bool) + 'static) {
        self.window.global::<Home>().on_toggle(move |key, on| {
            if let Some(Page::Feature(page)) = Page::from_key(&key) {
                f(page, on);
            }
        });
    }

    pub fn on_navigate(&self, f: impl Fn(Page) + 'static) {
        self.state.borrow_mut().on_navigate = Some(Rc::new(f));
    }

    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Windows' "Animation effects" setting.
    pub fn set_animations(&self, on: bool) {
        self.window.global::<Motion>().set_enabled(on);
    }

    /// Whether Mica is behind the window; otherwise it paints its own background.
    pub fn set_backdrop(&self, on: bool) {
        self.window.set_backdrop(on);
    }

    pub fn sidebar_labels(&self) -> Vec<String> {
        self.window
            .global::<Nav>()
            .get_entries()
            .iter()
            .filter(|entry| !entry.separator)
            .map(|entry| entry.label.to_string())
            .collect()
    }

    fn set_page(&self, page: Page) {
        show(&self.window, &self.state, page);
    }
}

fn refresh_features(window: &SettingsWindow, state: &State) {
    let tab = state.tab.unwrap_or(FeaturesTab::All);
    let groups = feature_rows(&state.installed, &state.settings_kept, tab)
        .into_iter()
        .map(|(group, rows)| FeatureGroupData {
            title: nav::sidebar_title(group).into(),
            rows: model(
                rows.into_iter()
                    .map(|row| FeatureRowData {
                        id: row.feature.id().into(),
                        title: row.title.into(),
                        blurb: row.blurb.into(),
                        state: match row.state {
                            RowState::Installed => 0,
                            RowState::Available => 1,
                            RowState::ComingLater => 2,
                        },
                        kept: row.settings_kept,
                    })
                    .collect(),
            ),
        })
        .collect();
    let features = window.global::<Features>();
    features.set_tab(match tab {
        FeaturesTab::All => 0,
        FeaturesTab::Installed => 1,
        FeaturesTab::Available => 2,
        FeaturesTab::ComingLater => 3,
    });
    features.set_installed_count(state.installed.len() as i32);
    features.set_groups(model(groups));
}

fn rule_group_data(group: &RuleGroupView) -> RuleGroupData {
    RuleGroupData {
        title: group.title.as_str().into(),
        site: group.site.as_str().into(),
        summary: group.summary.as_str().into(),
        rows: model(
            group
                .rows
                .iter()
                .map(|row| RuleRowData {
                    name: row.name.as_str().into(),
                    built_in: row.built_in,
                    enabled: row.enabled,
                })
                .collect(),
        ),
    }
}

fn clip_row_data(row: &ClipRow) -> ClipRowData {
    ClipRowData {
        label: row.label.as_str().into(),
        time: row.time.as_str().into(),
        pinned: row.pinned,
        has_image: row.thumb.is_some(),
        image: row
            .thumb
            .as_ref()
            .map(|thumb| {
                let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &thumb.rgba,
                    thumb.width,
                    thumb.height,
                );
                slint::Image::from_rgba8(buffer)
            })
            .unwrap_or_default(),
    }
}

/// What the Screen recorder page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecorderChange {
    Key(String),
    Pointer(bool),
    Copy(bool),
    OpenFolder,
}

/// What the side-buttons list asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideChange {
    Add(String),
    Remove(String),
    Browse,
}

/// What the pins on the command bar page ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinChange {
    /// Show the Open dialog for an app or file.
    Browse,
    /// Show the folder picker.
    BrowseFolder,
    /// Pin a path or web address; an empty name is made from it.
    Add {
        name: String,
        address: String,
    },
    Remove(usize),
    /// Swap with the pin above.
    Up(usize),
}

/// What the snippets page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetChange {
    /// `index` is `None` for a new snippet.
    Save {
        index: Option<usize>,
        trigger: String,
        text: String,
    },
    Remove(usize),
}

/// What the color picker page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorPickerChange {
    Format(u8),
    /// Copy a recent color (as HEX) again, in the chosen format.
    Copy(String),
    Clear,
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// A group with a single page and nothing else to list opens that page.
fn lone_page(group: FeatureGroup, installed: &[Feature]) -> Option<PageId> {
    let mut pages = PageId::ALL
        .into_iter()
        .filter(|id| nav::group_of(*id) == group && page_visible(&Page::Feature(*id), installed));
    let only = pages.next()?;
    let extras = group_features(installed)
        .iter()
        .any(|f| f.group == group.id());
    (pages.next().is_none() && !extras).then_some(only)
}

/// Show `page`, or the single page of its group; returns what was shown.
fn show(window: &SettingsWindow, state: &Rc<RefCell<State>>, page: Page) -> Page {
    let lone = |group| lone_page(group, &state.borrow().installed);
    let (page, flat) = match page {
        Page::Group(group) => match lone(group) {
            Some(id) => (Page::Feature(id), true),
            None => (page, false),
        },
        Page::Feature(id) => (page, lone(nav::group_of(id)).is_some()),
        _ => (page, false),
    };
    apply_page(window, page);
    if flat {
        // No group page to go back to: the title stands alone.
        let nav = window.global::<Nav>();
        let last: Vec<Crumb> = nav.get_crumbs().iter().last().into_iter().collect();
        nav.set_crumbs(model(last));
    }
    page
}

fn navigate(window: &SettingsWindow, state: &Rc<RefCell<State>>, page: Page) {
    let page = show(window, state, page);
    let callback = state.borrow().on_navigate.clone();
    if let Some(callback) = callback {
        callback(page);
    }
}

fn apply_page(window: &SettingsWindow, page: Page) {
    let nav = window.global::<Nav>();
    nav.set_current(page.key().into());
    nav.set_section(crumb_keys(&page)[0].as_str().into());
    let keys = crumb_keys(&page);
    let crumbs: Vec<Crumb> = nav::breadcrumb(&page)
        .into_iter()
        .zip(keys)
        .map(|(label, key)| Crumb {
            key: key.into(),
            label: label.into(),
        })
        .collect();
    nav.set_crumbs(model(crumbs));
}

fn crumb_keys(page: &Page) -> Vec<String> {
    match page {
        Page::Feature(id) => vec![Page::Group(nav::group_of(*id)).key(), page.key()],
        _ => vec![page.key()],
    }
}

/// Change `current` row by row when it is a list of the same length;
/// otherwise the new model to set.
fn in_place<T: Clone + PartialEq + 'static>(
    current: ModelRc<T>,
    items: Vec<T>,
) -> Option<ModelRc<T>> {
    if let Some(list) = current.as_any().downcast_ref::<VecModel<T>>()
        && list.row_count() == items.len()
    {
        for (index, item) in items.into_iter().enumerate() {
            if list.row_data(index).as_ref() != Some(&item) {
                list.set_row_data(index, item);
            }
        }
        return None;
    }
    Some(ModelRc::new(VecModel::from(items)))
}

/// What the Scratchpad page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScratchpadChange {
    Open,
    Board(bool),
    Switch(WorkspaceSwitch, bool),
    CaptureKey(String),
    /// The feed's colour moves on to the next of the six.
    CycleColor(usize),
    /// Clear notes after this many days; 0 keeps them.
    Retention(u32),
    AddFeed {
        name: String,
        url: String,
    },
    RemoveFeed(usize),
    RefreshFeeds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceSwitch {
    Drops,
    Capture,
    Carry,
    Evening,
    Glance,
    Chime,
}

/// What the Workspace page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceView {
    pub retention_days: u32,
    pub board: bool,
    pub drops: bool,
    pub capture: bool,
    pub capture_key: String,
    pub carry: bool,
    pub evening: bool,
    pub glance: bool,
    pub chime: bool,
}

/// A calendar feed row: name, "Updated 5m ago · host" or the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRow {
    pub name: String,
    pub detail: String,
    pub failed: bool,
    pub color: u8,
}

/// What the Port manager page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortsAction {
    Refresh,
    /// End the process listening on a port (confirmed on its row).
    Stop {
        pid: u32,
        name: String,
    },
    /// Put this text on the clipboard.
    Copy(String),
}

fn show_ports(window: &SettingsWindow, state: &Rc<RefCell<State>>) {
    let ports = window.global::<Ports>();
    let query = ports.get_query().to_string();
    let mut state = state.borrow_mut();
    let Some(listeners) = state.ports.as_ref() else {
        ports.set_failed(true);
        ports.set_rows(model(Vec::new()));
        state.port_rows.clear();
        return;
    };
    ports.set_failed(false);
    let total = port_rows(listeners, "").len();
    let rows = port_rows(listeners, &query);
    ports.set_summary(summary(total).into());
    if rows != state.port_rows {
        ports.set_rows(model(
            rows.iter()
                .map(|row| PortRowData {
                    port: i32::from(row.port),
                    process: row.process.as_str().into(),
                    pid: i32::try_from(row.pid).unwrap_or(i32::MAX),
                    reach: row.reach.as_str().into(),
                    open: row.open,
                })
                .collect(),
        ));
        state.port_rows = rows;
    }
}

/// Built features whose settings page sits in another group (the sound
/// features live on the Island page), so their own group's page would
/// otherwise be empty: a switch for each there. Monitor has its own page.
fn group_features(installed: &[Feature]) -> Vec<GroupFeatureData> {
    zeta_core::IMPLEMENTED
        .into_iter()
        .filter(|f| {
            f.group() != FeatureGroup::Monitor
                && nav::page_id(*f).map(nav::group_of) != Some(f.group())
        })
        .map(|f| GroupFeatureData {
            group: f.group().id().into(),
            id: f.id().into(),
            title: crate::features::title_of(f).into(),
            blurb: crate::features::blurb_of(f).into(),
            on: installed.contains(&f),
        })
        .collect()
}

/// The Monitor page's switches, one per reading, installed or not.
fn measures(installed: &[Feature]) -> Vec<MeasureData> {
    [
        (
            Feature::MonitorCPU,
            "\u{E950}",
            "Processor",
            "Use of all cores, and its temperature when Windows reports one",
        ),
        (
            Feature::MonitorGPU,
            "\u{E7F4}",
            "Graphics",
            "Use of each graphics chip, with its temperature and fan when the driver reports them",
        ),
        (
            Feature::MonitorMemory,
            "\u{EEA0}",
            "Memory",
            "How much memory is in use",
        ),
        (
            Feature::MonitorNetwork,
            "\u{E701}",
            "Network",
            "Download and upload speed",
        ),
        (
            Feature::MonitorDisk,
            "\u{EDA2}",
            "Disk",
            "Free space on every drive, and how fast the disks are read and written",
        ),
        (
            Feature::MonitorPower,
            "\u{E83F}",
            "Battery",
            "Charge, charging, and time left on battery",
        ),
        (
            Feature::ConnectedDevices,
            "\u{E88E}",
            "USB and Bluetooth",
            "Devices plugged in over USB and paired over Bluetooth, on this page",
        ),
    ]
    .into_iter()
    .map(|(feature, icon, title, blurb)| MeasureData {
        id: feature.id().into(),
        icon: icon.into(),
        title: title.into(),
        blurb: blurb.into(),
        on: installed.contains(&feature),
    })
    .collect()
}

fn page_visible(page: &Page, installed: &[Feature]) -> bool {
    match page {
        Page::Home | Page::Features | Page::General => true,
        Page::Group(group) => installed.iter().any(|f| f.group() == *group),
        Page::Feature(id) => installed.iter().any(|f| nav::page_id(*f) == Some(*id)),
    }
}

fn entry(page: Page, icon: &str, label: &str) -> NavEntry {
    NavEntry {
        key: page.key().into(),
        icon: icon.into(),
        label: label.into(),
        separator: false,
    }
}

fn sidebar_entries(installed: &[Feature]) -> Vec<NavEntry> {
    let mut entries = vec![entry(Page::Home, "\u{E80F}", "Home")];
    for group in nav::visible_groups(installed) {
        entries.push(entry(
            Page::Group(group),
            group_icon(group),
            nav::sidebar_title(group),
        ));
    }
    entries.push(NavEntry {
        separator: true,
        ..NavEntry::default()
    });
    entries.push(entry(Page::Features, "\u{E71D}", "Features"));
    entries.push(entry(Page::General, "\u{E713}", "General"));
    entries
}

/// Segoe Fluent Icons code points.
pub fn group_icon(group: FeatureGroup) -> &'static str {
    match group {
        FeatureGroup::WindowsDock => "\u{E7C4}",
        FeatureGroup::MouseKeyboard => "\u{E962}",
        FeatureGroup::ClipboardFiles => "\u{E77F}",
        FeatureGroup::Sound => "\u{E767}",
        FeatureGroup::EnergyDisplay => "\u{E7E8}",
        FeatureGroup::Tools => "\u{E90F}",
        FeatureGroup::Developer => "\u{EC7A}",
        FeatureGroup::DynamicIsland => "\u{E8BD}",
        FeatureGroup::Monitor => "\u{E9D9}",
    }
}

pub fn page_icon(page: PageId) -> &'static str {
    match page {
        PageId::KeepAwake => "\u{E708}",
        PageId::MonitorFocus => "\u{E7F4}",
        PageId::WindowLayout => "\u{F0E2}",
        PageId::Clipboard => "\u{E77F}",
        PageId::CleanUrl => "\u{E71B}",
        PageId::Scrolling => "\u{E962}",
        PageId::Island => "\u{E8BD}",
        PageId::Ports => "\u{E968}",
        PageId::Processes => "\u{E71A}",
        PageId::Cleaner => "\u{E74D}",
        PageId::Uninstaller => "\u{E7B8}",
        PageId::Scratchpad => "\u{E70B}",
        PageId::ColorPicker => "\u{E790}",
        PageId::CommandBar => "\u{E721}",
        PageId::ScreenText => "\u{E8C8}",
        PageId::Screenshot => "\u{E722}",
        PageId::Recorder => "\u{E714}",
        PageId::AppUpdates => "\u{E895}",
        PageId::Displays => "\u{E7F4}",
        PageId::ScreenTime => "\u{E823}",
        PageId::Snippets => "\u{E8C8}",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_island_page_shows_its_parts_and_reports_changes() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_island(&IslandView {
            island_installed: true,
            on: true,
            hide_fullscreen: false,
            shelf_installed: true,
            shelf_count: 2,
            shake: true,
            lyrics_online: true,
            position: 6,
            look: 2,
            open_on_click: true,
            gestures: true,
            show_recording: false,
            show_jobs: false,
            show_controls: false,
            follow_app: true,
            border: 2,
            border_color: 3,
            border_animated: true,
            menu: 1,
            quick: true,
            quick_slots: [1, 0, 0, 0, 0, 0, 0, 0, 0],
            quick_labels: Default::default(),
            width: 520,
            sections: crate::pages::island::sections(&[], &["timer".to_string()], |key| {
                key != "agents"
            }),
        });
        let rows = ui.window.global::<Notch>().get_sections();
        assert_eq!(rows.row_count(), 10);
        let timer = rows.row_data(4).expect("timer");
        assert!(timer.name == "Timer" && !timer.shown && timer.installed);
        assert!(!rows.row_data(8).expect("agents").installed);
        let notch = ui.window.global::<Notch>();
        assert!(notch.get_lyrics_online());
        assert!(notch.get_island_installed() && notch.get_on());
        assert!(!notch.get_hide_fullscreen());
        assert_eq!(notch.get_shelf_status(), "2 items on the shelf");
        assert!(!notch.get_shelf_empty());
        assert_eq!((notch.get_position(), notch.get_look()), (6, 2));
        assert_eq!(notch.get_opens(), 1);
        assert_eq!((notch.get_border(), notch.get_border_color()), (2, 3));
        assert!(notch.get_border_animated());

        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        ui.on_island(move |change| log.borrow_mut().push(change));
        notch.invoke_on_toggled(false);
        notch.invoke_hide_fullscreen_toggled(true);
        notch.invoke_shake_toggled(false);
        notch.invoke_lyrics_online_toggled(false);
        notch.invoke_position_picked(3);
        notch.invoke_look_picked(1);
        notch.invoke_opens_picked(0);
        notch.invoke_follow_toggled(false);
        notch.invoke_border_picked(1);
        notch.invoke_border_color_picked(4);
        notch.invoke_border_animated_toggled(false);
        notch.invoke_clear_shelf();
        assert_eq!(
            *seen.borrow(),
            [
                IslandChange::On(false),
                IslandChange::HideFullscreen(true),
                IslandChange::Shake(false),
                IslandChange::LyricsOnline(false),
                IslandChange::Position(3),
                IslandChange::Look(1),
                IslandChange::OpenOnClick(false),
                IslandChange::FollowApp(false),
                IslandChange::Border(1),
                IslandChange::BorderColor(4),
                IslandChange::BorderAnimated(false),
                IslandChange::ClearShelf,
            ]
        );
    }

    #[test]
    fn a_group_with_one_page_opens_it_with_no_group_crumb() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[
            Feature::KeepAwake,
            Feature::ClipboardHistory,
            Feature::Shelf,
        ]);
        let nav = ui.window.global::<Nav>();
        let crumbs = |nav: &Nav| -> Vec<String> {
            nav.get_crumbs()
                .iter()
                .map(|c| c.label.to_string())
                .collect()
        };
        nav.invoke_navigate("energyDisplay".into());
        assert_eq!(nav.get_current(), "keep-awake");
        assert_eq!(crumbs(&nav), ["Keep awake"]);
        assert_eq!(nav.get_section(), "energyDisplay");
    }

    #[test]
    fn an_unchanged_refresh_keeps_the_models() {
        // Replacing a model every 2 s tick drops keyboard focus and closes open lists.
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        let installed = [Feature::KeepAwake, Feature::ScrollInverter];
        let awake = KeepAwakeView::default();
        let layout = WindowLayoutView::default();
        let scroll = ScrollView::default();
        ui.set_installed(&installed);
        ui.set_home(&[]);
        ui.set_keep_awake(&awake);
        ui.set_window_layout(&layout);
        ui.set_scroll(&scroll);
        let before = (
            ui.window.global::<Nav>().get_entries(),
            ui.window.global::<Home>().get_cards(),
            ui.window.global::<Awake>().get_durations(),
            ui.window.global::<WindowLayout>().get_shortcuts(),
            ui.window.global::<Wheel>().get_modifiers(),
        );
        ui.refresh_unchanged(|| {
            ui.set_installed(&installed);
            ui.set_home(&[]);
            ui.set_keep_awake(&awake);
            ui.set_window_layout(&layout);
            ui.set_scroll(&scroll);
        });
        assert!(
            before.0 == ui.window.global::<Nav>().get_entries(),
            "sidebar"
        );
        assert!(before.1 == ui.window.global::<Home>().get_cards(), "home");
        assert!(
            before.2 == ui.window.global::<Awake>().get_durations(),
            "keep awake"
        );
        assert!(
            before.3 == ui.window.global::<WindowLayout>().get_shortcuts(),
            "layout"
        );
        assert!(
            before.4 == ui.window.global::<Wheel>().get_modifiers(),
            "scrolling"
        );
        // Outside the periodic refresh (after the user's own change) it rewrites.
        ui.set_keep_awake(&awake);
        assert!(
            before.2 != ui.window.global::<Awake>().get_durations(),
            "rewritten"
        );
    }

    #[test]
    fn group_pages_list_their_feature_pages() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        let card = |page| HomeCard {
            page,
            title: String::new(),
            status: String::new(),
            failed: false,
            shortcut: None,
            switch: None,
        };
        ui.set_home(&[card(PageId::KeepAwake), card(PageId::Scrolling)]);
        let groups: Vec<String> = ui
            .window
            .global::<Home>()
            .get_cards()
            .iter()
            .map(|row| row.group.to_string())
            .collect();
        assert_eq!(groups, ["energyDisplay", "mouseKeyboard"]);
    }

    #[test]
    fn the_sound_page_switches_its_island_features() {
        let rows = group_features(&[Feature::Mixer]);
        let sound: Vec<(String, bool)> = rows
            .iter()
            .filter(|row| row.group == "sound")
            .map(|row| (row.id.to_string(), row.on))
            .collect();
        assert!(sound.contains(&("mixer".to_string(), true)));
        assert!(sound.contains(&("micMute".to_string(), false)));
        // Features with a page in their own group are not repeated.
        assert!(
            !rows
                .iter()
                .any(|row| row.id == "clipboardHistory" || row.id == "notch")
        );
    }

    #[test]
    fn the_monitor_page_switches_each_reading() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[Feature::MonitorCPU, Feature::MonitorDisk]);
        let measures: Vec<(String, bool)> = ui
            .window
            .global::<Gauges>()
            .get_measures()
            .iter()
            .map(|m| (m.title.to_string(), m.on))
            .collect();
        assert_eq!(measures.len(), 7);
        assert_eq!(measures[0], ("Processor".into(), true));
        assert_eq!(measures[6], ("USB and Bluetooth".into(), false));
        assert_eq!(measures[1], ("Graphics".into(), false));
        assert_eq!(measures[4], ("Disk".into(), true));
        assert!(ui.sidebar_labels().contains(&"Monitor".to_string()));

        let card = |title: &str| crate::island::system::CardView {
            kind: crate::island::system::Kind::Cpu,
            title: title.into(),
            value: "3%".into(),
            detail: String::new(),
            level: Some(0.03),
            alert: false,
            opens: None,
            line: String::new(),
            area: String::new(),
            second_line: String::new(),
        };
        let mut view = MonitorView {
            cards: vec![card("Processor"), card("Disk")],
            ..MonitorView::default()
        };
        ui.set_monitor(&view);
        let gauges = ui.window.global::<Gauges>();
        let first = gauges.get_cards();
        view.cards[1].value = "4%".into();
        ui.set_monitor(&view);
        // Same model, changed in place.
        assert_eq!(gauges.get_cards(), first);
        assert_eq!(gauges.get_cards().row_data(1).unwrap().value, "4%");
    }

    #[test]
    fn sidebar_lists_visible_groups() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[Feature::KeepAwake]);
        assert_eq!(
            ui.sidebar_labels(),
            ["Home", "Energy & display", "Features", "General"]
        );
    }

    #[test]
    fn search_pick_navigates_and_highlights() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[Feature::SmoothScroll]);
        let nav = ui.window.global::<Nav>();
        nav.invoke_search("smo".into());
        let results: Vec<SearchRow> = nav.get_results().iter().collect();
        let at = results
            .iter()
            .position(|row| row.setting == "Smooth scrolling")
            .expect("smooth scrolling is offered");
        nav.invoke_pick(at as i32);
        assert_eq!(nav.get_current(), "scrolling");
        assert_eq!(nav.get_section(), "mouseKeyboard");
        assert_eq!(nav.get_highlight(), "Smooth scrolling");
        assert_eq!(nav.get_results().row_count(), 0);
    }

    #[test]
    fn search_hides_pages_of_features_not_installed() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[Feature::KeepAwake]);
        let nav = ui.window.global::<Nav>();
        nav.invoke_search("smo".into());
        assert_eq!(nav.get_results().row_count(), 0);
    }

    #[test]
    fn installed_tab_lists_only_installed_rows() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_installed(&[Feature::KeepAwake]);
        let features = ui.window.global::<Features>();
        features.invoke_select_tab(1);
        assert_eq!(features.get_installed_count(), 1);
        let ids: Vec<String> = features
            .get_groups()
            .iter()
            .flat_map(|group| group.rows.iter().collect::<Vec<_>>())
            .map(|row| row.id.to_string())
            .collect();
        assert_eq!(ids, ["keepAwake"]);
    }

    #[test]
    fn kept_settings_show_on_available_rows() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().expect("window");
        ui.set_settings_kept(&[Feature::SmoothScroll]);
        let features = ui.window.global::<Features>();
        features.invoke_select_tab(2);
        let row = features
            .get_groups()
            .iter()
            .flat_map(|group| group.rows.iter().collect::<Vec<_>>())
            .find(|row| row.id == "smoothScroll")
            .expect("smooth scrolling is available");
        assert!(row.kept);
    }
}

/// What the Kill process page asks of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcsAction {
    Refresh,
    /// The person said yes: ask to close (`force` false) or end at once.
    End {
        pids: Vec<u32>,
        force: bool,
        name: String,
    },
    /// Put this text on the clipboard.
    Copy(String),
    /// Show this file in its folder.
    Reveal(String),
}

/// Rows past this many are left out until a search narrows the list.
const PROC_ROWS_SHOWN: usize = 120;

impl SettingsUi {
    /// A new read of the running processes, `None` when it failed.
    pub fn set_processes(&self, list: Option<Vec<ProcInput>>) {
        {
            let mut state = self.state.borrow_mut();
            let now = std::time::Instant::now();
            if let Some(old) = state.procs.take() {
                state.proc_before = old.iter().map(|p| (p.pid, p.cpu_time)).collect();
                state.proc_elapsed = state
                    .proc_read_at
                    .map_or(0, |at| (now - at).as_nanos() as u64 / 100);
            }
            state.proc_read_at = Some(now);
            state.procs = list;
        }
        show_procs(&self.window, &self.state);
    }

    /// The outcome of the last end, under the search.
    pub fn set_procs_notice(&self, text: &str) {
        self.window.global::<Procs>().set_notice(text.into());
    }

    pub fn on_processes(&self, f: impl Fn(ProcsAction) + 'static) {
        use crate::pages::processes::{protected, tree};
        let f = Rc::new(f);
        let procs = self.window.global::<Procs>();
        procs.on_refresh({
            let f = f.clone();
            move || f(ProcsAction::Refresh)
        });
        let (weak, state) = (self.window.as_weak(), self.state.clone());
        procs.on_search(move |_| {
            if let Some(window) = weak.upgrade() {
                show_procs(&window, &state);
            }
        });
        let (weak, state, g) = (self.window.as_weak(), self.state.clone(), f.clone());
        procs.on_act(move |index, what| {
            let Some(window) = weak.upgrade() else { return };
            let mut st = state.borrow_mut();
            let Some(line) = usize::try_from(index)
                .ok()
                .and_then(|i| st.proc_lines.get(i).copied())
            else {
                return;
            };
            let Some(row) = st.proc_rows.get(line.row).cloned() else {
                return;
            };
            // One process: a line under an opened app, or an app with only one.
            let one = match line.member {
                Some(m) => row.members.get(m).map(|m| m.pid),
                None if row.pids.len() == 1 => Some(row.pids[0]),
                None => None,
            };
            let (pids, label) = match one {
                Some(pid) => (vec![pid], format!("{} (PID {pid})", row.name)),
                None => (row.pids.clone(), format!("all {} {} processes", row.pids.len(), row.name)),
            };
            let (pids, force, question) = match what {
                0 => (
                    pids,
                    false,
                    format!(
                        "Ask {label} to close? It closes the way its window's close button does, so it can ask to save first. Apps that live in the tray may only hide."
                    ),
                ),
                1 => (
                    pids,
                    true,
                    format!("Force end {label}? Anything unsaved is lost."),
                ),
                2 => {
                    let Some(root) = one else { return };
                    let all = st.procs.clone().unwrap_or_default();
                    let own = std::process::id();
                    let pids: Vec<u32> = tree(root, &all)
                        .into_iter()
                        .filter(|pid| {
                            all.iter()
                                .find(|p| p.pid == *pid)
                                .is_some_and(|p| !protected(p.pid, &p.name, own))
                        })
                        .collect();
                    let children = pids.len().saturating_sub(1);
                    (
                        pids,
                        true,
                        format!(
                            "Force end {label} and the {children} process{} it started? Anything unsaved is lost.",
                            if children == 1 { "" } else { "es" }
                        ),
                    )
                }
                3 => {
                    let Some(pid) = one else { return };
                    drop(st);
                    g(ProcsAction::Copy(pid.to_string()));
                    return;
                }
                5 => {
                    let Some(path) = row.path.clone() else { return };
                    drop(st);
                    g(ProcsAction::Reveal(path));
                    return;
                }
                6 => {
                    let key = row.name.to_lowercase();
                    if !st.proc_open.remove(&key) {
                        st.proc_open.insert(key);
                    }
                    drop(st);
                    show_procs(&window, &state);
                    return;
                }
                _ => return,
            };
            if pids.is_empty() {
                return;
            }
            st.proc_pending = Some((pids, force, row.name.clone()));
            window.global::<Procs>().set_confirm(question.into());
        });
        let (weak, state) = (self.window.as_weak(), self.state.clone());
        procs.on_answer(move |yes| {
            let Some(window) = weak.upgrade() else { return };
            window.global::<Procs>().set_confirm("".into());
            let pending = state.borrow_mut().proc_pending.take();
            if let (true, Some((pids, force, name))) = (yes, pending) {
                f(ProcsAction::End { pids, force, name });
            }
        });
    }
}

fn show_procs(window: &SettingsWindow, state: &Rc<RefCell<State>>) {
    use crate::pages::processes::{cpu_text, lines, memory_text, proc_rows};
    let procs = window.global::<Procs>();
    let mut state = state.borrow_mut();
    let Some(list) = state.procs.as_ref() else {
        procs.set_failed(true);
        procs.set_rows(model(Vec::new()));
        state.proc_rows.clear();
        state.proc_lines.clear();
        return;
    };
    procs.set_failed(false);
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let mut rows = proc_rows(
        list,
        &state.proc_before,
        state.proc_elapsed,
        cores,
        std::process::id(),
        procs.get_query().as_str(),
    );
    let total = list.len();
    let apps = rows.len();
    rows.truncate(PROC_ROWS_SHOWN);
    procs.set_summary(
        if apps > rows.len() {
            format!(
                "{total} processes in {apps} apps, busiest first. The top {} are shown; search to find the rest.",
                rows.len()
            )
        } else {
            format!("{total} processes in {apps} apps, busiest first")
        }
        .into(),
    );
    let shown = lines(&rows, &state.proc_open);
    procs.set_rows(model(
        shown
            .iter()
            .map(|line| {
                let row = &rows[line.row];
                match line.member.and_then(|m| row.members.get(m)) {
                    Some(m) => ProcRowData {
                        name: format!("PID {}", m.pid).into(),
                        detail: "".into(),
                        cpu: cpu_text(m.cpu).into(),
                        memory: memory_text(m.memory).into(),
                        protected: row.protected,
                        child: true,
                        expandable: false,
                        expanded: false,
                        single: true,
                        has_path: false,
                    },
                    None => {
                        let many = row.pids.len() > 1;
                        ProcRowData {
                            name: row.name.as_str().into(),
                            detail: if many {
                                format!("{} processes", row.pids.len())
                            } else {
                                format!("PID {}", row.pids[0])
                            }
                            .into(),
                            cpu: cpu_text(row.cpu).into(),
                            memory: memory_text(row.memory).into(),
                            protected: row.protected,
                            child: false,
                            expandable: many,
                            expanded: many && state.proc_open.contains(&row.name.to_lowercase()),
                            single: !many,
                            has_path: row.path.is_some(),
                        }
                    }
                }
            })
            .collect(),
    ));
    state.proc_rows = rows;
    state.proc_lines = shown;
}
