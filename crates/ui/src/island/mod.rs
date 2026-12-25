// SPDX-License-Identifier: GPL-3.0-or-later
//! The island: a liquid overlay at the top of the screen holding the shelf.

pub mod agents;
pub mod beat;
pub mod calendar;
pub mod downloads;
pub mod editor;
pub mod gesture;
pub mod glance;
pub mod goo;
pub mod motion;
pub mod music;
pub mod presence;
pub mod quick;
pub mod system;
pub mod today;
pub mod usage;
pub mod workspace;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, Image, VecModel};
use zeta_shelf::Item;

use goo::Goo;

/// One shelf item as the island shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileView {
    pub id: u64,
    pub name: String,
    /// Upper-case extension for the badge, e.g. "PDF"; "FILE" when there is none.
    pub ext: String,
    /// Set for image files the island can show as a thumbnail.
    pub image: Option<PathBuf>,
}

const IMAGE_EXTS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "svg"];

pub fn tiles(items: &[Item]) -> Vec<TileView> {
    items
        .iter()
        .map(|item| {
            let name = item
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| item.path.display().to_string());
            let ext = item
                .path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            TileView {
                id: item.id,
                name,
                image: IMAGE_EXTS
                    .contains(&ext.as_str())
                    .then(|| item.path.clone()),
                ext: if ext.is_empty() {
                    "FILE".into()
                } else {
                    ext.to_uppercase()
                },
            }
        })
        .collect()
}

/// One clipboard history entry as the Clipboard tab shows it.
#[derive(Debug, Clone)]
pub struct ClipView {
    pub kind: ClipKind,
    pub label: String,
    pub detail: String,
    pub pinned: bool,
    pub thumb: Option<Image>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipEvent {
    Paste(usize),
    Copy(usize),
    Pin(usize),
    Delete(usize),
    Open(usize),
    Drag(usize),
    /// The search or the pinned switch changed.
    Filter,
    Clear,
    /// Escape in the search.
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Text,
    Link,
    Picture,
}

/// A sound output in the Music tab's picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputView {
    /// The endpoint id handed back when it is picked.
    pub id: String,
    pub name: String,
    pub current: bool,
    pub headphones: bool,
}

/// What is playing, as the Music tab shows it.
#[derive(Debug, Clone)]
pub struct MusicView {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_seek: bool,
    /// None when the app has no such switch.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    /// The system output, 0..1; None when there is none.
    pub volume: Option<f32>,
    pub muted: bool,
    /// More than one app has something to play.
    pub switchable: bool,
    pub outputs: Vec<OutputView>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub art: Option<Image>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaButton {
    Previous,
    PlayPause,
    Next,
    Shuffle,
    Repeat,
    Mute,
    /// Show the next app that is playing.
    NextApp,
}

/// One mixer channel as the Mixer tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelView {
    /// Handed back with each change.
    pub key: String,
    pub name: String,
    /// None when it cannot be read.
    pub level: Option<f32>,
    pub muted: bool,
    pub peak: f32,
    pub playing: bool,
}

impl ChannelView {
    fn data(&self) -> crate::ChannelData {
        crate::ChannelData {
            key: self.key.as_str().into(),
            name: self.name.as_str().into(),
            level: self.level.map_or(-1.0, |l| l.clamp(0.0, 1.0)),
            muted: self.muted,
            peak: self.peak.clamp(0.0, 1.0),
            playing: self.playing,
        }
    }
}

/// What the lyrics under the player show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsState {
    /// Looking up online is not allowed yet: ask.
    AskFirst,
    Looking,
    Timed,
    Plain,
    Instrumental,
    NoneFound,
    Failed,
    /// No title or artist to look up.
    Unsearchable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerMode {
    Timer,
    Focus,
    Stopwatch,
}

/// The timer, as the Timer tab and the resting pill show it.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerView {
    pub state: TimerState,
    pub mode: TimerMode,
    pub minutes: u32,
    pub label: String,
    pub clock: String,
    /// 0..1 through a countdown, or -1 for a stopwatch.
    pub progress: f32,
    pub next_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerAction {
    Start,
    Pause,
    Resume,
    Reset,
    /// Move on from a finished phase.
    Next,
}

fn task_data(task: &today::TaskRowView) -> crate::TaskRowData {
    crate::TaskRowData {
        id: count(task.id as usize),
        title: task.title.as_str().into(),
        when: task.when.as_str().into(),
        overdue: task.overdue,
        done: task.done,
        high: task.high,
        tags: task.tags.as_str().into(),
        from: task.from.as_str().into(),
        note: task.note,
        raw: task.raw.as_str().into(),
    }
}

fn note_data(note: &workspace::NoteTileView) -> crate::NoteTileData {
    let lines: Vec<crate::NoteLineData> = note.lines.iter().map(line_data).collect();
    crate::NoteTileData {
        id: count(note.id as usize),
        name: note.name.as_str().into(),
        color: i32::from(note.color),
        size: i32::from(note.size),
        pinned: note.pinned,
        lines: slint::ModelRc::new(VecModel::from(lines)),
        footer: note.footer.as_str().into(),
    }
}

/// The paper's grain: one faint dot in a 3 by 3 tile.
fn grain() -> slint::Image {
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(3, 3);
    buf.make_mut_slice()[4] = slint::Rgba8Pixel {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    slint::Image::from_rgba8_premultiplied(buf)
}

/// A search hit as shown: kind 0 note, 1 task, 2 event.
#[derive(Debug, Clone, Default)]
pub struct SearchHitShown {
    pub kind: i32,
    pub title: String,
    pub snippet: String,
    pub when: String,
    pub heading: String,
}

/// Search hits as rows, with a heading on the first of each kind.
pub fn search_rows(
    hits: &[zeta_workspace::search::Hit],
    now: zeta_workspace::clock::Now,
) -> Vec<SearchHitShown> {
    use zeta_workspace::search::Kind;
    let mut last = None;
    hits.iter()
        .map(|h| {
            let heading = if last == Some(h.kind) {
                String::new()
            } else {
                last = Some(h.kind);
                match h.kind {
                    Kind::Note => "Notes",
                    Kind::Task => "Tasks",
                    Kind::Event => "Events",
                }
                .to_string()
            };
            SearchHitShown {
                kind: match h.kind {
                    Kind::Note => 0,
                    Kind::Task => 1,
                    Kind::Event => 2,
                },
                title: h.title.clone(),
                snippet: h.snippet.clone(),
                when: h
                    .when
                    .map(|at| zeta_workspace::clock::date_text(now.split(at).0))
                    .unwrap_or_default(),
                heading,
            }
        })
        .collect()
}

/// What the Calendar shows.
#[derive(Debug, Clone, Default)]
pub struct CalendarShown {
    pub mode: i32,
    pub panel: bool,
    pub title: String,
    pub cells: Vec<calendar::Cell>,
    pub rows: Vec<calendar::DayRow>,
    pub day_title: String,
    pub months: Vec<calendar::MiniMonth>,
}

/// What the Calendar asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalEvent {
    /// 0 day, 1 month, 2 year.
    Mode(i32),
    Panel(bool),
    Step(i32),
    Today,
    /// A month cell picked, by index.
    Pick(usize),
    /// A month cell double-clicked: open that day.
    OpenDay(usize),
    /// A year's month clicked, 0 January.
    OpenMonth(usize),
    /// "Start notes" on a day row, by index.
    Notes(usize),
    Add(String),
}

/// What the Today tile asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TodayEvent {
    Edit(u64, String),
    High(u64, bool),
    /// 0 today, 1 tomorrow, 2 next week, 3 the Inbox.
    Move(u64, i32),
    /// Show the day `n` days on.
    Step(i64),
    /// Back to today.
    Today,
    /// 0 to do, 1 done.
    Tab(u8),
    /// A task dragged to just before another, or to the end.
    Reorder(u64, Option<u64>),
}

/// What the open note's editor asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorEvent {
    /// A row now reads this, as typed.
    Edit(usize, String),
    /// Enter on a row: its text and the cursor's byte offset.
    Enter(usize, String, usize),
    BackspaceStart(usize),
    Tick(usize),
    /// A toolbar mark on a row: 0 bullet, 1 checkbox, 2 quote, 3 heading.
    Tool(usize, i32),
    Rename(String),
    Jump(u64),
    Back,
}

fn editor_row((line, raw): &(workspace::NoteLineView, String)) -> crate::EditorRowData {
    crate::EditorRowData {
        line: line_data(line),
        raw: raw.as_str().into(),
    }
}

fn line_data(line: &workspace::NoteLineView) -> crate::NoteLineData {
    crate::NoteLineData {
        mark: line.mark,
        indent: line.indent,
        number: line.number,
        body: slint::StyledText::from_markdown(&line.body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&line.body)),
    }
}

/// What the Workspace's menus and tiles ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteChange {
    Rename(u64, String),
    Color(u64, u8),
    Size(u64, u8),
    Pin(u64, bool),
    Duplicate(u64),
    Delete(u64),
    /// A note let go over a cell.
    Drop {
        id: u64,
        page: usize,
        col: u8,
        row: u8,
    },
    /// 0 note, 1 checklist, 2 meeting notes, 3 daily log.
    New(i32),
    Restore(u64),
    Undo,
    Board(bool),
    Settings,
}

/// A count or id for Slint's 32-bit ints.
fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Logical height of the open panel.
pub fn open_height(count: usize) -> f32 {
    if count == 0 { 104.0 } else { 152.0 }
}

pub(crate) fn card_data(card: &system::CardView) -> crate::CardData {
    crate::CardData {
        title: card.title.as_str().into(),
        value: card.value.as_str().into(),
        detail: card.detail.as_str().into(),
        level: card.level.map_or(-1.0, |l| l.clamp(0.0, 1.0)),
        alert: card.alert,
        line: card.line.as_str().into(),
        area: card.area.as_str().into(),
        second_line: card.second_line.as_str().into(),
        opens: card.opens.map_or(-1, system::Detail::index),
    }
}

pub(crate) fn row_data(row: &system::RowView) -> crate::RowData {
    crate::RowData {
        name: row.name.as_str().into(),
        value: row.value.as_str().into(),
        detail: row.detail.as_str().into(),
        level: row.level.map_or(-1.0, |l| l.clamp(0.0, 1.0)),
        alert: row.alert,
    }
}

/// The island window.
pub struct IslandUi {
    window: crate::Island,
    /// The app channels, changed row by row so a fader being dragged is
    /// not rebuilt under the pointer.
    mixer_apps: Rc<VecModel<crate::ChannelData>>,
    /// The System cards, changed in place so they are not rebuilt each second.
    cards: Rc<VecModel<crate::CardData>>,
    rows: Rc<VecModel<crate::RowData>>,
    files: Rc<VecModel<crate::FileRowData>>,
    tasks: Rc<VecModel<crate::TaskRowData>>,
    notes: Rc<VecModel<crate::NoteTileData>>,
    shown_notes: RefCell<Vec<workspace::NoteTileView>>,
    slots: Rc<VecModel<crate::TileSlotData>>,
    /// The tabs Explore shows, and the pinned buttons, as last drawn.
    explore_shown: RefCell<Vec<i32>>,
    /// The tabs the owner wants, in order.
    sections: RefCell<Vec<i32>>,
    /// The pinned buttons need redrawing: the sections on offer changed.
    quick_stale: std::cell::Cell<bool>,
    quick_names: RefCell<std::collections::BTreeMap<String, String>>,
    quick_shown: RefCell<Option<[Vec<String>; 3]>>,
    usage: Rc<UsageState>,
}

/// An app's icon as pixels: width, height and RGBA.
pub type IconPixels = (u32, u32, Vec<u8>);
/// An app's icon ready to draw, and its bar colour; nothing for no icon.
type Drawn = Option<(Image, [u8; 3])>;
type IconLookup = Box<dyn Fn(&str) -> Option<IconPixels>>;

/// What the Screen time tab draws from; shared with its own buttons, which
/// change the day on show without the host.
#[derive(Default)]
struct UsageState {
    log: RefCell<zeta_usage::Log>,
    today: std::cell::Cell<i64>,
    /// How many days before today the week has picked.
    back: std::cell::Cell<Option<i64>>,
    /// Each program's icon and bar colour, looked up once.
    icons: RefCell<std::collections::HashMap<String, Drawn>>,
    lookup: RefCell<Option<IconLookup>>,
}

impl UsageState {
    fn fill(&self, window: &crate::Island) {
        let today = self.today.get();
        let log = self.log.borrow();
        let view = match (window.get_usage_view(), self.back.get()) {
            (1, None) => usage::weekly(&log, today),
            (_, back) => usage::view(&log, today, today - back.unwrap_or(0)),
        };
        let rows: Vec<crate::UsageRowData> = view
            .apps
            .iter()
            .map(|app| {
                let found = self
                    .icons
                    .borrow_mut()
                    .entry(app.path.clone())
                    .or_insert_with(|| {
                        let lookup = self.lookup.borrow();
                        let (width, height, rgba) = lookup.as_ref()?(&app.path)?;
                        let tint = usage::tint_of(&rgba);
                        let pixels =
                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                                &rgba, width, height,
                            );
                        Some((Image::from_rgba8(pixels), tint))
                    })
                    .clone();
                let [r, g, b] = found.as_ref().map_or([200, 200, 205], |f| f.1);
                crate::UsageRowData {
                    name: app.name.as_str().into(),
                    initial: app
                        .name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default()
                        .into(),
                    time: app.time.as_str().into(),
                    share: app.share,
                    has_icon: found.is_some(),
                    icon: found.map(|f| f.0).unwrap_or_default(),
                    tint: slint::Color::from_rgb_u8(r, g, b),
                }
            })
            .collect();
        let week: Vec<crate::UsageDayData> = view
            .week
            .iter()
            .map(|day| crate::UsageDayData {
                label: day.label.as_str().into(),
                time: day.time.as_str().into(),
                fill: day.fill,
                picked: day.picked,
            })
            .collect();
        window.set_usage_overview(window.get_usage_view() == 1 && self.back.get().is_none());
        window.set_usage_title(view.title.into());
        window.set_usage_total(view.total.into());
        window.set_usage_note(view.note.into());
        window.set_usage_hours(slint::ModelRc::new(VecModel::from(view.hours.to_vec())));
        window.set_usage_week(slint::ModelRc::new(VecModel::from(week)));
        window.set_usage_rows(slint::ModelRc::new(VecModel::from(rows)));
    }
}

impl IslandUi {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = crate::Island::new()?;
        let mixer_apps = Rc::new(VecModel::default());
        window.set_mixer_apps(mixer_apps.clone().into());
        let cards = Rc::new(VecModel::default());
        window.set_cards(cards.clone().into());
        let rows = Rc::new(VecModel::default());
        window.set_detail_rows(rows.clone().into());
        let files = Rc::new(VecModel::default());
        window.set_files(files.clone().into());
        let tasks = Rc::new(VecModel::default());
        window.set_tasks(tasks.clone().into());
        let notes = Rc::new(VecModel::default());
        window.set_ws_notes(notes.clone().into());
        let slots = Rc::new(VecModel::default());
        window.set_ws_slots(slots.clone().into());
        window.set_grain(grain());
        let usage: Rc<UsageState> = Rc::default();
        {
            let (state, weak) = (usage.clone(), window.as_weak());
            window.on_usage_pick(move |index| {
                let back = (6 - i64::from(index)).clamp(0, 6);
                state
                    .back
                    .set((state.back.get() != Some(back)).then_some(back));
                if let Some(window) = weak.upgrade() {
                    state.fill(&window);
                }
            });
            let (state, weak) = (usage.clone(), window.as_weak());
            window.on_usage_viewed(move |view| {
                state.back.set(None);
                if let Some(window) = weak.upgrade() {
                    window.set_usage_view(view);
                    state.fill(&window);
                }
            });
        }
        let ui = Self {
            window,
            mixer_apps,
            cards,
            rows,
            files,
            tasks,
            notes,
            shown_notes: RefCell::default(),
            slots,
            explore_shown: RefCell::default(),
            sections: RefCell::new(quick::shown(&[], &[])),
            quick_stale: std::cell::Cell::new(false),
            quick_names: RefCell::default(),
            quick_shown: RefCell::default(),
            usage,
        };
        ui.explore_count();
        Ok(ui)
    }

    pub fn window(&self) -> &slint::Window {
        self.window.window()
    }

    /// Draw the shape and move the content to follow it.
    pub fn set_frame(&self, goo: &Goo) {
        let scale = self.window().scale_factor();
        let width = (goo::WIDTH * scale).round() as u32;
        let height = (goo::HEIGHT * scale).round() as u32;
        let w = &self.window;
        w.set_blob(Image::from_rgba8_premultiplied(
            goo.render(scale, width, height),
        ));
        let (x, y, pill_w, pill_h) = goo.pill();
        let shape = goo.shape();
        w.set_pill_x(x);
        w.set_pill_y(y);
        w.set_pill_w(pill_w);
        w.set_pill_h(pill_h);
        let (drop_x, drop_y) = goo.drop_center();
        w.set_drop_x(drop_x);
        w.set_drop_y(drop_y);
        w.set_round(goo.look() == goo::Look::Drop || goo.anchor().sideways() || goo.carried());
        w.set_drop_r(shape.drop_r.max(0.0));
        w.set_content(shape.content.clamp(0.0, 1.0));
    }

    /// `thumb` loads an image file's thumbnail; it is only asked for images.
    pub fn set_tiles(&self, tiles: &[TileView], thumb: impl Fn(&Path) -> Option<Image>) {
        let rows: Vec<crate::ShelfTileData> = tiles
            .iter()
            .map(|tile| {
                let picture = tile.image.as_deref().and_then(&thumb);
                crate::ShelfTileData {
                    id: i32::try_from(tile.id).unwrap_or(i32::MAX),
                    name: tile.name.as_str().into(),
                    ext: tile.ext.as_str().into(),
                    has_thumb: picture.is_some(),
                    thumb: picture.unwrap_or_default(),
                }
            })
            .collect();
        self.window.set_count(rows.len() as i32);
        self.window.set_tiles(Rc::new(VecModel::from(rows)).into());
    }

    pub fn on_remove(&self, f: impl Fn(u64) + 'static) {
        self.window.on_remove(move |id| f(id as u64));
    }

    pub fn on_clear(&self, f: impl Fn() + 'static) {
        self.window.on_clear(f);
    }

    /// `None` drags every item.
    pub fn on_drag_out(&self, f: impl Fn(Option<u64>) + 'static) {
        self.window.on_drag_out(move |id| f(u64::try_from(id).ok()));
    }

    pub fn on_open_item(&self, f: impl Fn(u64) + 'static) {
        self.window.on_open_item(move |id| f(id as u64));
    }

    pub fn set_clips(&self, clips: &[ClipView], ready: bool) {
        let rows: Vec<crate::ClipEntryData> = clips
            .iter()
            .map(|clip| crate::ClipEntryData {
                kind: match clip.kind {
                    ClipKind::Text => 0,
                    ClipKind::Link => 1,
                    ClipKind::Picture => 2,
                },
                label: clip.label.as_str().into(),
                detail: clip.detail.as_str().into(),
                pinned: clip.pinned,
                has_thumb: clip.thumb.is_some(),
                thumb: clip.thumb.clone().unwrap_or_default(),
            })
            .collect();
        self.window.set_clips(Rc::new(VecModel::from(rows)).into());
        self.window.set_clips_ready(ready);
    }

    pub fn clip_query(&self) -> String {
        self.window.get_clip_query().into()
    }

    pub fn clip_pinned_only(&self) -> bool {
        self.window.get_clip_pinned()
    }

    pub fn set_gestures_on(&self, on: bool) {
        self.window.set_gestures_on(on);
    }

    /// The closed island was scrolled on: sideways and up, in pixels.
    pub fn on_pill_wheel(&self, f: impl Fn(f32, f32) + 'static) {
        self.window.on_pill_wheel(f);
    }

    /// What a scroll on the closed island just did; "" takes it away.
    pub fn set_pill_note(&self, icon: &str, text: &str) {
        self.set_activity(icon, text, -1.0);
    }

    pub fn set_activity(&self, icon: &str, text: &str, level: f32) {
        if self.window.get_pill_note() != text {
            self.window.set_pill_note(text.into());
        }
        if self.window.get_pill_note_icon() != icon {
            self.window.set_pill_note_icon(icon.into());
        }
        if self.window.get_pill_level() != level {
            self.window.set_pill_level(level);
        }
    }

    /// The resting bars' heights from the sound itself; `None` when the
    /// sound cannot be read, and the bars move on their own.
    pub fn set_beat(&self, levels: Option<[f32; beat::BARS]>) {
        self.window.set_beat_live(levels.is_some());
        if let Some(levels) = levels {
            self.window
                .set_beat(Rc::new(VecModel::from(levels.to_vec())).into());
        }
    }

    /// `None` when nothing is playing.
    pub fn set_music(&self, music: Option<&MusicView>) {
        let Some(m) = music else {
            self.window.set_music_on(false);
            return;
        };
        self.window.set_music(crate::MusicData {
            title: m.title.as_str().into(),
            artist: m.artist.as_str().into(),
            app: m.app.as_str().into(),
            playing: m.playing,
            can_previous: m.can_previous,
            can_next: m.can_next,
            progress: music::progress(m.position_ms, m.duration_ms),
            elapsed: music::clock(m.position_ms).into(),
            total: music::clock(m.duration_ms).into(),
            length_s: i32::try_from(m.duration_ms / 1000).unwrap_or(i32::MAX),
            can_seek: m.can_seek,
            shuffle: m.shuffle.map_or(-1, i32::from),
            repeat: match m.repeat {
                None => -1,
                Some(Repeat::Off) => 0,
                Some(Repeat::All) => 1,
                Some(Repeat::One) => 2,
            },
            volume: m.volume.map_or(-1.0, |v| v.clamp(0.0, 1.0)),
            muted: m.muted,
            switchable: m.switchable,
            on_headphones: m.outputs.iter().any(|o| o.current && o.headphones),
            outputs: Rc::new(VecModel::from(
                m.outputs
                    .iter()
                    .map(|o| crate::OutputData {
                        id: o.id.as_str().into(),
                        name: o.name.as_str().into(),
                        current: o.current,
                        headphones: o.headphones,
                    })
                    .collect::<Vec<_>>(),
            ))
            .into(),
            has_art: m.art.is_some(),
            art: m.art.clone().unwrap_or_default(),
        });
        self.window.set_music_on(true);
    }

    /// Offer the Mixer tab; without it an open Mixer tab goes back to Music.
    pub fn set_mixer_on(&self, on: bool) {
        self.window.set_mixer_on(on);
        self.explore_count();
        if !on && self.tab() == music::Tab::Mixer {
            self.set_tab(music::Tab::Music);
        }
    }

    /// The fixed output and mic channels, then each app's.
    pub fn set_mixer(&self, output: &ChannelView, mic: &ChannelView, apps: &[ChannelView]) {
        self.window.set_mixer_output(output.data());
        self.window.set_mixer_mic(mic.data());
        use slint::Model;
        let same_rows = self.mixer_apps.row_count() == apps.len()
            && apps.iter().enumerate().all(|(i, app)| {
                self.mixer_apps
                    .row_data(i)
                    .is_some_and(|row| row.key == app.key.as_str())
            });
        if same_rows {
            for (i, app) in apps.iter().enumerate() {
                let data = app.data();
                if self.mixer_apps.row_data(i).as_ref() != Some(&data) {
                    self.mixer_apps.set_row_data(i, data);
                }
            }
        } else {
            self.mixer_apps
                .set_vec(apps.iter().map(ChannelView::data).collect::<Vec<_>>());
        }
    }

    /// Offer the System tab; without it an open System tab goes back to Music.
    pub fn set_system_on(&self, on: bool) {
        self.window.set_system_on(on);
        self.explore_count();
        if !on && self.tab() == music::Tab::System {
            self.set_tab(music::Tab::Music);
            self.window.set_system_detail(-1);
        }
    }

    /// The list open on the System tab, if any.
    pub fn system_detail(&self) -> Option<system::Detail> {
        system::Detail::from_index(self.window.get_system_detail())
    }

    pub fn set_system_detail(&self, detail: Option<system::Detail>) {
        self.window
            .set_system_detail(detail.map_or(-1, system::Detail::index));
    }

    pub fn set_rows(&self, title: &str, rows: &[system::RowView]) {
        use slint::Model;
        self.window.set_detail_title(title.into());
        let rows: Vec<crate::RowData> = rows.iter().map(row_data).collect();
        if self.rows.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() {
                if self.rows.row_data(index).as_ref() != Some(&row) {
                    self.rows.set_row_data(index, row);
                }
            }
        } else {
            self.rows.set_vec(rows);
        }
    }

    pub fn set_cards(&self, cards: &[system::CardView]) {
        let cards: Vec<crate::CardData> = cards.iter().map(card_data).collect();
        use slint::Model;
        if self.cards.row_count() == cards.len() {
            for (row, card) in cards.into_iter().enumerate() {
                if self.cards.row_data(row).as_ref() != Some(&card) {
                    self.cards.set_row_data(row, card);
                }
            }
        } else {
            self.cards.set_vec(cards);
        }
    }

    /// Offer the Downloads tab; without it an open Downloads tab goes back
    /// to the shelf.
    pub fn set_downloads_on(&self, on: bool) {
        self.window.set_downloads_on(on);
        self.explore_count();
        if !on {
            self.window.set_downloads_pill("".into());
            if self.tab() == music::Tab::Downloads {
                self.set_tab(music::Tab::Shelf);
            }
        }
    }

    /// `ready`: the folder could be read; `pill`: what the resting pill says.
    pub fn set_downloads(&self, ready: bool, rows: &[downloads::FileRowView], pill: Option<&str>) {
        use slint::Model;
        self.window.set_downloads_ready(ready);
        self.window.set_downloads_pill(pill.unwrap_or("").into());
        let rows: Vec<crate::FileRowData> = rows
            .iter()
            .map(|row| crate::FileRowData {
                name: row.name.as_str().into(),
                detail: row.detail.as_str().into(),
                active: row.active,
                new: row.new,
            })
            .collect();
        if self.files.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() {
                if self.files.row_data(index).as_ref() != Some(&row) {
                    self.files.set_row_data(index, row);
                }
            }
        } else {
            self.files.set_vec(rows);
        }
    }

    /// Offer the Agents tab; without it an open Agents tab goes back to the
    /// shelf.
    pub fn set_agents_on(&self, on: bool) {
        self.window.set_agents_on(on);
        self.explore_count();
        if !on && self.tab() == music::Tab::Agents {
            self.set_tab(music::Tab::Shelf);
        }
    }

    /// Offer the Screen time tab; without it an open one goes back to the
    /// shelf.
    pub fn set_usage_on(&self, on: bool) {
        self.window.set_usage_on(on);
        self.explore_count();
        if !on && self.tab() == music::Tab::ScreenTime {
            self.set_tab(music::Tab::Shelf);
        }
    }

    /// How the Screen time tab finds a program's icon, by its path.
    pub fn set_usage_icons(&self, lookup: impl Fn(&str) -> Option<IconPixels> + 'static) {
        *self.usage.lookup.borrow_mut() = Some(Box::new(lookup));
    }

    /// Show the usage log as it is now; `today` is the local day number.
    pub fn set_usage(&self, log: &zeta_usage::Log, today: i64) {
        if self.usage.today.replace(today) != today {
            self.usage.back.set(None);
        }
        self.usage.log.borrow_mut().clone_from(log);
        self.usage.fill(&self.window);
    }

    /// Turn the Screen time tab to its week with one day picked (0 is six
    /// days ago, 6 today).
    pub fn show_usage_week(&self, index: i32) {
        self.window.invoke_usage_viewed(1);
        if (0..7).contains(&index) {
            self.window.invoke_usage_pick(index);
        }
    }

    /// `None` while the logs are first read.
    pub fn set_agents(&self, summary: Option<&zeta_agents::Summary>, now: i64) {
        let Some(summary) = summary else {
            self.window.set_agents_state(0);
            return;
        };
        if !agents::any_found(summary) {
            self.window.set_agents_state(2);
            return;
        }
        let cards: Vec<crate::AgentCardData> = agents::cards(summary, now)
            .into_iter()
            .map(|c| crate::AgentCardData {
                name: c.name.into(),
                model: c.model.into(),
                cost: c.cost.into(),
                detail: c.detail.into(),
                bars: slint::ModelRc::new(slint::VecModel::from(c.bars)),
                history: slint::ModelRc::new(slint::VecModel::from(
                    c.history
                        .into_iter()
                        .map(|row| crate::AgentDayData {
                            label: row.label.into(),
                            requests: row.requests.into(),
                            tokens: row.tokens.into(),
                            price: row.price.into(),
                        })
                        .collect::<Vec<_>>(),
                )),
                limit: c.limit.into(),
                limit_fill: c.limit_fill,
                live: c.live,
                compact: c.compact,
            })
            .collect();
        self.window
            .set_agent_cards(slint::ModelRc::new(slint::VecModel::from(cards)));
        self.window
            .set_agents_footer(agents::footer(summary).into());
        self.window.set_agents_state(1);
    }

    pub fn today_on(&self) -> bool {
        self.window.get_today_on()
    }

    /// Offer the Today tab; without it an open Today tab goes back to the
    /// shelf.
    pub fn set_today_on(&self, on: bool) {
        self.window.set_today_on(on);
        self.explore_count();
        if !on && self.tab() == music::Tab::Workspace {
            self.set_tab(music::Tab::Shelf);
        }
    }

    /// The Workspace tab: the Today tile, the note tiles, the next event and
    /// where each sits.
    pub fn set_workspace(
        &self,
        today: &today::TodayView,
        notes: &[workspace::NoteTileView],
        event: Option<&today::EventTileView>,
        placed: &[workspace::Placed],
    ) {
        use slint::Model;
        self.window.set_today(crate::TodayData {
            date: today.date.as_str().into(),
            is_today: today.is_today,
            left: count(today.left),
            done: count(today.done),
            problem: today.problem.as_str().into(),
            tab: i32::from(today.tab),
        });
        let events: Vec<crate::EventRowData> = today
            .events
            .iter()
            .map(|e| crate::EventRowData {
                time: e.time.as_str().into(),
                title: e.title.as_str().into(),
                live: e.live,
            })
            .collect();
        self.window
            .set_ws_events(slint::ModelRc::new(VecModel::from(events)));
        let rows: Vec<crate::TaskRowData> = today.tasks.iter().map(task_data).collect();
        if self.tasks.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() {
                if self.tasks.row_data(index).as_ref() != Some(&row) {
                    self.tasks.set_row_data(index, row);
                }
            }
        } else {
            self.tasks.set_vec(rows);
        }
        // Tiles hold models, which compare by identity: compare the views.
        let mut shown = self.shown_notes.borrow_mut();
        if shown.len() == notes.len() {
            for (index, note) in notes.iter().enumerate() {
                if shown[index] != *note {
                    self.notes.set_row_data(index, note_data(note));
                }
            }
        } else {
            self.notes
                .set_vec(notes.iter().map(note_data).collect::<Vec<_>>());
        }
        *shown = notes.to_vec();
        self.window.set_ws_event(match event {
            Some(e) => crate::EventTileData {
                shown: true,
                title: e.title.as_str().into(),
                when: e.when.as_str().into(),
                live: e.live,
            },
            None => crate::EventTileData::default(),
        });
        let slots: Vec<crate::TileSlotData> = placed
            .iter()
            .map(|p| {
                let (kind, index) = match p.item {
                    workspace::Item::Today => (0, 0),
                    workspace::Item::Note(i, _) => (1, count(i)),
                    workspace::Item::Event => (2, 0),
                    workspace::Item::New => (3, 0),
                };
                crate::TileSlotData {
                    kind,
                    index,
                    page: count(p.page),
                    col: i32::from(p.col),
                    row: i32::from(p.row),
                    w: i32::from(p.w),
                    h: i32::from(p.h),
                }
            })
            .collect();
        if self.slots.iter().ne(slots.iter().cloned()) {
            self.slots.set_vec(slots);
        }
        self.window.set_ws_pages(count(workspace::pages(placed)));
    }

    /// What the add line understood, shown at its end; "" for nothing.
    /// The Calendar: its mode (0 day, 1 month, 2 year), title, month cells,
    /// the picked day's rows and title, and the year's months.
    pub fn set_calendar(&self, shown: &CalendarShown) {
        let w = &self.window;
        w.set_cal_mode(shown.mode);
        w.set_cal_panel(shown.panel);
        w.set_cal_title(shown.title.as_str().into());
        w.set_cal_day_title(shown.day_title.as_str().into());
        let cells: Vec<crate::CalCellData> = shown
            .cells
            .iter()
            .map(|c| crate::CalCellData {
                day: c.date.day as i32,
                out: c.out,
                today: c.today,
                picked: c.picked,
                dots: slint::ModelRc::new(VecModel::from(
                    c.dots.iter().map(|d| i32::from(*d)).collect::<Vec<_>>(),
                )),
            })
            .collect();
        w.set_cal_cells(slint::ModelRc::new(VecModel::from(cells)));
        let rows: Vec<crate::DayRowData> = shown
            .rows
            .iter()
            .map(|r| crate::DayRowData {
                time: r.time.as_str().into(),
                title: r.title.as_str().into(),
                color: i32::from(r.color),
                now: r.now,
                task: r.task.map_or(-1, |id| count(id as usize)),
                done: r.done,
                location: r.location.as_str().into(),
            })
            .collect();
        w.set_cal_rows(slint::ModelRc::new(VecModel::from(rows)));
        let months: Vec<crate::MiniMonthData> = shown
            .months
            .iter()
            .map(|m| crate::MiniMonthData {
                name: m.name.as_str().into(),
                offset: i32::from(m.offset),
                levels: slint::ModelRc::new(VecModel::from(
                    m.levels.iter().map(|l| i32::from(*l)).collect::<Vec<_>>(),
                )),
            })
            .collect();
        w.set_cal_months(slint::ModelRc::new(VecModel::from(months)));
    }

    pub fn on_calendar(&self, f: impl Fn(CalEvent) + 'static) {
        let f = Rc::new(f);
        let at = |i: i32| usize::try_from(i).unwrap_or(0);
        let g = f.clone();
        self.window.on_cal_mode_set(move |m| g(CalEvent::Mode(m)));
        let g = f.clone();
        self.window
            .on_cal_panel_set(move |on| g(CalEvent::Panel(on)));
        let g = f.clone();
        self.window.on_cal_step(move |n| g(CalEvent::Step(n)));
        let g = f.clone();
        self.window.on_cal_today(move || g(CalEvent::Today));
        let g = f.clone();
        self.window.on_cal_pick(move |i| g(CalEvent::Pick(at(i))));
        let g = f.clone();
        self.window
            .on_cal_open_day(move |i| g(CalEvent::OpenDay(at(i))));
        let g = f.clone();
        self.window
            .on_cal_open_month(move |i| g(CalEvent::OpenMonth(at(i))));
        let g = f.clone();
        self.window.on_cal_notes(move |i| g(CalEvent::Notes(at(i))));
        self.window
            .on_cal_add(move |text| f(CalEvent::Add(text.to_string())));
    }

    /// The Week's columns.
    pub fn set_week(&self, week: &today::WeekView) {
        let columns: Vec<crate::WeekColumnData> = week
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| crate::WeekColumnData {
                title: c.title.as_str().into(),
                date: c.date.as_str().into(),
                today: i == 1,
                events: slint::ModelRc::new(VecModel::from(
                    c.events
                        .iter()
                        .map(|e| crate::EventRowData {
                            time: e.time.as_str().into(),
                            title: e.title.as_str().into(),
                            live: e.live,
                        })
                        .collect::<Vec<_>>(),
                )),
                tasks: slint::ModelRc::new(VecModel::from(
                    c.tasks.iter().map(task_data).collect::<Vec<_>>(),
                )),
            })
            .collect();
        self.window
            .set_ws_week(slint::ModelRc::new(VecModel::from(columns)));
    }

    /// The Week: a task dropped on a column, or one added to it (0 the
    /// Inbox).
    pub fn on_week(
        &self,
        dropped: impl Fn(u64, usize) + 'static,
        added: impl Fn(usize, String) + 'static,
    ) {
        let column = |c: i32| usize::try_from(c).unwrap_or(0);
        self.window
            .on_week_drop(move |id, c| dropped(id as u64, column(c)));
        self.window
            .on_week_add(move |c, text| added(column(c), text.to_string()));
    }

    pub fn workspace_view_shown(&self) -> i32 {
        self.window.get_ws_view()
    }

    /// What the add line understood, and whether it rings (a bell).
    pub fn set_hint(&self, hint: &str, bell: bool) {
        self.window.set_ws_hint(hint.into());
        self.window.set_ws_bell(bell);
    }

    /// The Today tile asks for a task change or another day.
    pub fn on_today(&self, f: impl Fn(TodayEvent) + 'static) {
        let f = Rc::new(f);
        let g = f.clone();
        self.window
            .on_task_edit(move |id, text| g(TodayEvent::Edit(id as u64, text.to_string())));
        let g = f.clone();
        self.window
            .on_task_high(move |id, on| g(TodayEvent::High(id as u64, on)));
        let g = f.clone();
        self.window
            .on_task_move(move |id, kind| g(TodayEvent::Move(id as u64, kind)));
        let g = f.clone();
        self.window
            .on_day_step(move |n| g(TodayEvent::Step(i64::from(n))));
        let g = f.clone();
        self.window.on_task_reorder(move |id, before| {
            g(TodayEvent::Reorder(id as u64, u64::try_from(before).ok()))
        });
        let g = f.clone();
        self.window.on_day_today(move || g(TodayEvent::Today));
        self.window
            .on_today_tab(move |n| f(TodayEvent::Tab(u8::from(n == 1))));
    }

    pub fn workspace_view(&self) -> i32 {
        self.window.get_ws_view()
    }

    pub fn set_workspace_view(&self, view: i32) {
        self.window.set_ws_view(view);
    }

    /// What the resting pill says about a task that came due; "" for none.
    /// The glyph before the pill's message (a bell by default).
    pub fn set_reminder_icon(&self, glyph: &str) {
        self.window.set_reminder_icon(glyph.into());
    }

    pub fn on_grip(&self, f: impl Fn() + 'static) {
        self.window.on_grip_pressed(f);
    }

    pub fn on_pill(&self, f: impl Fn() + 'static) {
        self.window.on_pill_clicked(f);
    }

    pub fn set_reminder(&self, text: &str) {
        self.window.set_reminder(text.into());
    }

    pub fn on_task_add(&self, f: impl Fn(String) + 'static) {
        self.window.on_task_add(move |text| f(text.to_string()));
    }

    pub fn on_task_toggle(&self, f: impl Fn(u64) + 'static) {
        self.window.on_task_toggle(move |id| f(id as u64));
    }

    pub fn on_task_remove(&self, f: impl Fn(u64) + 'static) {
        self.window.on_task_remove(move |id| f(id as u64));
    }

    pub fn on_task_typed(&self, f: impl Fn(String) + 'static) {
        self.window.on_task_typed(move |text| f(text.to_string()));
    }

    pub fn on_open_note(&self, f: impl Fn(u64) + 'static) {
        self.window.on_open_note(move |id| f(id as u64));
    }

    /// Show `view` in the editor with the cursor on `row`, `cursor` bytes in
    /// (`None` for the end); `None` closes it. `index` is the note's place
    /// among the tiles, for its menu.
    pub fn set_editor(
        &self,
        view: Option<(&editor::EditorView, usize)>,
        row: usize,
        cursor: Option<usize>,
    ) {
        let w = &self.window;
        let Some((view, index)) = view else {
            w.set_ws_editing(false);
            return;
        };
        w.set_ed_id(count(view.id as usize));
        w.set_ed_index(count(index));
        w.set_ed_name(view.name.as_str().into());
        w.set_ed_tint(i32::from(view.color));
        w.set_ed_meta(view.meta.as_str().into());
        let rows: Vec<crate::EditorRowData> = view.rows.iter().map(editor_row).collect();
        w.set_ed_rows(slint::ModelRc::new(VecModel::from(rows)));
        let others: Vec<crate::JumpData> = view
            .others
            .iter()
            .map(|(id, color)| crate::JumpData {
                id: count(*id as usize),
                color: i32::from(*color),
            })
            .collect();
        w.set_ed_others(slint::ModelRc::new(VecModel::from(others)));
        w.set_ed_cursor(cursor.map_or(-1, count));
        w.set_ed_focus(count(row));
        w.set_ws_editing(true);
    }

    /// One row changed as typed: render it again without moving the cursor.
    pub fn set_editor_row(&self, row: usize, line: &(workspace::NoteLineView, String)) {
        let rows = self.window.get_ed_rows();
        if row < slint::Model::row_count(&rows) {
            slint::Model::set_row_data(&rows, row, editor_row(line));
        }
    }

    pub fn set_editor_meta(&self, meta: &str, name: &str) {
        self.window.set_ed_meta(meta.into());
        self.window.set_ed_name(name.into());
    }

    /// Draw the editor grown at once; for the smoke shots.
    pub fn set_editor_still(&self, still: bool) {
        self.window.set_ed_still(still);
    }

    pub fn on_editor(&self, f: impl Fn(EditorEvent) + 'static) {
        let f = Rc::new(f);
        let row = |r: i32| usize::try_from(r).unwrap_or(0);
        let g = f.clone();
        self.window
            .on_ed_edit(move |r, text| g(EditorEvent::Edit(row(r), text.to_string())));
        let g = f.clone();
        self.window.on_ed_enter(move |r, text, at| {
            g(EditorEvent::Enter(row(r), text.to_string(), row(at)))
        });
        let g = f.clone();
        self.window
            .on_ed_backspace(move |r| g(EditorEvent::BackspaceStart(row(r))));
        let g = f.clone();
        self.window
            .on_ed_tick(move |r| g(EditorEvent::Tick(row(r))));
        let g = f.clone();
        self.window
            .on_ed_tool(move |r, mark| g(EditorEvent::Tool(row(r), mark)));
        let g = f.clone();
        self.window
            .on_ed_rename(move |name| g(EditorEvent::Rename(name.to_string())));
        let g = f.clone();
        self.window
            .on_ed_jump(move |id| g(EditorEvent::Jump(id as u64)));
        self.window.on_ed_back(move || f(EditorEvent::Back));
    }

    pub fn on_note_change(&self, f: impl Fn(NoteChange) + 'static) {
        let f = Rc::new(f);
        let g = f.clone();
        self.window
            .on_note_rename(move |id, name| g(NoteChange::Rename(id as u64, name.to_string())));
        let g = f.clone();
        self.window.on_note_recolor(move |id, c| {
            g(NoteChange::Color(id as u64, u8::try_from(c).unwrap_or(0)))
        });
        let g = f.clone();
        self.window.on_note_resize(move |id, s| {
            g(NoteChange::Size(id as u64, u8::try_from(s).unwrap_or(0)))
        });
        let g = f.clone();
        self.window
            .on_note_pin(move |id, on| g(NoteChange::Pin(id as u64, on)));
        let g = f.clone();
        self.window
            .on_note_duplicate(move |id| g(NoteChange::Duplicate(id as u64)));
        let g = f.clone();
        self.window
            .on_note_delete(move |id| g(NoteChange::Delete(id as u64)));
        let g = f.clone();
        self.window.on_note_drop(move |id, page, col, row| {
            g(NoteChange::Drop {
                id: id as u64,
                page: usize::try_from(page).unwrap_or(0),
                col: u8::try_from(col).unwrap_or(0),
                row: u8::try_from(row).unwrap_or(0),
            })
        });
        let g = f.clone();
        self.window
            .on_new_from(move |kind| g(NoteChange::New(kind)));
        let g = f.clone();
        self.window
            .on_restore_note(move |id| g(NoteChange::Restore(id as u64)));
        let g = f.clone();
        self.window.on_undo(move || g(NoteChange::Undo));
        let g = f.clone();
        self.window.on_set_board(move |on| g(NoteChange::Board(on)));
        self.window
            .on_open_settings(move || f(NoteChange::Settings));
    }

    /// Search: the query as typed, and a hit opened by index.
    pub fn on_search(&self, changed: impl Fn(String) + 'static, open: impl Fn(usize) + 'static) {
        self.window
            .on_search_changed(move |text| changed(text.to_string()));
        self.window
            .on_search_open(move |i| open(usize::try_from(i).unwrap_or(0)));
    }

    pub fn set_search_hits(&self, hits: &[SearchHitShown]) {
        let rows: Vec<crate::SearchHitData> = hits
            .iter()
            .map(|h| crate::SearchHitData {
                kind: h.kind,
                title: h.title.as_str().into(),
                snippet: h.snippet.as_str().into(),
                when: h.when.as_str().into(),
                heading: h.heading.as_str().into(),
            })
            .collect();
        self.window
            .set_ws_hits(slint::ModelRc::new(VecModel::from(rows)));
    }

    pub fn capture_on(&self) -> bool {
        self.window.get_cap_on()
    }

    /// Show or hide the capture line.
    pub fn set_capture(&self, on: bool) {
        self.window.set_cap_on(on);
    }

    /// Capture: the text saved with Enter, or Escape.
    pub fn on_capture(&self, saved: impl Fn(String) + 'static, cancelled: impl Fn() + 'static) {
        self.window
            .on_cap_submit(move |text| saved(text.to_string()));
        self.window.on_cap_cancel(cancelled);
    }

    pub fn hide_search(&self) {
        self.window.set_ws_searching(false);
    }

    /// Open search with a query typed in (for the smoke shots).
    pub fn show_search(&self, query: &str) {
        self.window.set_ws_query(query.into());
        self.window.set_ws_searching(true);
    }

    /// Recently deleted notes: (id, name, "2h ago").
    pub fn set_trash(&self, rows: &[(u64, String, String)]) {
        let rows: Vec<crate::TrashRowData> = rows
            .iter()
            .map(|(id, name, ago)| crate::TrashRowData {
                id: count(*id as usize),
                name: name.as_str().into(),
                ago: ago.as_str().into(),
            })
            .collect();
        self.window
            .set_ws_trash(slint::ModelRc::new(VecModel::from(rows)));
    }

    /// "Deleted Ideas" while it can be undone; "" hides the toast.
    pub fn set_undo(&self, text: &str) {
        self.window.set_ws_undo(text.into());
    }

    /// Open a Workspace menu (1 a note's, 2 new, 3 more) at (x, y); for
    /// the smoke shots.
    pub fn show_menu(&self, menu: i32, x: f32, y: f32, index: usize) {
        self.window.set_ws_menu_x(x);
        self.window.set_ws_menu_y(y);
        self.window.set_ws_menu_index(count(index));
        self.window.set_ws_menu(menu);
    }

    pub fn set_board(&self, board: bool) {
        self.window.set_ws_board(board);
    }

    pub fn on_wants_keys(&self, f: impl Fn() + 'static) {
        self.window.on_wants_keys(f);
    }

    pub fn on_keys_done(&self, f: impl Fn() + 'static) {
        self.window.on_keys_done(f);
    }

    /// The island window holds the keyboard.
    pub fn has_focus(&self) -> bool {
        use slint::winit_030::WinitWindowAccessor;
        self.window
            .window()
            .with_winit_window(|window| window.has_focus())
            .unwrap_or(false)
    }

    pub fn file_count(&self) -> usize {
        use slint::Model;
        self.files.row_count()
    }

    pub fn on_open_file(&self, f: impl Fn(usize) + 'static) {
        self.window
            .on_open_file(move |index| f(usize::try_from(index).unwrap_or(usize::MAX)));
    }

    pub fn on_reveal_file(&self, f: impl Fn(usize) + 'static) {
        self.window
            .on_reveal_file(move |index| f(usize::try_from(index).unwrap_or(usize::MAX)));
    }

    pub fn on_open_downloads(&self, f: impl Fn() + 'static) {
        self.window.on_open_downloads(f);
    }

    /// Every mic is held muted; `failed` when one would not mute.
    pub fn set_mic_muted(&self, muted: bool, failed: bool) {
        self.window.set_mic_muted(muted);
        self.window.set_mic_failed(muted && failed);
    }

    /// A channel's new level: "" the output, "mic" the mic, else an app key.
    pub fn on_mixer_level(&self, f: impl Fn(String, f32) + 'static) {
        self.window
            .on_mixer_level(move |key, level| f(key.to_string(), level));
    }

    pub fn on_mixer_mute(&self, f: impl Fn(String) + 'static) {
        self.window.on_mixer_mute(move |key| f(key.to_string()));
    }

    /// `None` when the timer is not installed.
    pub fn set_timer(&self, timer: Option<&TimerView>) {
        let Some(t) = timer else {
            self.window.set_timer_on(false);
            self.explore_count();
            if self.tab() == music::Tab::Timer {
                self.set_tab(music::Tab::Shelf);
            }
            return;
        };
        self.window.set_timer(crate::TimerData {
            state: match t.state {
                TimerState::Idle => 0,
                TimerState::Running => 1,
                TimerState::Paused => 2,
                TimerState::Finished => 3,
            },
            mode: match t.mode {
                TimerMode::Timer => 0,
                TimerMode::Focus => 1,
                TimerMode::Stopwatch => 2,
            },
            minutes: i32::try_from(t.minutes).unwrap_or(i32::MAX),
            label: t.label.as_str().into(),
            clock: t.clock.as_str().into(),
            progress: t.progress,
            next_label: t.next_label.as_str().into(),
        });
        self.window.set_timer_on(true);
        self.explore_count();
    }

    pub fn on_timer_action(&self, f: impl Fn(TimerAction) + 'static) {
        self.window.on_timer_action(move |action| {
            f(match action {
                0 => TimerAction::Start,
                1 => TimerAction::Pause,
                2 => TimerAction::Resume,
                4 => TimerAction::Next,
                _ => TimerAction::Reset,
            })
        });
    }

    pub fn on_timer_mode(&self, f: impl Fn(TimerMode) + 'static) {
        self.window.on_timer_mode(move |mode| {
            f(match mode {
                1 => TimerMode::Focus,
                2 => TimerMode::Stopwatch,
                _ => TimerMode::Timer,
            })
        });
    }

    pub fn on_timer_minutes(&self, f: impl Fn(u32) + 'static) {
        self.window
            .on_timer_minutes(move |minutes| f(u32::try_from(minutes).unwrap_or(1)));
    }

    /// The shaken-open shelf is only for dropping: no Links or Music tabs.
    pub fn set_tabs_shown(&self, shown: bool) {
        self.window.set_tabs(shown);
    }

    /// The header shows an Explore button instead of the row of tabs.
    pub fn set_menu_grid(&self, grid: bool) {
        if self.window.get_menu_grid() != grid {
            self.window.set_menu_grid(grid);
        }
    }

    /// The tabs the owner wants in the island, in order.
    pub fn set_sections(&self, tabs: &[i32]) {
        if *self.sections.borrow() == tabs {
            return;
        }
        *self.sections.borrow_mut() = tabs.to_vec();
        self.explore_count();
        // A section just hidden is not left open.
        let (tab, shown) = (self.window.get_tab(), self.explore_shown.borrow());
        if tab != 9 && !shown.contains(&tab) {
            let to = if shown.contains(&2) { 2 } else { shown[0] };
            self.window.set_tab(to);
        }
    }

    /// Bring the header's tabs and Explore's tiles up to date with the
    /// sections on offer; how many there are.
    pub fn explore_count(&self) -> usize {
        let w = &self.window;
        let on = |tab: i32| match tab {
            3 => w.get_timer_on(),
            4 => w.get_mixer_on(),
            5 => w.get_system_on(),
            6 => w.get_downloads_on(),
            7 => w.get_today_on(),
            8 => w.get_agents_on(),
            10 => w.get_usage_on(),
            _ => true,
        };
        let mut tabs: Vec<i32> = self
            .sections
            .borrow()
            .iter()
            .copied()
            .filter(|tab| on(*tab))
            .collect();
        if tabs.is_empty() {
            tabs.push(0);
        }
        if *self.explore_shown.borrow() != tabs {
            self.quick_stale.set(true);
            let tiles: Vec<crate::ExploreTile> = tabs
                .iter()
                .filter_map(|tab| quick::ACTIONS.iter().find(|a| a.3 == *tab))
                .map(|a| {
                    let [r, g, b] = quick::tint(a.0);
                    crate::ExploreTile {
                        tab: a.3,
                        label: a.1.into(),
                        icon: a.2.into(),
                        tint: slint::Color::from_rgb_u8(r, g, b),
                    }
                })
                .collect();
            w.set_explore(Rc::new(VecModel::from(tiles)).into());
            *self.explore_shown.borrow_mut() = tabs.clone();
        }
        tabs.len()
    }

    /// The buttons pinned left, right and below; `None` for none.
    pub fn set_quick(&self, sides: Option<[Vec<String>; 3]>) {
        if !self.quick_stale.take() && *self.quick_shown.borrow() == sides {
            return;
        }
        let offered = self.explore_shown.borrow();
        let names = self.quick_names.borrow();
        let list = |keys: Option<&Vec<String>>| {
            let rows: Vec<crate::QuickData> = keys
                .map(|keys| keys.as_slice())
                .unwrap_or_default()
                .iter()
                .take(quick::PER_SIDE)
                .map(
                    |key| match quick::action(key).filter(|a| a.3 < 0 || offered.contains(&a.3)) {
                        Some(a) => crate::QuickData {
                            kind: a.3,
                            label: names
                                .get(a.0)
                                .map(|name| name.trim())
                                .filter(|name| !name.is_empty())
                                .unwrap_or(a.1)
                                .into(),
                            icon: a.2.into(),
                        },
                        None => crate::QuickData {
                            kind: quick::EMPTY,
                            label: "".into(),
                            icon: "".into(),
                        },
                    },
                )
                .collect();
            slint::ModelRc::from(Rc::new(VecModel::from(rows)))
        };
        let side = |i: usize| sides.as_ref().map(|s| &s[i]);
        self.window.set_quick_left(list(side(0)));
        self.window.set_quick_right(list(side(1)));
        self.window.set_quick_bottom(list(side(2)));
        drop(offered);
        drop(names);
        *self.quick_shown.borrow_mut() = sides;
    }

    /// The owner's names for the buttons, by what they open.
    pub fn set_quick_names(&self, names: &std::collections::BTreeMap<String, String>) {
        if *self.quick_names.borrow() != *names {
            *self.quick_names.borrow_mut() = names.clone();
            self.quick_stale.set(true);
        }
    }

    /// Which switches are on (pinned, awake, microphone muted, recording)
    /// and which are there to use (keep awake, microphone, recorder,
    /// screenshot).
    pub fn set_quick_state(&self, lit: [bool; 4], on: [bool; 4]) {
        let w = &self.window;
        w.set_q_pinned(lit[0]);
        w.set_q_awake(lit[1]);
        w.set_q_muted(lit[2]);
        w.set_q_recording(lit[3]);
        w.set_q_awake_on(on[0]);
        w.set_q_mic_on(on[1]);
        w.set_q_record_on(on[2]);
        w.set_q_snap_on(on[3]);
    }

    /// A switch button was pressed: one of `quick::PIN` and the rest.
    pub fn on_quick_action(&self, f: impl Fn(i32) + 'static) {
        self.window.on_quick_action(f);
    }

    /// Is this point of the window on a pinned button or in its gap?
    pub fn quick_hit(&self, x: f32, y: f32) -> bool {
        let w = &self.window;
        let shown = self.quick_shown.borrow();
        let Some(sides) = shown.as_ref() else {
            return false;
        };
        if !w.get_tabs() || w.get_content() < 0.5 {
            return false;
        }
        let size = w.window().size().to_logical(w.window().scale_factor());
        quick::hit(
            quick::Box {
                x: w.get_pill_x(),
                y: w.get_pill_y(),
                w: w.get_pill_w(),
                h: w.get_pill_h(),
            },
            (size.width, size.height),
            [0, 1, 2].map(|i| sides[i].len().min(quick::PER_SIDE)),
            x,
            y,
        )
    }

    pub fn tab(&self) -> music::Tab {
        music::Tab::from_index(self.window.get_tab())
    }

    pub fn on_section_chosen(&self, f: impl Fn(&str) + 'static) {
        self.window.on_section_chosen(move |tab| {
            if let Some(section) = quick::section_key(tab) {
                f(section);
            }
        });
    }

    pub fn restore_section(&self, section: &str) {
        if let Some((_, _, _, tab)) = quick::action(section)
            && *tab != self.window.get_tab()
            && self.explore_shown.borrow().contains(tab)
        {
            self.window.set_tab(*tab);
        }
    }

    pub fn set_tab(&self, tab: music::Tab) {
        self.window.set_tab(tab.index());
    }

    /// A row's action: paste, copy, pin, delete, open or drag, by its
    /// place in the list on show.
    pub fn on_clip(&self, f: impl Fn(ClipEvent) + 'static) {
        let f = Rc::new(f);
        let at = |index: i32| usize::try_from(index).unwrap_or(0);
        let g = f.clone();
        self.window
            .on_clip_paste(move |i| g(ClipEvent::Paste(at(i))));
        let g = f.clone();
        self.window.on_clip_copy(move |i| g(ClipEvent::Copy(at(i))));
        let g = f.clone();
        self.window.on_clip_pin(move |i| g(ClipEvent::Pin(at(i))));
        let g = f.clone();
        self.window
            .on_clip_delete(move |i| g(ClipEvent::Delete(at(i))));
        let g = f.clone();
        self.window.on_clip_open(move |i| g(ClipEvent::Open(at(i))));
        let g = f.clone();
        self.window.on_clip_drag(move |i| g(ClipEvent::Drag(at(i))));
        let g = f.clone();
        self.window.on_clip_search(move |_| g(ClipEvent::Filter));
        let g = f.clone();
        self.window.on_clip_filter(move |_| g(ClipEvent::Filter));
        let g = f.clone();
        self.window.on_clip_clear(move || g(ClipEvent::Clear));
        self.window.on_clip_done(move || f(ClipEvent::Done));
    }

    pub fn on_media(&self, f: impl Fn(MediaButton) + 'static) {
        self.window.on_media(move |button| {
            f(match button {
                0 => MediaButton::Previous,
                2 => MediaButton::Next,
                3 => MediaButton::Shuffle,
                4 => MediaButton::Repeat,
                5 => MediaButton::Mute,
                6 => MediaButton::NextApp,
                _ => MediaButton::PlayPause,
            })
        });
    }

    /// The lyrics' state and lines; `current` is the timed line being sung.
    pub fn set_lyrics(&self, state: LyricsState, lines: &[String], current: Option<usize>) {
        let lines: Vec<slint::SharedString> = lines.iter().map(|l| l.as_str().into()).collect();
        self.window.set_lyrics(crate::LyricsData {
            state: match state {
                LyricsState::AskFirst => 0,
                LyricsState::Looking => 1,
                LyricsState::Timed => 2,
                LyricsState::Plain => 3,
                LyricsState::Instrumental => 4,
                LyricsState::NoneFound => 5,
                LyricsState::Failed => 6,
                LyricsState::Unsearchable => 7,
            },
            lines: Rc::new(VecModel::from(lines)).into(),
            current: current.map_or(-1, |i| i32::try_from(i).unwrap_or(i32::MAX)),
        });
    }

    /// Move the highlight without sending the lines again.
    pub fn set_lyrics_line(&self, current: Option<usize>) {
        let mut lyrics = self.window.get_lyrics();
        lyrics.current = current.map_or(-1, |i| i32::try_from(i).unwrap_or(i32::MAX));
        self.window.set_lyrics(lyrics);
    }

    /// The lyrics are open under the player.
    pub fn lyrics_open(&self) -> bool {
        self.window.get_lyrics_open()
    }

    pub fn set_lyrics_open(&self, open: bool) {
        self.window.set_lyrics_open(open);
    }

    /// Offer the lyrics button; without it the lyrics close.
    pub fn set_lyrics_on(&self, on: bool) {
        self.window.set_lyrics_on(on);
        if !on {
            self.window.set_lyrics_open(false);
        }
    }

    /// The user allowed looking lyrics up online.
    pub fn on_lyrics_allow(&self, f: impl Fn() + 'static) {
        self.window.on_lyrics_allow(f);
    }

    pub fn on_lyrics_retry(&self, f: impl Fn() + 'static) {
        self.window.on_lyrics_retry(f);
    }

    /// Open or close the list of sound outputs over the music card.
    pub fn set_outputs_open(&self, open: bool) {
        self.window.set_outputs_open(open);
    }

    /// Play to the output with this id, as the list showed it.
    pub fn on_output(&self, f: impl Fn(String) + 'static) {
        self.window.on_output(move |id| f(id.to_string()));
    }

    /// The system volume to set, 0..1.
    pub fn on_volume(&self, f: impl Fn(f32) + 'static) {
        self.window.on_volume(move |level| f(level.clamp(0.0, 1.0)));
    }

    /// A tile in Explore was dragged onto another's place: both tabs.
    pub fn on_explore_moved(&self, f: impl Fn(i32, i32) + 'static) {
        self.window.on_explore_moved(f);
    }

    /// Mouse wheel notches over the volume, up positive.
    pub fn on_volume_wheel(&self, f: impl Fn(i32) + 'static) {
        self.window.on_volume_wheel(f);
    }

    /// How far into the track to jump, 0..1.
    pub fn on_seek(&self, f: impl Fn(f32) + 'static) {
        self.window
            .on_seek(move |fraction| f(fraction.clamp(0.0, 1.0)));
    }

    #[cfg(test)]
    fn component(&self) -> &crate::Island {
        &self.window
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point given against the old 600-wide window, where the pill sat at
    /// 300: the window is wider now, with the pill still centred.
    fn pos(x: f32, y: f32) -> slint::LogicalPosition {
        slint::LogicalPosition::new(x + (goo::WIDTH - 600.0) / 2.0, y)
    }
    use std::cell::{Cell, RefCell};

    fn item(id: u64, path: &str) -> Item {
        Item {
            id,
            path: PathBuf::from(path),
            added: 0,
        }
    }

    #[test]
    fn tiles_name_files_and_spot_images() {
        let views = tiles(&[
            item(3, r"D:\Work\Shot 1.PNG"),
            item(2, r"D:\Work\report.pdf"),
            item(1, r"D:\Work\Makefile"),
        ]);
        assert_eq!(views[0].name, "Shot 1.PNG");
        assert_eq!(views[0].ext, "PNG");
        assert_eq!(views[0].image, Some(PathBuf::from(r"D:\Work\Shot 1.PNG")));
        assert_eq!(
            (views[1].ext.as_str(), views[1].image.is_none()),
            ("PDF", true)
        );
        assert_eq!((views[2].id, views[2].ext.as_str()), (1, "FILE"));
    }

    #[test]
    fn an_empty_shelf_opens_shorter() {
        assert!(open_height(0) < open_height(1));
        assert_eq!(open_height(1), open_height(30));
    }

    #[test]
    fn the_window_follows_the_shape_and_maps_clicks_to_items() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::open(150.0));
        shape.snap();
        ui.set_frame(&shape);
        let island = ui.component();
        assert_eq!(island.get_pill_w(), 520.0);
        assert_eq!(island.get_pill_h(), 150.0);
        assert!((island.get_content() - 1.0).abs() < 1e-3);

        let views = tiles(&[item(7, r"C:\a.txt"), item(5, r"C:\b.txt")]);
        let thumbs = Cell::new(0);
        ui.set_tiles(&views, |_| {
            thumbs.set(thumbs.get() + 1);
            None
        });
        assert_eq!(thumbs.get(), 0, "only images ask for thumbnails");
        assert_eq!(island.get_count(), 2);

        let removed = Rc::new(Cell::new(0));
        let seen = removed.clone();
        ui.on_remove(move |id| seen.set(id));
        island.invoke_remove(5);
        assert_eq!(removed.get(), 5);

        let dragged = Rc::new(Cell::new(Some(0)));
        let seen = dragged.clone();
        ui.on_drag_out(move |id| seen.set(id));
        island.invoke_drag_out(-1);
        assert_eq!(dragged.get(), None);
        island.invoke_drag_out(7);
        assert_eq!(dragged.get(), Some(7));
    }

    #[test]
    fn the_remove_button_stays_under_the_pointer_and_removes_that_file() {
        use slint::platform::{PointerEventButton, WindowEvent};
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::open(152.0));
        shape.snap();
        ui.set_frame(&shape);
        ui.set_tiles(&tiles(&[item(7, "a.txt"), item(5, "b.txt")]), |_| None);
        let removed = Rc::new(Cell::new(0));
        let seen = removed.clone();
        ui.on_remove(move |id| seen.set(id));

        // First tile: panel at (40, 6), shelf row at +12/+46, x button at the
        // tile's top right corner.
        let window = ui.window();
        let at = |x: f32, y: f32| pos(x, y);
        window.dispatch_event(WindowEvent::PointerMoved {
            position: at(90.0, 100.0),
        });
        window.dispatch_event(WindowEvent::PointerMoved {
            position: at(116.0, 64.0),
        });
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at(116.0, 64.0),
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at(116.0, 64.0),
            button,
        });
        assert_eq!(removed.get(), 7);
    }

    #[test]
    fn clear_clears_on_a_click() {
        use slint::platform::{PointerEventButton, WindowEvent};
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::open(152.0));
        shape.snap();
        ui.set_frame(&shape);
        ui.set_tiles(&tiles(&[item(7, "a.txt")]), |_| None);
        let cleared = Rc::new(Cell::new(false));
        let seen = cleared.clone();
        ui.on_clear(move || seen.set(true));
        let window = ui.window();
        // The header row ends 20px inside the panel's right edge (40 + 520).
        let at = pos(530.0, 33.0);
        let button = PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerMoved { position: at });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at,
            button,
        });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at,
            button,
        });
        assert!(cleared.get());
    }

    fn open_panel() -> IslandUi {
        open_panel_at(152.0)
    }

    #[test]
    fn mixer_faders_set_levels_and_mute_by_key() {
        let ui = open_panel_at(music::panel_height(music::Tab::Mixer, 0, 0));
        ui.set_mixer_on(true);
        ui.set_tab(music::Tab::Mixer);
        let channel = |key: &str| ChannelView {
            key: key.into(),
            name: key.into(),
            level: Some(1.0),
            muted: false,
            peak: 0.0,
            playing: true,
        };
        ui.set_mixer(&channel(""), &channel("mic"), &[channel("spotify")]);
        let levels = Rc::new(RefCell::new(Vec::new()));
        let seen = levels.clone();
        ui.on_mixer_level(move |key, level| seen.borrow_mut().push((key, level)));
        let muted = Rc::new(RefCell::new(Vec::new()));
        let seen = muted.clone();
        ui.on_mixer_mute(move |key| seen.borrow_mut().push(key));
        // The first app's fader: its column starts 164 px into the card at
        // (60, 58); the track runs from y = 80 to 162, so its middle is half.
        click(&ui, 260.0, 121.0);
        let (key, level) = levels.borrow()[0].clone();
        assert_eq!(key, "spotify");
        assert!((level - 0.5).abs() < 0.05, "{level}");
        // Its mute button sits under the level; the mic's is the second column.
        click(&ui, 260.0, 195.0);
        click(&ui, 172.0, 195.0);
        assert_eq!(*muted.borrow(), ["spotify", "mic"]);
        // A new reading mid-drag leaves the fader under the pointer alone.
        {
            use slint::platform::{PointerEventButton, WindowEvent};
            let button = PointerEventButton::Left;
            let at = |y: f32| pos(260.0, y);
            let window = ui.window();
            levels.borrow_mut().clear();
            window.dispatch_event(WindowEvent::PointerMoved {
                position: at(121.0),
            });
            window.dispatch_event(WindowEvent::PointerPressed {
                position: at(121.0),
                button,
            });
            let mut louder = channel("spotify");
            louder.peak = 0.8;
            ui.set_mixer(&channel(""), &channel("mic"), &[louder]);
            window.dispatch_event(WindowEvent::PointerMoved { position: at(90.0) });
            window.dispatch_event(WindowEvent::PointerReleased {
                position: at(90.0),
                button,
            });
            let last = levels.borrow().last().cloned().expect("drag seen");
            assert!(last.1 > 0.8, "{last:?}");
        }
        // Without the feature the tab goes back to Music.
        ui.set_mixer_on(false);
        assert_eq!(ui.tab(), music::Tab::Music);
    }

    #[test]
    fn the_disk_card_opens_every_drive_and_comes_back() {
        let ui = open_panel_at(music::panel_height(music::Tab::System, 0, 0));
        ui.set_system_on(true);
        ui.set_tab(music::Tab::System);
        let mut history = system::History::default();
        history.push(0.1);
        history.push(0.2);
        let drive = |root: &str| system::DriveInput {
            root: root.into(),
            label: String::new(),
            free: 1 << 30,
            total: 4 << 30,
            system: root == "C:",
            removable: false,
        };
        let input = system::SystemInput {
            cpu: Some((0.1, history.clone())),
            gpu: Some((0.1, history.clone())),
            memory: Some((1 << 30, 4 << 30, history.clone())),
            network: Some((0, 0, history.clone(), history.clone())),
            disk: Some((1 << 30, 4 << 30, None, history)),
            drives: vec![drive("C:"), drive("D:")],
            ..system::SystemInput::default()
        };
        ui.set_cards(&system::cards(&input));
        // The Disk card is the second of the second row of 152 by 74 cards,
        // 164 and 84 apart from (60, 52).
        click(&ui, 300.0, 175.0);
        assert_eq!(ui.system_detail(), Some(system::Detail::Drives));
        // The Processor card opens nothing.
        ui.set_system_detail(None);
        click(&ui, 136.0, 89.0);
        assert_eq!(ui.system_detail(), None);
        click(&ui, 300.0, 175.0);
        // "‹ Drives" goes back.
        click(&ui, 80.0, 62.0);
        assert_eq!(ui.system_detail(), None);
    }

    fn open_panel_at(height: f32) -> IslandUi {
        i_slint_backend_testing::init_no_event_loop();
        let ui = IslandUi::new().expect("island");
        let mut shape = Goo::new(goo::Pose::open(height));
        shape.snap();
        ui.set_frame(&shape);
        ui
    }

    fn click(ui: &IslandUi, x: f32, y: f32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = pos(x, y);
        let button = PointerEventButton::Left;
        let window = ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
    }

    #[test]
    fn screen_time_switches_between_week_and_day_and_resets_at_midnight() {
        let ui = open_panel_at(music::panel_height(music::Tab::ScreenTime, 0, 0));
        ui.set_usage_on(true);
        ui.set_tab(music::Tab::ScreenTime);
        let log = zeta_usage::Log::default();
        ui.set_usage(&log, 100);
        ui.window.invoke_usage_viewed(1);
        assert_eq!(ui.window.get_usage_title(), "Last 7 days");
        ui.window.invoke_usage_pick(5);
        assert_eq!(ui.window.get_usage_title(), "Yesterday");
        ui.set_usage(&log, 100);
        assert_eq!(ui.window.get_usage_title(), "Yesterday");
        ui.window.invoke_usage_pick(5);
        assert_eq!(ui.window.get_usage_title(), "Last 7 days");
        ui.window.invoke_usage_pick(4);
        ui.set_usage(&log, 101);
        assert_eq!(ui.window.get_usage_title(), "Last 7 days");
        ui.window.invoke_usage_viewed(0);
        assert_eq!(ui.window.get_usage_title(), "Today");
    }

    #[test]
    fn the_clipboard_tab_pastes_an_entry() {
        let ui = open_panel_at(music::panel_height(music::Tab::Clipboard, 0, 2));
        let clip = |label: &str, kind| ClipView {
            kind,
            label: label.into(),
            detail: "Just now".into(),
            pinned: false,
            thumb: None,
        };
        ui.set_clips(
            &[
                clip("hello", ClipKind::Text),
                clip("github.com", ClipKind::Link),
            ],
            true,
        );
        let seen = Rc::new(RefCell::new(Vec::new()));
        let log = seen.clone();
        ui.on_clip(move |event| log.borrow_mut().push(event));
        assert_eq!(ui.tab(), music::Tab::Shelf);
        // Header chips: Shelf, Clipboard, Music from x = 60, 64 wide, 4 apart.
        click(&ui, 160.0, 33.0);
        assert_eq!(ui.tab(), music::Tab::Clipboard);
        click(&ui, 200.0, 108.0);
        assert_eq!(*seen.borrow(), vec![ClipEvent::Paste(0)]);
    }

    #[test]
    fn a_grid_choice_survives_a_temporary_shelf_but_respects_hidden_sections() {
        let ui = open_panel_at(quick::explore_height(2));
        ui.set_system_on(true);
        ui.set_sections(&[0, 5]);
        ui.set_menu_grid(true);
        let choice = Rc::new(RefCell::new(String::new()));
        let selected = choice.clone();
        ui.on_section_chosen(move |key| *selected.borrow_mut() = key.to_owned());
        ui.set_tab(music::Tab::Explore);
        click(&ui, 200.0, 90.0);
        assert_eq!(ui.tab(), music::Tab::System);
        ui.set_tab(music::Tab::Shelf);
        assert_eq!(choice.borrow().as_str(), "system");
        ui.restore_section(&choice.borrow());
        assert_eq!(ui.tab(), music::Tab::System);
        ui.set_sections(&[0]);
        ui.restore_section("system");
        ui.restore_section("explore");
        ui.restore_section("unknown");
        assert_eq!(ui.tab(), music::Tab::Shelf);
    }

    #[test]
    fn the_music_tab_plays_and_pauses() {
        let ui = open_panel_at(music::panel_height(music::Tab::Music, 0, 0));
        ui.set_music(Some(&MusicView {
            title: "Song".into(),
            artist: "Band".into(),
            app: "Spotify".into(),
            playing: true,
            can_previous: true,
            can_next: true,
            can_seek: true,
            shuffle: Some(false),
            repeat: Some(Repeat::One),
            volume: Some(0.5),
            muted: false,
            switchable: true,
            outputs: vec![
                OutputView {
                    id: "spk".into(),
                    name: "Speakers".into(),
                    current: true,
                    headphones: false,
                },
                OutputView {
                    id: "hp".into(),
                    name: "Headphones".into(),
                    current: false,
                    headphones: true,
                },
            ],
            position_ms: 30_000,
            duration_ms: 120_000,
            art: None,
        }));
        let component = ui.component();
        assert!((component.get_music().progress - 0.25).abs() < 1e-6);
        assert_eq!(component.get_music().elapsed, "0:30");
        assert_eq!(component.get_music().total, "2:00");
        let pressed = Rc::new(Cell::new(None));
        let seen = pressed.clone();
        ui.on_media(move |button| seen.set(Some(button)));
        ui.set_tab(music::Tab::Music);
        click(&ui, 484.0, 90.0);
        assert_eq!(pressed.get(), Some(MediaButton::PlayPause));
        click(&ui, 524.0, 90.0);
        assert_eq!(pressed.get(), Some(MediaButton::Next));
        let sought = Rc::new(Cell::new(-1.0));
        let seen = sought.clone();
        ui.on_seek(move |fraction| seen.set(fraction));
        // The bar runs from x = 104, 392 wide, at y = 142.
        click(&ui, 300.0, 142.0);
        assert!((sought.get() - 0.5).abs() < 0.01, "got {}", sought.get());
        assert_eq!(component.get_music().shuffle, 0);
        assert_eq!(component.get_music().repeat, 2);
        // The switches sit under the cover: shuffle at x = 60, repeat at 92.
        click(&ui, 74.0, 172.0);
        assert_eq!(pressed.get(), Some(MediaButton::Shuffle));
        click(&ui, 106.0, 172.0);
        assert_eq!(pressed.get(), Some(MediaButton::Repeat));
        // Volume: 160 wide, left of the output button, so from x = 346;
        // mute first, then a bar from 382, 118 wide.
        click(&ui, 360.0, 172.0);
        assert_eq!(pressed.get(), Some(MediaButton::Mute));
        let level = Rc::new(Cell::new(-1.0));
        let seen = level.clone();
        ui.on_volume(move |v| seen.set(v));
        click(&ui, 382.0 + 118.0 * 0.75, 172.0);
        assert!((level.get() - 0.75).abs() < 0.01, "got {}", level.get());
        // The app switch follows shuffle, repeat and lyrics, from x = 156.
        click(&ui, 185.0, 172.0);
        assert_eq!(pressed.get(), Some(MediaButton::NextApp));
        // The output button at the far right opens the list over the card;
        // its second row is the headphones.
        let chosen = Rc::new(RefCell::new(None));
        let seen = chosen.clone();
        ui.on_output(move |id| *seen.borrow_mut() = Some(id));
        click(&ui, 526.0, 174.0);
        assert!(component.get_outputs_open());
        click(&ui, 200.0, 117.0);
        assert_eq!(chosen.borrow().as_deref(), Some("hp"));
        assert!(!component.get_outputs_open());
        // Lyrics: the third switch, at x = 124; the first time it asks.
        click(&ui, 138.0, 172.0);
        assert!(ui.lyrics_open());
        ui.set_lyrics(LyricsState::AskFirst, &[], None);
        let allowed = Rc::new(Cell::new(false));
        let seen = allowed.clone();
        ui.on_lyrics_allow(move || seen.set(true));
        // "Allow" leads the two buttons at the right of the lyrics, y = 116..142.
        click(&ui, 400.0, 129.0);
        assert!(allowed.get());
        ui.set_music(None);
        assert!(!component.get_music_on());
    }

    fn idle_timer() -> TimerView {
        TimerView {
            state: TimerState::Idle,
            mode: TimerMode::Timer,
            minutes: 10,
            label: "Timer".into(),
            clock: "10:00".into(),
            progress: 0.0,
            next_label: "Done".into(),
        }
    }

    #[test]
    fn the_timer_tab_shows_only_when_installed_and_starts() {
        let ui = open_panel_at(music::panel_height(music::Tab::Timer, 0, 0));
        // Without the timer there is no fourth chip at x = 264..328.
        click(&ui, 296.0, 33.0);
        assert_eq!(ui.tab(), music::Tab::Shelf);
        ui.set_timer(Some(&idle_timer()));
        click(&ui, 296.0, 33.0);
        assert_eq!(ui.tab(), music::Tab::Timer);
        let did = Rc::new(Cell::new(None));
        let seen = did.clone();
        ui.on_timer_action(move |action| seen.set(Some(action)));
        let mode = Rc::new(Cell::new(None));
        let seen = mode.clone();
        ui.on_timer_mode(move |m| seen.set(Some(m)));
        // Start is the round button at the card's right: x 496..540, y 90..134.
        click(&ui, 518.0, 112.0);
        assert_eq!(did.get(), Some(TimerAction::Start));
        // Mode chips from x = 60: Timer, Focus (124..184), Stopwatch.
        click(&ui, 154.0, 71.0);
        assert_eq!(mode.get(), Some(TimerMode::Focus));
        ui.set_timer(None);
        assert_eq!(
            ui.tab(),
            music::Tab::Shelf,
            "an uninstalled timer leaves its tab"
        );
    }

    #[test]
    fn scrolling_the_ruler_changes_the_minutes() {
        use slint::platform::WindowEvent;
        let ui = open_panel_at(music::panel_height(music::Tab::Timer, 0, 0));
        ui.set_timer(Some(&idle_timer()));
        ui.set_tab(music::Tab::Timer);
        let minutes = Rc::new(Cell::new(0));
        let seen = minutes.clone();
        ui.on_timer_minutes(move |m| seen.set(m));
        // The ruler spans the card at y = 138..178.
        let position = pos(300.0, 158.0);
        let window = ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerScrolled {
            position,
            delta_x: 0.0,
            delta_y: 40.0,
        });
        assert_eq!(minutes.get(), 11);
    }

    #[test]
    fn the_shaken_shelf_has_no_tabs_to_switch_to() {
        let ui = open_panel();
        ui.set_tabs_shown(false);
        click(&ui, 160.0, 33.0);
        assert_eq!(ui.tab(), music::Tab::Shelf);
    }
}
