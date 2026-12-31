// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the island: the liquid shelf at the top of the screen, and the same
//! shelf shaken open at the cursor. Pure decisions live in `zeta_ui::island`;
//! this file feeds them the pointer, the monitor and the shelf.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use zeta_core::Feature;
use zeta_shelf::Item;
use zeta_ui::flyout::Rect;
use zeta_ui::island::Repeat as RepeatView;
use zeta_ui::island::beat::BARS;
use zeta_ui::island::calendar as cal;
use zeta_ui::island::editor::{self, EditorView};
use zeta_ui::island::gesture::{Gesture, Wheel};
use zeta_ui::island::glance;
use zeta_ui::island::goo::{self, Goo, Pose};
use zeta_ui::island::motion::{
    DRAG_START, Shake, anchored_origin, is_fullscreen, nearest_anchor, popup_origin,
};
use zeta_ui::island::music::{self, Tab, panel_height};
use zeta_ui::island::presence::{PopupLife, Presence};
use zeta_ui::island::workspace::{self as workspace_grid, Item as Tile, NoteTileView};
use zeta_ui::island::{CalEvent, CalendarShown, EditorEvent, NoteChange, TodayEvent};
use zeta_ui::island::{
    ChannelView, ClipEvent, ClipKind, ClipView, IslandUi, LyricsState, MediaButton, MusicView,
    OutputView, TimerAction, TimerMode, TimerState, TimerView, tiles,
};
use zeta_ui::slint::winit_030::WinitWindowAccessor;
use zeta_ui::slint::{self, Image};
use zeta_win::RECT;
use zeta_win::drop::{self, DropEvent, Dropped};
use zeta_win::fluent;
use zeta_win::island as os;
use zeta_win::media::{Command, Media, NowPlaying, Repeat};
use zeta_win::volume;
use zeta_workspace::calendar::Occurrence;
use zeta_workspace::clock::Date;
use zeta_workspace::markdown::{self, Line, Mark};
use zeta_workspace::notes::Template;

use crate::downloads::Watcher;
use crate::lyrics::{Found, LyricsService};
use crate::mixer::{Change, Mixer};
use crate::monitor;
use zeta_lyrics::{Lyrics, Track};
use zeta_ui::island::downloads::{self, DownloadInput, SavedInput};
use zeta_ui::island::system::{self, BatteryInput, DriveInput, GpuInput, SystemInput};
use zeta_ui::island::today;

use crate::runtime::Runtime;

/// Read by the window-attributes hook: windows created while this is set
/// never activate when shown.
pub static CREATING_OVERLAY: AtomicBool = AtomicBool::new(false);

const IDLE: Duration = Duration::from_millis(33);
const BUSY: Duration = Duration::from_millis(8);
/// How often the foreground window is checked for monitor and fullscreen.
const PROBE: Duration = Duration::from_millis(400);
/// How often shelf files are checked for having been moved or deleted.
const PRUNE: Duration = Duration::from_secs(10);
/// Image files larger than this get a badge instead of a thumbnail.
const THUMB_LIMIT: u64 = 20 * 1024 * 1024;
/// How often the Music tab's clock moves on.
const MUSIC_TICK: Duration = Duration::from_millis(500);
/// How often the output's meter is opened afresh, as the default output
/// may have changed.
const METER_REOPEN: Duration = Duration::from_secs(3);
/// How long the closed pill says what a scroll on it did.
const NOTE_SHOWN: Duration = Duration::from_millis(1200);

/// Move the default output's volume by wheel steps; the new level.
fn nudge_volume(steps: i32) -> Option<f32> {
    let output = volume::Output::open().ok()?;
    let level = volume::wheel(output.level().ok()?.volume, steps as f32);
    output.set_volume(level).ok()?;
    Some(level)
}
/// After a jump, the timeline trusts where it was sent this long, while the
/// app catches up with its own report.
const SEEK_HOLD: Duration = Duration::from_millis(2000);
/// Wheel notches this close together build on each other, not on a reading
/// that has not caught up yet.
const WHEEL_HOLD: Duration = Duration::from_millis(600);
/// A timer that ran out longer ago than this (Zeta was closed) finishes
/// without ringing.
const RING_LATE: u64 = 60_000;
const LYRICS_LEAD_MS: u64 = 200;
const LYRICS_SETTLE: Duration = Duration::from_millis(400);
const LYRICS_KEPT: usize = 16;
/// How long a task that came due holds the resting pill.
const REMINDER_SHOWN: Duration = Duration::from_secs(60);
/// The morning glance stays this long on the resting pill.
const GLANCE_SHOWN: Duration = Duration::from_secs(5);
/// Pill glyphs: a bell, a forward arrow, a sun.
const BELL: &str = "\u{EA8F}";
const MOVE_ON: &str = "\u{E72A}";
const SUN: &str = "\u{E706}";
/// How long the island may wait for the keyboard after asking for it.
const TYPING_GRACE: Duration = Duration::from_millis(400);

/// What the windows' buttons reach besides the shelf: the media watcher and
/// the clipboard entries on show.
#[derive(Default)]
struct Extras {
    media: RefCell<Option<Media>>,
    clips: RefCell<Vec<crate::island_clips::Shown>>,
    /// The Clipboard tab's list needs making again now.
    clips_stale: Cell<bool>,
    /// A jump along the timeline, 0..1, waiting for the next beat.
    seek: Cell<Option<f32>>,
    /// The volume the wheel last asked for, and when.
    wheel: Cell<Option<(f32, Instant)>>,
    /// Scrolled on the closed island since the last beat: sideways, up.
    pill_wheel: Cell<(f32, f32)>,
    /// Look the lyrics up again after a failure.
    lyrics_retry: Cell<bool>,
    /// Started the first time the mixer is installed.
    mixer: RefCell<Option<Mixer>>,
    /// Runs while Island downloads is installed.
    downloads: RefCell<Option<Watcher>>,
    agents: RefCell<Option<crate::agents::Agents>>,
    /// The files on the Downloads tab, in row order.
    files: RefCell<Vec<PathBuf>>,
    /// A Today field holds the keyboard: since when, and the window that
    /// had it before, to hand it back.
    typing: Cell<Option<Instant>>,
    typed_from: Cell<Option<zeta_win::HWND>>,
    /// What the last delete took, while it can be undone.
    undo: RefCell<Option<(Undo, Instant)>>,
    /// Where each tile sat when last drawn, for drops.
    placed: RefCell<Vec<workspace_grid::Placed>>,
    /// Opens a Settings page by its key.
    settings: RefCell<Option<Opener>>,
    /// The note open in the editor, and its lines.
    editing: RefCell<Option<(u64, Vec<Line>)>>,
    /// The Today tile shows the day this many days from today.
    day: Cell<i64>,
    /// The Today tile's tab: 0 to do, 1 done.
    today_tab: Cell<u8>,
    /// What the Calendar shows.
    cal: RefCell<CalState>,
    /// Close the island on the next beat (capture saved or cancelled).
    close_island: Cell<bool>,
    /// The capture line opened over the Workspace already open: closing
    /// it goes back there instead of closing the island.
    capture_stays: Cell<bool>,
    /// The pin button holds the island open.
    pinned: Cell<bool>,
    /// Open the island on the Workspace on the next beat.
    open_island: Cell<bool>,
    /// What the resting pill's message is: 0 a task due, 1 the evening
    /// prompt, 2 the morning glance.
    pill: Cell<u8>,
    /// Drop the pill's message on the next beat.
    clear_pill: Cell<bool>,
    /// The days the evening prompt and the morning glance last showed.
    evening_day: Cell<Option<Date>>,
    glance_day: Cell<Option<Date>>,
    /// The day old notes were last cleared.
    expired_day: Cell<Option<Date>>,
    /// The search hits on show, in row order.
    hits: RefCell<Vec<zeta_workspace::search::Hit>>,
}

/// The Calendar's place: its mode, the month shown and the picked day.
struct CalState {
    /// 0 day, 1 month, 2 year.
    mode: i32,
    /// (year, month); `None` until first shown, then today's.
    month: Option<(i32, u32)>,
    picked: Option<Date>,
    /// The picked day's events, by row, for "Start notes".
    rows: Vec<Option<Occurrence>>,
    /// Moves on every change, so the island redraws.
    generation: u32,
}

impl Default for CalState {
    /// Month is where the Calendar starts.
    fn default() -> Self {
        Self {
            mode: 1,
            month: None,
            picked: None,
            rows: Vec::new(),
            generation: 0,
        }
    }
}

/// Opens a Settings page by its key.
type Opener = Box<dyn Fn(&str)>;

/// A delete that Undo puts back.
enum Undo {
    Note(u64),
    Task(zeta_workspace::tasks::Task),
}

/// How long Undo is offered after a delete.
const UNDO_SHOWN: Duration = Duration::from_secs(5);

pub struct IslandHost {
    inner: Rc<RefCell<Inner>>,
    timer: Rc<slint::Timer>,
}

struct Inner {
    runtime: Rc<RefCell<Runtime>>,
    top: Option<Surface>,
    popup: Option<Surface>,
    shake: Shake,
    epoch: Instant,
    was_down: bool,
    probed: Option<Instant>,
    pruned: Option<Instant>,
    thumbs: HashMap<PathBuf, Option<Image>>,
    extras: Rc<Extras>,
    /// Pictures fetched for drops, waiting to go on the shelf.
    fetched: Fetched,
    /// Page titles fetched for links dropped into the Drops note.
    titles: Titles,
    /// Bumped whenever the Clipboard tab's rows change, so each window catches up.
    clips_gen: u64,
    clip_views: Vec<ClipView>,
    clip_signature: crate::island_clips::Signature,
    clip_thumbs: crate::island_clips::Thumbs,
    /// What is playing, when it was sampled, its cover, and the watcher's
    /// change counter.
    music: Option<(NowPlaying, Instant)>,
    /// The output's loudness for the resting bars, and when it was last
    /// opened or tried: the default output can change under it.
    meter: Option<zeta_win::mixer::Meter>,
    meter_at: Option<Instant>,
    beat: zeta_ui::island::beat::Beat,
    beat_at: Option<Instant>,
    /// Scrolling on the closed island, and until when the pill says what
    /// it did.
    swipe: Wheel,
    note_until: Option<Instant>,
    art: Option<Image>,
    music_seen: u64,
    music_gen: u64,
    /// Where the last jump went, and when.
    sought: Option<(u64, Instant)>,
    /// Started the first time lyrics are wanted.
    lyrics: Option<LyricsService>,
    /// The song first seen playing, waited on briefly so a player that
    /// fills in its fields one at a time is asked about once.
    lyrics_seen: Option<(Song, Instant)>,
    /// The song asked about and its ticket.
    lyrics_asked: Option<(Song, u64)>,
    /// Recent answers, newest last; a failure lasts until Retry or the
    /// next song.
    lyrics_kept: Vec<(Song, Found)>,
}

/// Where a window is to go, and since when that has been waiting.
type Move = ((i32, i32), Instant);

/// Moving the closed island to another spot with the mouse.
enum Drag {
    /// Pressed on it; a drag once the pointer has travelled.
    Armed((i32, i32)),
    /// `head`: the blob's centre on screen, under the pointer.
    Carrying { head: (f32, f32) },
    /// Let go: gliding to its new spot.
    Settling {
        head: (f32, f32),
        vel: (f32, f32),
        target: (f32, f32),
        origin: (i32, i32),
        key: (RECT, i32, goo::Anchor),
        look: goo::Look,
        at: Instant,
    },
}

struct Surface {
    ui: Rc<IslandUi>,
    drag: Option<Drag>,
    goo: Goo,
    presence: Presence,
    file_over: Rc<Cell<bool>>,
    /// The open panel's drag bar was pressed.
    grip: Rc<Cell<bool>>,
    dropped: Rc<RefCell<Vec<Dropped>>>,
    /// Where the window goes with its next frame, and since when: moved
    /// just before that frame is shown, so the two land together.
    moving: Rc<Cell<Option<Move>>>,
    /// Our own drop target is in place (it replaces winit's).
    drop_ready: bool,
    shown_items: Option<Vec<Item>>,
    last_step: Instant,
    /// Overlay styles applied once the native window exists.
    styled: bool,
    guarded: Instant,
    hidden: bool,
    /// The monitor and window width it was centred for.
    placed: Option<(RECT, i32, goo::Anchor)>,
    created: bool,
    /// Popup only: when it goes away.
    life: PopupLife,
    dirty: bool,
    clips_gen: u64,
    music_gen: u64,
    music_at: Option<Instant>,
    /// What the Timer tab last showed: None until the first push.
    timer_shown: Option<Option<TimerView>>,
    /// The lyrics last sent to this window, and the line lit.
    lyrics_shown: Option<(Option<Song>, LyricsState)>,
    lyrics_line: Option<usize>,
    /// The mixer reading last sent to this window.
    mixer_shown: Option<u64>,
    /// The system reading last sent to this window.
    cards_shown: Option<u64>,
    /// The Downloads tab's state last sent to this window.
    files_shown: Option<u64>,
    agents_shown: Option<u64>,
    /// The Screen time log's version and the day last sent to this window.
    usage_shown: Option<(u64, i64)>,
    /// Something downloads, so the resting pill says so.
    fetching: bool,
    /// The Workspace and calendar generations and the minute the Today tab
    /// last showed.
    today_shown: Option<(u64, u64, i64)>,
    /// The look, carry-over, day, tab, view and calendar change last drawn.
    board_shown: Option<(bool, bool, i64, u8, i32, u32)>,
    /// A task that came due, shown on the resting pill until the island is
    /// opened or a while has passed.
    reminder: Option<(String, Instant)>,
}

impl IslandHost {
    /// Open a Settings page by its key; the island has no window of its own
    /// for that.
    pub fn on_settings(&self, f: impl Fn(&str) + 'static) {
        *self.inner.borrow().extras.settings.borrow_mut() = Some(Box::new(f));
    }

    /// The note shortcut: open the island on the Workspace with the last
    /// note expanded and ready to type; pressed again, put it away.
    pub fn open_note(&self) {
        let mut inner = self.inner.borrow_mut();
        let inner = &mut *inner;
        let t_ms = Instant::now().duration_since(inner.epoch).as_millis() as u64;
        let (extras, runtime) = (inner.extras.clone(), inner.runtime.clone());
        let Some(top) = inner.top.as_mut() else {
            return;
        };
        if !top.ui.today_on() {
            return;
        }
        let dir = runtime.borrow().data_root().to_path_buf();
        if extras.editing.borrow().is_some() && top.ui.has_focus() {
            top.ui.set_editor(None, 0, None);
            extras.editing.borrow_mut().take();
            give_keys_back(&extras);
            return;
        }
        let days = runtime.borrow().settings().workspace.clear_after_days;
        crate::workspace::with(&dir, |ws| {
            if ws.notes.expire(days, crate::workspace::now().unix) {
                ws.notes_changed();
            }
        });
        top.ui.set_tab(Tab::Workspace);
        top.ui.set_workspace_view(0);
        top.ui.set_editor_still(true);
        open_editor(&top.ui, &dir, &extras, None);
        top.presence.open_now(t_ms);
        take_keys(&top.ui, &extras);
    }

    /// Capture from anywhere: open the island on one add line; the hotkey
    /// again cancels.
    pub fn capture(&self) {
        let mut inner = self.inner.borrow_mut();
        let inner = &mut *inner;
        let t_ms = Instant::now().duration_since(inner.epoch).as_millis() as u64;
        let extras = inner.extras.clone();
        let Some(top) = inner.top.as_mut() else {
            return;
        };
        if !top.ui.today_on() {
            return;
        }
        if top.ui.capture_on() && top.ui.has_focus() {
            top.ui.set_capture(false);
            give_keys_back(&extras);
            top.presence.close_now();
            return;
        }
        let stays = top.presence.is_open() && top.ui.tab() == Tab::Workspace;
        extras.capture_stays.set(stays);
        top.ui.set_tab(Tab::Workspace);
        top.ui.set_capture(false);
        top.ui.set_capture(true);
        top.presence.open_now(t_ms);
        take_keys(&top.ui, &extras);
    }

    pub fn new(runtime: Rc<RefCell<Runtime>>) -> Self {
        let inner = Rc::new(RefCell::new(Inner {
            runtime,
            top: None,
            popup: None,
            shake: Shake::default(),
            epoch: Instant::now(),
            was_down: false,
            probed: None,
            pruned: None,
            thumbs: HashMap::new(),
            extras: Rc::new(Extras::default()),
            clips_gen: 1,
            clip_views: Vec::new(),
            clip_signature: Vec::new(),
            clip_thumbs: HashMap::new(),
            music: None,
            meter: None,
            meter_at: None,
            beat: Default::default(),
            beat_at: None,
            swipe: Wheel::default(),
            note_until: None,
            art: None,
            music_seen: 0,
            music_gen: 1,
            sought: None,
            fetched: Fetched::default(),
            titles: Titles::default(),
            lyrics: None,
            lyrics_seen: None,
            lyrics_asked: None,
            lyrics_kept: Vec::new(),
        }));
        let timer = Rc::new(slint::Timer::default());
        let host = Self { inner, timer };
        host.sync();
        host
    }

    /// Match the windows and the timer to the settings. Cheap; call it on
    /// every settings change and on the periodic tick.
    pub fn sync(&self) {
        let (wants_top, wants_any) = {
            let inner = self.inner.borrow();
            let runtime = inner.runtime.borrow();
            let settings = runtime.settings();
            let top = settings.is_installed(Feature::Notch) && settings.island.enabled;
            let shake = settings.is_installed(Feature::Shelf) && settings.island.shake;
            (top, top || shake)
        };
        {
            let mut inner = self.inner.borrow_mut();
            match (wants_top, inner.top.is_some()) {
                (true, false) => inner.top = Surface::create(&inner.runtime, &inner.extras, false),
                (false, true) => {
                    if let Some(top) = inner.top.take() {
                        let _ = top.ui.window().hide();
                    }
                }
                _ => {}
            }
            let watching = inner.extras.media.borrow().is_some();
            match (wants_top, watching) {
                (true, false) => {
                    // A new watcher counts its changes from zero again.
                    inner.music_seen = 0;
                    *inner.extras.media.borrow_mut() = Some(Media::start());
                }
                (false, true) => {
                    inner.music_seen = 0;
                    *inner.extras.media.borrow_mut() = None;
                    inner.music = None;
                    inner.music_gen += 1;
                }
                _ => {}
            }
            if !wants_any && let Some(popup) = inner.popup.take() {
                let _ = popup.ui.window().hide();
            }
        }
        match (wants_any, self.timer.running()) {
            (true, false) => {
                let (inner, timer) = (Rc::downgrade(&self.inner), Rc::downgrade(&self.timer));
                self.timer.start(slint::TimerMode::Repeated, IDLE, move || {
                    tick(&inner, &timer)
                });
            }
            (false, true) => self.timer.stop(),
            _ => {}
        }
    }
}

impl Surface {
    fn create(runtime: &Rc<RefCell<Runtime>>, extras: &Rc<Extras>, popup: bool) -> Option<Surface> {
        CREATING_OVERLAY.store(true, Ordering::Relaxed);
        let ui = IslandUi::new();
        CREATING_OVERLAY.store(false, Ordering::Relaxed);
        let ui = match ui {
            Ok(ui) => Rc::new(ui),
            Err(err) => {
                elog!("island failed: {err}");
                return None;
            }
        };
        let file_over = Rc::new(Cell::new(false));
        let grip = Rc::new(Cell::new(false));
        ui.on_grip({
            let grip = grip.clone();
            move || grip.set(true)
        });
        let dropped = Rc::new(RefCell::new(Vec::new()));
        let moving: Rc<Cell<Option<Move>>> = Rc::new(Cell::new(None));
        let notified = ui.window().set_rendering_notifier({
            let (weak, moving) = (Rc::downgrade(&ui), moving.clone());
            move |state, _| {
                if matches!(state, slint::RenderingState::AfterRendering)
                    && let Some(((x, y), _)) = moving.take()
                    && let Some(hwnd) = weak.upgrade().and_then(|ui| hwnd_of(ui.window()))
                {
                    os::move_now(hwnd, x, y);
                }
            }
        });
        if let Err(err) = notified {
            elog!("island: frame notifier: {err}");
        }
        ui.set_usage_icons(usage_icon);
        wire(&ui, runtime, extras);
        if !popup {
            let runtime = runtime.clone();
            ui.on_section_chosen(move |key| runtime.borrow_mut().remember_section(key));
        }
        let first = if popup {
            Pose::open(zeta_ui::island::open_height(1))
        } else {
            Pose::Rest { wide: false }
        };
        let mut goo = Goo::new(first);
        goo.snap();
        let now = Instant::now();
        Some(Surface {
            ui,
            goo,
            presence: Presence::default(),
            file_over,
            dropped,
            moving,
            drop_ready: false,
            shown_items: None,
            last_step: now,
            styled: false,
            guarded: now,
            hidden: true,
            placed: None,
            drag: None,
            grip,
            created: false,
            life: PopupLife::default(),
            clips_gen: 0,
            music_gen: 0,
            music_at: None,
            timer_shown: None,
            lyrics_shown: None,
            lyrics_line: None,
            mixer_shown: None,
            cards_shown: None,
            files_shown: None,
            agents_shown: None,
            usage_shown: None,
            fetching: false,
            today_shown: None,
            board_shown: None,
            reminder: None,
            dirty: true,
        })
    }

    fn size_px(&self) -> (i32, i32) {
        let scale = self.ui.window().scale_factor();
        (
            (goo::WIDTH * scale).round() as i32,
            (goo::HEIGHT * scale).round() as i32,
        )
    }

    fn carrying(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag::Carrying { .. } | Drag::Settling { .. })
        )
    }

    /// One beat of dragging the closed island; true while it is carried.
    /// Let go, it glides to the nearest spot, which becomes the setting.
    fn carry(
        &mut self,
        cursor: (i32, i32),
        down: bool,
        pressed: bool,
        inside: bool,
        runtime: &Rc<RefCell<Runtime>>,
    ) -> bool {
        let scale = self.ui.window().scale_factor();
        let size = self.size_px();
        self.settle_move();
        // The window stays whole on the screen under the pointer, and the
        // blob moves inside it.
        let move_to = |s: &mut Self, head: (f32, f32)| {
            let window = s.ui.window();
            let mut want = (
                head.0.round() as i32 - size.0 / 2,
                head.1.round() as i32 - size.1 / 2,
            );
            if let Some(monitor) = os::monitor_at(head.0 as i32, head.1 as i32) {
                let full = monitor.full;
                want.0 = want.0.min(full.right - size.0).max(full.left);
                want.1 = want.1.min(full.bottom - size.1).max(full.top);
            }
            // A move still waiting for its frame is where the window is,
            // as far as the water is concerned.
            let was = match s.moving.get() {
                Some((at, _)) => slint::PhysicalPosition::new(at.0, at.1),
                None => window.position(),
            };
            // The window stays put while the water is well inside it.
            let (lx, ly) = (
                (head.0 - was.x as f32) / scale,
                (head.1 - was.y as f32) / scale,
            );
            const ROOM: f32 = 96.0;
            let roomy =
                (ROOM..goo::WIDTH - ROOM).contains(&lx) && (ROOM..goo::HEIGHT - ROOM).contains(&ly);
            if roomy {
                want = (was.x, was.y);
            }
            if (was.x, was.y) != want {
                s.move_with_frame(want);
            }
            s.goo.carry_to(
                (head.0 - want.0 as f32) / scale,
                (head.1 - want.1 as f32) / scale,
                (
                    (want.0 - was.x) as f32 / scale,
                    (want.1 - was.y) as f32 / scale,
                ),
            );
        };
        match self.drag.take() {
            None => {
                if self.grip.take() && down {
                    self.drag = Some(Drag::Armed(cursor));
                } else if pressed && !inside {
                    self.presence.pressed_outside();
                } else if pressed
                    && !self.presence.is_open()
                    && !self.file_over.get()
                    && !os::shell_drag_active()
                {
                    self.drag = Some(Drag::Armed(cursor));
                }
                false
            }
            Some(Drag::Armed(start)) => {
                let travelled = (cursor.0 - start.0).abs().max((cursor.1 - start.1).abs());
                if !down {
                    if !self.presence.is_open() {
                        self.presence.clicked();
                    }
                    false
                } else if travelled > DRAG_START {
                    self.presence.close_now();
                    self.goo.carry_start();
                    let head = (cursor.0 as f32, cursor.1 as f32);
                    move_to(self, head);
                    self.drag = Some(Drag::Carrying { head });
                    true
                } else {
                    self.drag = Some(Drag::Armed(start));
                    false
                }
            }
            Some(Drag::Carrying { head }) => {
                let at = (cursor.0 as f32, cursor.1 as f32);
                let _ = head;
                move_to(self, at);
                if down {
                    self.drag = Some(Drag::Carrying { head: at });
                    return true;
                }
                let Some(monitor) = os::monitor_at(cursor.0, cursor.1) else {
                    self.goo.land(self.goo.anchor(), self.goo.look());
                    self.placed = None;
                    return false;
                };
                let anchor = nearest_anchor(cursor, rect(monitor.work));
                let look = {
                    let mut runtime = runtime.borrow_mut();
                    runtime.update(|s| {
                        s.island.position = anchor.key().into();
                        s.island.follow_app = false;
                        s.island.screen = [monitor.full.left, monitor.full.top];
                    });
                    goo::Look::for_setting(&runtime.settings().island.look, anchor)
                };
                let origin = anchored_origin(rect(monitor.full), rect(monitor.work), size, anchor);
                let mut rest = Goo::new(Pose::Rest { wide: false });
                rest.set_place(anchor, look);
                let (x, y, w, h) = rest.pill();
                self.drag = Some(Drag::Settling {
                    head: at,
                    vel: (0.0, 0.0),
                    target: (
                        origin.0 as f32 + (x + w / 2.0) * scale,
                        origin.1 as f32 + (y + h / 2.0) * scale,
                    ),
                    origin,
                    key: (monitor.full, size.0, anchor),
                    look,
                    at: Instant::now(),
                });
                true
            }
            Some(Drag::Settling {
                mut head,
                mut vel,
                target,
                origin,
                key,
                look,
                at,
            }) => {
                let now = Instant::now();
                let h = now.duration_since(at).as_secs_f32().min(0.05) / 2.0;
                for _ in 0..2 {
                    vel.0 += (-260.0 * (head.0 - target.0) - 24.0 * vel.0) * h;
                    vel.1 += (-260.0 * (head.1 - target.1) - 24.0 * vel.1) * h;
                    head.0 += vel.0 * h;
                    head.1 += vel.1 * h;
                }
                let there = (head.0 - target.0).abs() + (head.1 - target.1).abs() < 2.0
                    && vel.0.abs() + vel.1.abs() < 40.0
                    && self.goo.calm();
                if there {
                    self.goo.land(key.2, look);
                    self.placed = Some(key);
                    self.move_with_frame(origin);
                    self.dirty = true;
                    self.presence.rest_until_left();
                    false
                } else {
                    move_to(self, head);
                    self.drag = Some(Drag::Settling {
                        head,
                        vel,
                        target,
                        origin,
                        key,
                        look,
                        at: now,
                    });
                    true
                }
            }
        }
    }

    /// Move the window together with the frame drawn for its new place. A
    /// window moved on its own shows its old picture there for a frame,
    /// which is seen as a second drop flashing beside the first.
    fn move_with_frame(&mut self, to: (i32, i32)) {
        let since = self.moving.get().map_or_else(Instant::now, |(_, at)| at);
        self.moving.set(Some((to, since)));
        self.dirty = true;
        self.ui.window().request_redraw();
    }

    /// A move whose frame never came is made anyway.
    fn settle_move(&mut self) {
        if let Some(((x, y), since)) = self.moving.get()
            && since.elapsed() > Duration::from_millis(120)
        {
            self.moving.set(None);
            self.ui
                .window()
                .set_position(slint::PhysicalPosition::new(x, y));
        }
    }

    fn show_at(&mut self, (x, y): (i32, i32)) {
        self.moving.set(None);
        let window = self.ui.window();
        window.set_position(slint::PhysicalPosition::new(x, y));
        if !self.created {
            let _ = window.show();
            self.created = true;
            self.dirty = true;
        }
        self.hidden = false;
    }

    /// Parked off-screen rather than hidden: showing a hidden window again
    /// can activate it and take focus from the app in front.
    fn hide(&mut self) {
        self.moving.set(None);
        if !self.hidden {
            self.ui
                .window()
                .set_position(slint::PhysicalPosition::new(-32000, -32000));
            self.hidden = true;
            self.placed = None;
        }
    }

    /// The pointer in this window's logical pixels.
    fn local(&self, (x, y): (i32, i32)) -> (f32, f32) {
        let window = self.ui.window();
        let position = window.position();
        let scale = window.scale_factor();
        (
            (x - position.x) as f32 / scale,
            (y - position.y) as f32 / scale,
        )
    }

    /// Styles, click-through, shelf tiles, springs and the frame.
    fn frame(
        &mut self,
        inner_items: &[Item],
        thumbs: &mut HashMap<PathBuf, Option<Image>>,
        inside: bool,
        pose: Pose,
        animate: bool,
    ) -> bool {
        let now = Instant::now();
        if let Some(hwnd) = hwnd_of(self.ui.window()) {
            if !self.drop_ready {
                self.drop_ready = true;
                let (file_over, dropped) = (self.file_over.clone(), self.dropped.clone());
                let on: Rc<dyn Fn(DropEvent)> = Rc::new(move |event| match event {
                    DropEvent::Enter => file_over.set(true),
                    DropEvent::Leave => file_over.set(false),
                    DropEvent::Drop(what) => {
                        file_over.set(false);
                        dropped.borrow_mut().push(what);
                    }
                });
                if let Err(err) = drop::register(hwnd, on) {
                    elog!("island drop target: {err}");
                }
            }
            if !self.styled {
                fluent::make_overlay(hwnd);
                self.styled = true;
                self.dirty = true;
            } else if now.duration_since(self.guarded) > Duration::from_secs(1) {
                self.guarded = now;
                if fluent::guard_overlay(hwnd) {
                    self.dirty = true;
                }
            }
            // Only the shape catches the pointer, during a drag too, so a
            // file dropped beside the island still reaches the app below.
            // The real style is checked every beat: winit may rewrite it.
            if os::set_click_through(hwnd, !inside) {
                self.ui.window().request_redraw();
            }
        }

        if self.shown_items.as_deref() != Some(inner_items) {
            let views = tiles(inner_items);
            for path in views.iter().filter_map(|view| view.image.as_deref()) {
                thumb(thumbs, path);
            }
            let cache = &*thumbs;
            self.ui
                .set_tiles(&views, |path| cache.get(path).cloned().flatten());
            self.shown_items = Some(inner_items.to_vec());
        }

        if self.goo.pose() != pose {
            self.goo.set_pose(pose);
            if !animate {
                self.goo.snap();
            }
            self.dirty = true;
        }
        let dt = now.duration_since(self.last_step).as_secs_f32();
        self.last_step = now;
        let moving = animate && self.goo.step(dt);
        if moving || self.dirty {
            self.ui.set_frame(&self.goo);
            self.dirty = false;
        }
        moving
    }
}

/// Clicks and drags from the island's content.
fn wire(ui: &Rc<IslandUi>, runtime: &Rc<RefCell<Runtime>>, extras: &Rc<Extras>) {
    let clock = runtime.clone();
    ui.on_timer_action(move |action| {
        let now = unix_ms();
        clock.borrow_mut().timer_edit(|timer| {
            let before = timer.clone();
            match action {
                TimerAction::Start => timer.start(now),
                TimerAction::Pause => timer.pause(now),
                TimerAction::Resume => timer.resume(now),
                TimerAction::Reset => timer.reset(),
                TimerAction::Next => timer.next(now),
            }
            *timer != before
        });
    });
    let clock = runtime.clone();
    ui.on_timer_mode(move |mode| {
        clock.borrow_mut().timer_edit(|timer| {
            timer.set_mode(match mode {
                TimerMode::Timer => zeta_timer::Mode::Timer,
                TimerMode::Focus => zeta_timer::Mode::Focus,
                TimerMode::Stopwatch => zeta_timer::Mode::Stopwatch,
            })
        });
    });
    let clock = runtime.clone();
    ui.on_timer_minutes(move |minutes| {
        clock
            .borrow_mut()
            .timer_adjust(|timer| timer.set_minutes(minutes));
    });
    let files = extras.clone();
    ui.on_open_file(move |index| {
        let path = files.files.borrow().get(index).cloned();
        if let Some(path) = path
            && let Err(err) = fluent::open_path(&path)
        {
            elog!("open {}: {err}", path.display());
        }
    });
    let files = extras.clone();
    ui.on_reveal_file(move |index| {
        let path = files.files.borrow().get(index).cloned();
        if let Some(path) = path
            && let Err(err) = fluent::reveal(&path)
        {
            elog!("show {}: {err}", path.display());
        }
    });
    wire_today(ui, runtime, extras);
    ui.on_open_downloads(|| {
        let opened = zeta_win::downloads_folder()
            .ok_or(zeta_win::Error::Unavailable("Downloads folder"))
            .and_then(|folder| fluent::open_folder(&folder));
        if let Err(err) = opened {
            elog!("open Downloads: {err}");
        }
    });
    let (rt, keys, weak) = (runtime.clone(), extras.clone(), Rc::downgrade(ui));
    ui.on_clip(move |event| clip_event(&weak, &rt, &keys, event));
    let (rt, weak) = (runtime.clone(), Rc::downgrade(ui));
    ui.on_explore_moved(move |from, to| {
        use zeta_ui::island::quick;
        let mut runtime = rt.borrow_mut();
        runtime.update(|s| quick::move_tab(&mut s.island.sections, from, to));
        let island = &runtime.settings().island;
        if let Some(ui) = weak.upgrade() {
            ui.set_sections(&quick::shown(&island.sections, &island.hidden_sections));
        }
    });
    let (rt, keep) = (runtime.clone(), extras.clone());
    ui.on_quick_action(move |kind| {
        use zeta_ui::island::quick;
        match kind {
            quick::PIN => keep.pinned.set(!keep.pinned.get()),
            quick::AWAKE => {
                let mut runtime = rt.borrow_mut();
                let on = matches!(
                    Runtime::status(&runtime, Feature::KeepAwake),
                    zeta_ui::home::FeatureStatus::Running
                );
                runtime.set_enabled(Feature::KeepAwake, !on);
            }
            quick::MIC => {
                let mut runtime = rt.borrow_mut();
                let muting = runtime.mic_muting();
                runtime.set_mic_muting(!muting);
            }
            quick::RECORD => {
                let settings = rt.borrow().settings().clone();
                if !settings.is_installed(Feature::ScreenRecorder) {
                    return;
                }
                let dark = crate::ui_host::is_dark(settings.appearance);
                if crate::recorder::active() {
                    crate::recorder::toggle(&settings, dark);
                    return;
                }
                // The island gets out of the picture before the screen is
                // shown for choosing what to record.
                keep.pinned.set(false);
                keep.close_island.set(true);
                slint::Timer::single_shot(Duration::from_millis(350), move || {
                    crate::recorder::toggle(&settings, dark);
                });
            }
            quick::SNAP => {
                let settings = rt.borrow().settings().clone();
                if !settings.is_installed(Feature::Screenshot) {
                    return;
                }
                let dark = crate::ui_host::is_dark(settings.appearance);
                keep.pinned.set(false);
                keep.close_island.set(true);
                slint::Timer::single_shot(Duration::from_millis(350), move || {
                    crate::snap::start(&settings, dark, false);
                });
            }
            _ => {}
        }
    });
    let mixer = extras.clone();
    ui.on_volume(move |level| {
        if let Some(media) = mixer.media.borrow().as_ref() {
            media.send(Command::Volume(level));
        }
    });
    let scrolled = extras.clone();
    ui.on_pill_wheel(move |dx, dy| {
        let (x, y) = scrolled.pill_wheel.get();
        scrolled.pill_wheel.set((x + dx, y + dy));
    });
    let mixer = extras.clone();
    ui.on_volume_wheel(move |notches| {
        let Some(media) = mixer.media.borrow().as_ref().map(|m| m.now()) else {
            return;
        };
        let read = media.and_then(|now| now.volume).map(|level| level.volume);
        let base = match mixer.wheel.get() {
            Some((level, at)) if at.elapsed() < WHEEL_HOLD => Some(level),
            _ => read,
        };
        let Some(base) = base else { return };
        let level = volume::wheel(base, notches as f32);
        mixer.wheel.set(Some((level, Instant::now())));
        if let Some(media) = mixer.media.borrow().as_ref() {
            media.send(Command::Volume(level));
        }
    });
    let desk = extras.clone();
    ui.on_mixer_level(move |key, level| {
        if let Some(mixer) = desk.mixer.borrow().as_ref() {
            mixer.send(match key.as_str() {
                "" => Change::Output(level),
                "mic" => Change::Mic(level),
                _ => Change::App(key, level),
            });
        }
    });
    let desk = extras.clone();
    let mics = runtime.clone();
    ui.on_mixer_mute(move |key| {
        let send = |change| {
            if let Some(mixer) = desk.mixer.borrow().as_ref() {
                mixer.send(change);
            }
        };
        match key.as_str() {
            "" => send(Change::ToggleOutput),
            "mic" => {
                let mut runtime = mics.borrow_mut();
                // With mic mute installed the button holds every mic muted;
                // otherwise it mutes the default one, as Windows' would.
                let muting = runtime.mic_muting();
                if !runtime.set_mic_muting(!muting) {
                    send(Change::ToggleMic);
                }
            }
            _ => send(Change::ToggleApp(key)),
        }
    });
    let consent = runtime.clone();
    ui.on_lyrics_allow(move || {
        consent
            .borrow_mut()
            .update(|settings| settings.island.lyrics_online = true);
    });
    let again = extras.clone();
    ui.on_lyrics_retry(move || again.lyrics_retry.set(true));
    let mixer = extras.clone();
    ui.on_output(move |id| {
        // Only a device that is still there; the list may have changed.
        if let Some(media) = mixer.media.borrow().as_ref()
            && media
                .now()
                .is_some_and(|now| now.outputs.iter().any(|device| device.id == id))
        {
            media.send(Command::Output(id));
        }
    });
    let seeker = extras.clone();
    ui.on_seek(move |fraction| seeker.seek.set(Some(fraction)));
    let media = extras.clone();
    ui.on_media(move |button| {
        if let Some(media) = media.media.borrow().as_ref() {
            media.send(match button {
                MediaButton::Previous => Command::Previous,
                MediaButton::PlayPause => Command::PlayPause,
                MediaButton::Next => Command::Next,
                MediaButton::NextApp => Command::NextSource,
                MediaButton::Shuffle | MediaButton::Repeat | MediaButton::Mute => {
                    let Some(now) = media.now() else { return };
                    match button {
                        MediaButton::Shuffle => Command::Shuffle(!now.shuffle.unwrap_or(false)),
                        MediaButton::Repeat => {
                            Command::Repeat(now.repeat.unwrap_or(Repeat::Off).next())
                        }
                        _ => Command::Mute(!now.volume.is_some_and(|level| level.muted)),
                    }
                }
            });
        }
    });
    let rt = runtime.clone();
    ui.on_remove(move |id| {
        let mut runtime = rt.borrow_mut();
        let path = runtime
            .shelf()
            .and_then(|shelf| shelf.items.iter().find(|item| item.id == id))
            .map(|item| item.path.clone());
        if runtime.shelf_edit(|shelf| shelf.remove(id)) {
            forget(&kept_dir(&runtime), &path.into_iter().collect::<Vec<_>>());
        }
    });
    let rt = runtime.clone();
    ui.on_clear(move || {
        let mut runtime = rt.borrow_mut();
        let paths: Vec<PathBuf> = runtime
            .shelf()
            .map(|shelf| shelf.items.iter().map(|item| item.path.clone()).collect())
            .unwrap_or_default();
        if runtime.shelf_edit(|shelf| {
            let had = !shelf.items.is_empty();
            shelf.clear();
            had
        }) {
            forget(&kept_dir(&runtime), &paths);
        }
    });
    let rt = runtime.clone();
    ui.on_open_item(move |id| {
        let path = rt
            .borrow()
            .shelf()
            .and_then(|shelf| shelf.items.iter().find(|item| item.id == id))
            .map(|item| item.path.clone());
        if let Some(path) = path
            && let Err(err) = fluent::open_path(&path)
        {
            elog!("open {}: {err}", path.display());
        }
    });
    let (rt, weak) = (runtime.clone(), Rc::downgrade(ui));
    ui.on_drag_out(move |id| {
        let paths: Vec<PathBuf> = rt
            .borrow()
            .shelf()
            .map(|shelf| {
                shelf
                    .items
                    .iter()
                    .filter(|item| id.is_none_or(|id| item.id == id))
                    .map(|item| item.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let weak = weak.clone();
        // The drag runs its own message loop; start it outside Slint's input dispatch.
        slint::Timer::single_shot(Duration::ZERO, move || drag_out(&weak, &paths));
    });
}

/// A Clipboard tab row's button, click or drag.
fn clip_event(
    weak: &Weak<IslandUi>,
    runtime: &Rc<RefCell<Runtime>>,
    keys: &Rc<Extras>,
    event: ClipEvent,
) {
    use zeta_ui::pages::clipboard::ClipboardAction;
    let shown = |row: usize| keys.clips.borrow().get(row).copied();
    let act = |action: ClipboardAction| {
        runtime.borrow_mut().clipboard_action(action);
        keys.clips_stale.set(true);
    };
    match event {
        ClipEvent::Filter => keys.clips_stale.set(true),
        ClipEvent::Done => give_keys_back(keys),
        ClipEvent::Clear => act(ClipboardAction::ClearUnpinned),
        ClipEvent::Copy(row) => {
            if let Some((index, at)) = shown(row) {
                crate::ui_host::copy_entry(&runtime.borrow(), index, at);
            }
        }
        ClipEvent::Paste(row) => {
            if let Some((index, at)) = shown(row) {
                crate::ui_host::copy_entry(&runtime.borrow(), index, at);
                paste_into_last(weak, keys);
            }
        }
        ClipEvent::Pin(row) => {
            if let Some((index, at)) = shown(row) {
                let pinned = runtime
                    .borrow()
                    .clipboard_entry(index, at)
                    .is_some_and(|entry| entry.pinned);
                act(ClipboardAction::Pin(index, at, !pinned));
            }
        }
        ClipEvent::Delete(row) => {
            if let Some((index, at)) = shown(row) {
                act(ClipboardAction::Delete(index, at));
            }
        }
        ClipEvent::Open(row) => {
            let entry =
                shown(row).and_then(|(index, at)| runtime.borrow().clipboard_entry(index, at));
            if let Some(entry) = entry
                && let Err(err) = fluent::open_link(entry.text.trim())
            {
                elog!("open link: {err}");
            }
        }
        ClipEvent::Drag(row) => {
            let Some((index, at)) = shown(row) else {
                return;
            };
            let payload = {
                let runtime = runtime.borrow();
                let out = runtime.data_root().join("clipboard-drag");
                crate::island_clips::sweep(&out);
                runtime.clipboard_entry(index, at).and_then(|entry| {
                    crate::island_clips::payload(&entry, &runtime.clipboard_images_dir(), &out)
                })
            };
            let Some(payload) = payload else {
                elog!("clipboard: nothing to drag out");
                return;
            };
            let weak = weak.clone();
            // The drag runs its own message loop; start it outside Slint's input dispatch.
            slint::Timer::single_shot(Duration::ZERO, move || drag_clip(&weak, payload));
        }
    }
}

/// Paste what was just put on the clipboard into the window the user was
/// in: the one the search took the keyboard from, or the one in front.
fn paste_into_last(weak: &Weak<IslandUi>, keys: &Extras) {
    let Some(ui) = weak.upgrade() else { return };
    let own = hwnd_of(ui.window());
    let typing = keys.typing.get().is_some();
    let target = if typing {
        keys.typed_from.get()
    } else {
        os::foreground_window().filter(|hwnd| Some(*hwnd) != own)
    };
    if typing {
        give_keys_back(keys);
    }
    // Nothing to paste into: the entry is on the clipboard all the same.
    if target.is_none() {
        return;
    }
    keys.close_island.set(true);
    let settle = Duration::from_millis(if typing { 150 } else { 60 });
    let work = move || {
        std::thread::sleep(settle);
        if !zeta_win::paste::paste_now() {
            elog!("clipboard: keys still held, not pasted");
        }
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-paste".into())
        .spawn(work)
    {
        elog!("clipboard: cannot paste: {err}");
    }
}

fn drag_clip(weak: &Weak<IslandUi>, payload: crate::island_clips::Payload) {
    use crate::island_clips::Payload;
    let Some(ui) = weak.upgrade() else { return };
    let Some(hwnd) = hwnd_of(ui.window()) else {
        return;
    };
    let dragged = match payload {
        Payload::File(path) => os::drag_files(hwnd, &[path]),
        Payload::Text(text) => {
            os::text_data_object(&text).and_then(|data| os::drag_data(hwnd, &data))
        }
    };
    if let Err(err) = dragged {
        elog!("clipboard drag failed: {err}");
    }
    os::release_button(hwnd);
}

fn drag_out(weak: &Weak<IslandUi>, paths: &[PathBuf]) {
    let Some(ui) = weak.upgrade() else { return };
    let Some(hwnd) = hwnd_of(ui.window()) else {
        return;
    };
    if let Err(err) = os::drag_files(hwnd, paths) {
        elog!("drag out failed: {err}");
    }
    // The drag swallowed the button release; hand it to the window so winit
    // lets go of the mouse capture and Slint sees the press end.
    os::release_button(hwnd);
}

fn thumb(cache: &mut HashMap<PathBuf, Option<Image>>, path: &std::path::Path) -> Option<Image> {
    cache
        .entry(path.to_path_buf())
        .or_insert_with(|| {
            let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= THUMB_LIMIT);
            small.then(|| Image::load_from_path(path).ok()).flatten()
        })
        .clone()
}

fn rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn tick(inner: &Weak<RefCell<Inner>>, timer: &Weak<slint::Timer>) {
    let Some(inner) = inner.upgrade() else { return };
    let busy = {
        let Ok(mut inner) = inner.try_borrow_mut() else {
            // Re-entered from a drag's message loop: skip this beat.
            return;
        };
        inner.step()
    };
    if let Some(timer) = timer.upgrade() {
        let want = if busy { BUSY } else { IDLE };
        if timer.interval() != want {
            timer.set_interval(want);
        }
    }
}

impl Inner {
    /// One beat; true while something animates or a press is being watched.
    fn step(&mut self) -> bool {
        let now = Instant::now();
        let t_ms = now.duration_since(self.epoch).as_millis() as u64;
        let cursor = os::cursor();
        let down = os::primary_down();
        let pressed = down && !self.was_down;
        self.was_down = down;
        let animate = fluent::animations_enabled();

        self.take_drops(t_ms);
        if !down {
            for surface in [self.top.as_ref(), self.popup.as_ref()]
                .into_iter()
                .flatten()
            {
                surface.file_over.set(false);
            }
        }
        if self.pruned.is_none_or(|at| now.duration_since(at) >= PRUNE) {
            self.pruned = Some(now);
            self.runtime
                .borrow_mut()
                .shelf_edit(|shelf| shelf.prune(|path| !zeta_shelf::is_gone(path)) > 0);
            // Saved drops whose item left the shelf (removed past its limit,
            // or the shelf was edited elsewhere) are deleted.
            let runtime = self.runtime.borrow();
            if let Some(shelf) = runtime.shelf() {
                let used: Vec<PathBuf> = shelf.items.iter().map(|item| item.path.clone()).collect();
                for stray in zeta_shelf::keep::strays(&kept_dir(&runtime), &used) {
                    let _ = std::fs::remove_file(stray);
                }
            }
        }
        let (items, hide_fullscreen, shake_on, clips_ready, place, open_on_click, pin, border) = {
            let runtime = self.runtime.borrow();
            let settings = runtime.settings();
            let anchor = goo::Anchor::from_key(&settings.island.position);
            (
                runtime.shelf().map(|s| s.items.clone()).unwrap_or_default(),
                settings.island.hide_fullscreen,
                settings.is_installed(Feature::Shelf) && settings.island.shake,
                settings.is_installed(Feature::ClipboardHistory),
                (
                    anchor,
                    goo::Look::for_setting(&settings.island.look, anchor),
                ),
                settings.island.open_on_click,
                (!settings.island.follow_app).then_some(settings.island.screen),
                match settings.island.border.as_str() {
                    "off" => None,
                    kind => Some(goo::Border {
                        rgb: zeta_ui::pages::island::border_rgb(&settings.island.border_color),
                        gradient: kind == "gradient",
                        // One turn in three seconds, redrawn 30 times a second.
                        phase: if kind == "gradient" && settings.island.border_animated {
                            ((t_ms / 33) % 90) as f32 / 90.0
                        } else {
                            0.0
                        },
                    }),
                },
            )
        };
        let (sections, menu_grid, quick, quick_names, open_width, switches) = {
            let runtime = self.runtime.borrow();
            let settings = runtime.settings();
            let island = &settings.island;
            let awake = matches!(
                Runtime::status(&runtime, Feature::KeepAwake),
                zeta_ui::home::FeatureStatus::Running
            );
            (
                zeta_ui::island::quick::shown(&island.sections, &island.hidden_sections),
                island.menu == "grid",
                island.quick.then(|| {
                    [
                        island.quick_left.clone(),
                        island.quick_right.clone(),
                        island.quick_bottom.clone(),
                    ]
                }),
                island.quick_names.clone(),
                open_width(island),
                (
                    [
                        self.extras.pinned.get(),
                        awake,
                        runtime.mic_muting(),
                        crate::recorder::active(),
                    ],
                    [
                        settings.is_installed(Feature::KeepAwake),
                        settings.is_installed(Feature::MicMute),
                        settings.is_installed(Feature::ScreenRecorder),
                        settings.is_installed(Feature::Screenshot),
                    ],
                ),
            )
        };
        self.watch_music();
        self.take_seek(now);
        self.thumbs
            .retain(|path, _| items.iter().any(|item| &item.path == path));

        let now_ms = unix_ms();
        let mut late = None;
        self.runtime.borrow_mut().timer_edit(|timer| {
            late = timer.finish_if_due(now_ms);
            late.is_some()
        });
        if let Some(late) = late {
            if late < RING_LATE {
                zeta_win::sound::alarm();
            }
            // Only a closed island turns to the timer; an open one is in use.
            if let Some(top) = self.top.as_ref()
                && !top.presence.is_open()
            {
                top.ui.set_tab(Tab::Timer);
            }
        }
        let timer = self
            .runtime
            .borrow()
            .timer()
            .map(|timer| timer_view(timer, now_ms));
        let timing = timer.as_ref().is_some_and(|t| t.state != TimerState::Idle);

        let probe = self.probed.is_none_or(|at| now.duration_since(at) >= PROBE);
        if probe {
            self.probed = Some(now);
            self.collect_clips();
        } else if self.extras.clips_stale.get() {
            self.collect_clips();
        }
        let music = self.music_view(now);
        let playing = music.as_ref().is_some_and(|m| m.playing);
        let beat = self.beat_now(playing, now);
        let gestures = self.runtime.borrow().settings().island.gestures;
        let (lyrics_on, online, mixer_on, mic_muted, mic_failed) = {
            let runtime = self.runtime.borrow();
            let settings = runtime.settings();
            (
                settings.is_installed(Feature::NotchLyrics),
                settings.island.lyrics_online,
                settings.is_installed(Feature::Mixer),
                runtime.mic_muting(),
                runtime.mic_failed(),
            )
        };
        if let Some(top) = &self.top {
            top.ui.set_lyrics_on(lyrics_on);
            top.ui.set_mixer_on(mixer_on);
            top.ui.set_mic_muted(mic_muted, mic_failed);
        }
        self.show_mixer(mixer_on, mic_muted);
        self.show_system();
        let fetching = self.show_downloads();
        self.show_agents();
        self.show_usage();
        let reminding = self.show_today(now);
        let typing = self.keep_typing(now);
        let lyrics_open = self
            .top
            .as_ref()
            .is_some_and(|top| !top.hidden && top.ui.tab() == Tab::Music && top.ui.lyrics_open());
        let sung = self.lyrics_now(lyrics_open, online, music.as_ref(), now);
        let mut busy = down;

        if let Some(top) = self.top.as_mut() {
            if probe
                && !top.carrying()
                && let Some(foreground) = os::foreground()
            {
                // Its own screen when it was put on one, else the app's.
                let monitor = pin
                    .and_then(|at| os::monitor_at(at[0] + 8, at[1] + 8))
                    .unwrap_or(foreground.monitor);
                let full = monitor.full;
                let covered = hide_fullscreen
                    && is_fullscreen(
                        rect(foreground.window),
                        rect(full),
                        &foreground.class,
                        foreground.maximised,
                    );
                if covered && !top.file_over.get() {
                    top.hide();
                } else {
                    let size = top.size_px();
                    let key = (full, size.0, place.0);
                    let moved = top.placed != Some(key);
                    if top.hidden || (moved && !top.presence.is_open()) {
                        top.placed = Some(key);
                        top.goo.set_place(place.0, place.1);
                        top.ui.set_frame(&top.goo);
                        let work = rect(monitor.work);
                        top.show_at(anchored_origin(rect(full), work, size, place.0));
                    } else if top.goo.look() != place.1 && !top.presence.is_open() {
                        top.goo.set_place(place.0, place.1);
                        top.ui.set_frame(&top.goo);
                    }
                }
            }
            if !top.hidden {
                if top.clips_gen != self.clips_gen {
                    top.clips_gen = self.clips_gen;
                    top.ui.set_clips(&self.clip_views, clips_ready);
                }
                if top.timer_shown.as_ref() != Some(&timer) {
                    top.ui.set_timer(timer.as_ref());
                    top.timer_shown = Some(timer.clone());
                }
                if let Some((song, state, current)) = &sung {
                    let key = (song.clone(), *state);
                    if top.lyrics_shown.as_ref() != Some(&key) {
                        let lines = song.as_ref().map_or_else(Vec::new, |song| {
                            lyric_lines(kept(&self.lyrics_kept, song))
                        });
                        top.ui.set_lyrics(*state, &lines, *current);
                        top.lyrics_shown = Some(key);
                        top.lyrics_line = *current;
                    } else if top.lyrics_line != *current {
                        top.ui.set_lyrics_line(*current);
                        top.lyrics_line = *current;
                    }
                }
                let due = top
                    .music_at
                    .is_none_or(|at| now.duration_since(at) >= MUSIC_TICK);
                if top.music_gen != self.music_gen || (playing && due) {
                    top.music_gen = self.music_gen;
                    top.music_at = Some(now);
                    top.ui.set_music(music.as_ref());
                }
                if playing && !top.presence.is_open() {
                    top.ui.set_beat(beat);
                }
                top.ui.set_sections(&sections);
                if top.file_over.get() {
                    top.ui.set_tab(Tab::Shelf);
                } else if !top.presence.is_open()
                    && top.reminder.is_none()
                    && !(top.ui.tab() == Tab::Timer
                        && timer
                            .as_ref()
                            .is_some_and(|t| t.state == TimerState::Finished))
                {
                    top.ui
                        .restore_section(&self.runtime.borrow().settings().island.last_section);
                }
                let (x, y) = top.local(cursor);
                // While a field is typed in, the pointer may wander off.
                let inside = top.goo.hit(x, y)
                    || typing
                    || top.ui.quick_hit(x, y)
                    || (self.extras.pinned.get() && top.presence.is_open());
                let size = match top.ui.tab() {
                    Tab::Explore => (
                        goo::OPEN_WIDTH,
                        zeta_ui::island::quick::explore_height(top.ui.explore_count()),
                    ),
                    Tab::Timer if timing => (goo::OPEN_WIDTH, music::TIMER_RUNNING_HEIGHT),
                    Tab::Music => (
                        goo::OPEN_WIDTH,
                        music::music_height(music.is_some(), top.ui.lyrics_open()),
                    ),
                    Tab::Downloads => (
                        goo::OPEN_WIDTH,
                        music::downloads_height(top.ui.file_count()),
                    ),
                    tab => music::panel_size(tab, items.len(), self.clip_views.len()),
                };
                let size = widened(size, open_width);
                top.ui.set_gestures_on(gestures);
                let (dx, dy) = self.extras.pill_wheel.take();
                if gestures && (dx, dy) != (0.0, 0.0) && !top.presence.is_open() {
                    top.presence.scrolled(t_ms);
                    let done = match self.swipe.feed(dx, dy, t_ms) {
                        Some(Gesture::Volume(steps)) => nudge_volume(steps)
                            .map(|level| ("\u{E767}", format!("{:.0}%", level * 100.0))),
                        Some(skip) if music.is_some() => {
                            let (command, word) = match skip {
                                Gesture::Next => (Command::Next, "Next"),
                                _ => (Command::Previous, "Previous"),
                            };
                            if let Some(media) = self.extras.media.borrow().as_ref() {
                                media.send(command);
                            }
                            Some(("\u{E893}", word.to_string()))
                        }
                        _ => None,
                    };
                    if let Some((icon, text)) = done {
                        top.ui.set_pill_note(icon, &text);
                        self.note_until = Some(now + NOTE_SHOWN);
                    }
                }
                if self.note_until.is_some_and(|until| now >= until) {
                    self.note_until = None;
                    top.ui.set_pill_note("", "");
                }
                let active =
                    playing || timing || fetching || mic_muted || !items.is_empty() || reminding;
                let status = if self.note_until.is_none() {
                    crate::activity::current(
                        self.runtime.borrow().settings(),
                        !active,
                        !top.presence.is_open() && !reminding,
                        now,
                    )
                } else {
                    None
                };
                if self.note_until.is_none() {
                    if let Some(info) = &status {
                        top.ui
                            .set_activity(info.icon, &info.text, info.level.unwrap_or(-1.0));
                    } else {
                        top.ui.set_activity("", "", -1.0);
                    }
                }
                let wide = status.is_some() || active || self.note_until.is_some();
                if self.extras.close_island.take() {
                    top.presence.close_now();
                }
                if self.extras.open_island.take() {
                    top.ui.set_tab(Tab::Workspace);
                    top.ui.set_workspace_view(0);
                    top.presence.open_now(t_ms);
                }
                top.presence.click_mode(open_on_click);
                top.ui.set_menu_grid(menu_grid);
                top.ui.set_quick_names(&quick_names);
                top.ui.set_quick(quick.clone());
                top.ui.set_quick_state(switches.0, switches.1);
                if top.goo.set_border(border) {
                    top.dirty = true;
                }
                if top.carry(cursor, down, pressed, inside, &self.runtime) {
                    let rest = Pose::Rest { wide: false };
                    top.frame(&items, &mut self.thumbs, true, rest, true);
                    busy = true;
                } else {
                    let pose = top
                        .presence
                        .update(t_ms, inside, top.file_over.get(), wide, size);
                    busy |= top.frame(&items, &mut self.thumbs, inside, pose, animate);
                }
            }
        }

        let over_top = self.top.as_ref().is_some_and(|top| {
            let (x, y) = top.local(cursor);
            !top.hidden && top.goo.hit(x, y)
        });
        // Only a drag of files or pictures opens it; a shake while selecting
        // text or moving a window is just work.
        let dragging = down && os::shell_drag_active();
        if shake_on
            && self.shake.sample(t_ms, cursor.0, cursor.1, down)
            && dragging
            && !over_top
            && self.popup.is_none()
        {
            self.open_popup(cursor, t_ms);
        }

        if let Some(popup) = self.popup.as_mut() {
            let (x, y) = popup.local(cursor);
            let inside = popup.goo.hit(x, y);
            if popup.goo.set_border(border) {
                popup.dirty = true;
            }
            let carrying = dragging || (down && popup.file_over.get());
            if popup.life.update(t_ms, inside, down, carrying) {
                // A shown window is kept alive by Slint until it is hidden.
                let _ = popup.ui.window().hide();
                self.popup = None;
            } else {
                let pose = if popup.file_over.get() {
                    Pose::Drop
                } else {
                    Pose::open(zeta_ui::island::open_height(items.len()))
                };
                popup.frame(&items, &mut self.thumbs, inside, pose, animate);
                // The popup is short-lived; keep it responsive while it lasts.
                busy = true;
            }
        }
        busy
    }

    fn open_popup(&mut self, cursor: (i32, i32), t_ms: u64) {
        let Some(mut popup) = Surface::create(&self.runtime, &self.extras, true) else {
            return;
        };
        // The shaken shelf is for dropping: it always opens on the shelf.
        popup.ui.set_tab(Tab::Shelf);
        popup.ui.set_tabs_shown(false);
        let Some(monitor) = os::monitor_at(cursor.0, cursor.1) else {
            return;
        };
        let scale = popup.ui.window().scale_factor();
        let lift = ((goo::TOP + 40.0) * scale).round() as i32;
        let origin = popup_origin(cursor, rect(monitor.work), popup.size_px(), lift);
        popup.presence.open_now(t_ms);
        popup.show_at(origin);
        self.popup = Some(popup);
    }

    /// Take the watcher's latest snapshot, and the cover when it changed.
    fn watch_music(&mut self) {
        let changed = self
            .extras
            .media
            .borrow()
            .as_ref()
            .and_then(|media| media.changed(self.music_seen));
        let Some((seen, now)) = changed else { return };
        self.music_seen = seen;
        self.music_gen += 1;
        let art_changed = match (&self.music, &now) {
            (Some((old, _)), Some(new)) => old.art != new.art,
            _ => true,
        };
        if art_changed {
            self.art = now.as_ref().and_then(|n| n.art.as_ref()).map(|art| {
                Image::from_rgba8(slint::SharedPixelBuffer::clone_from_slice(
                    &art.rgba, art.width, art.height,
                ))
            });
        }
        let same_track = match (&self.music, &now) {
            (Some((old, _)), Some(new)) => old.title == new.title && old.app == new.app,
            _ => false,
        };
        if !same_track {
            self.sought = None;
        }
        self.music = now.map(|n| (n, Instant::now()));
    }

    /// Keep the monitor running while a measure is installed; fill the
    /// System tab while it is open.
    fn show_system(&mut self) {
        let runtime = self.runtime.borrow();
        let wanted = runtime.measures();
        let monitor = runtime.monitor();
        let Some(top) = self.top.as_mut() else {
            return;
        };
        let prefs = &runtime.settings().batteries;
        let tracking = prefs.enabled && runtime.settings().is_installed(Feature::BatteryTracker);
        let accessories = tracking && runtime.settings().is_installed(Feature::ConnectedDevices);
        top.ui
            .set_system_on(monitor.is_some() || (accessories && crate::batteries::has_levels()));
        if monitor.is_none() && !accessories {
            return;
        }
        if top.hidden || top.ui.tab() != Tab::System {
            return;
        }
        let detail = top.ui.system_detail();
        let key = (monitor.as_ref().map_or(0, |m| m.count()) << 32)
            | ((crate::batteries::revision() & 0xff_ffff) << 8)
            | (detail.map_or(0, |d| d.index() as u64 + 1) << 6)
            | wanted
                .iter()
                .fold(0, |bits, on| (bits << 1) | u64::from(*on));
        if top.cards_shown == Some(key) {
            return;
        }
        top.cards_shown = Some(key);
        let (reading, snapshot) = monitor
            .as_ref()
            .map_or_else(|| (1, Default::default()), |m| m.now());
        let mut input = monitor::input(&snapshot, wanted);
        if tracking {
            input.batteries = crate::batteries::rows(prefs);
        }
        if let Some(detail) = detail {
            let (title, rows) = system::rows(detail, &input);
            // The feature behind an open list was uninstalled.
            if rows.is_empty() && reading > 0 {
                top.ui.set_system_detail(None);
            } else {
                top.ui.set_rows(&title, &rows);
            }
        }
        // Nothing read yet: the tab says it is reading.
        let cards = if reading == 0 {
            Vec::new()
        } else {
            system::cards(&input)
        };
        top.ui.set_cards(&cards);
    }

    /// The Today tab while Scratchpad is installed: redrawn when the notes
    /// or tasks change, and each minute for the times shown. A task coming
    /// due chimes and takes the resting pill; true while one does.
    fn show_today(&mut self, now: Instant) -> bool {
        let (installed, dir, (board, carry), (evening_on, glance_on), (chime, clear_days)) = {
            let runtime = self.runtime.borrow();
            let ws = &runtime.settings().workspace;
            (
                runtime.settings().is_installed(Feature::Scratchpad),
                runtime.data_root().to_path_buf(),
                (ws.board, ws.carry_over),
                (ws.carry_over && ws.evening_prompt, ws.morning_glance),
                (ws.chime, ws.clear_after_days),
            )
        };
        let Some(top) = self.top.as_mut() else {
            return false;
        };
        top.ui.set_today_on(installed);
        if !installed {
            top.today_shown = None;
            if top.reminder.take().is_some() {
                top.ui.set_reminder("");
            }
            return false;
        }
        let clock = crate::workspace::now();
        // Old notes are cleared once a day, the first time on start.
        if self.extras.expired_day.get() != Some(clock.today()) {
            self.extras.expired_day.set(Some(clock.today()));
            crate::workspace::with(&dir, |ws| {
                if ws.notes.expire(clear_days, clock.unix) {
                    ws.notes_changed();
                }
            });
        }
        let due = crate::workspace::with(&dir, |ws| {
            let due = ws.tasks.take_due(clock);
            if !due.is_empty() {
                ws.tasks_changed();
            }
            due
        });
        if let Some(task) = due.last() {
            if chime {
                zeta_win::sound::alarm();
            }
            let text = if due.len() > 1 {
                format!("{} and {} more", task.title, due.len() - 1)
            } else {
                task.title.clone()
            };
            top.ui.set_reminder_icon(BELL);
            top.ui.set_reminder(&text);
            top.reminder = Some((text, now));
            self.extras.pill.set(0);
            if !top.presence.is_open() {
                top.ui.set_tab(Tab::Workspace);
            }
        }
        if top.reminder.is_none() && !top.presence.is_open() {
            let today = clock.today();
            let mut said = None;
            if evening_on && glance::should_prompt(self.extras.evening_day.get(), clock, usize::MAX)
            {
                let left =
                    crate::workspace::with(&dir, |ws| glance::left_today(&ws.tasks, clock).count());
                if glance::should_prompt(None, clock, left) {
                    self.extras.evening_day.set(Some(today));
                    said = Some((format!("Move {left} to tomorrow?"), MOVE_ON, 1));
                }
            }
            if said.is_none()
                && glance_on
                && let Some(idle) = zeta_win::idle_ms()
                && glance::should_glance(self.extras.glance_day.get(), clock, idle)
            {
                self.extras.glance_day.set(Some(today));
                let events = occurrences(clock, today, today.add_days(1));
                let text = crate::workspace::with(&dir, |ws| {
                    glance::glance_text(&ws.tasks, &events, clock)
                });
                said = text.map(|text| (text, SUN, 2));
            }
            if let Some((text, glyph, kind)) = said {
                top.ui.set_reminder_icon(glyph);
                top.ui.set_reminder(&text);
                top.reminder = Some((text, now));
                self.extras.pill.set(kind);
            }
        }
        let shown_for = if self.extras.pill.get() == 2 {
            GLANCE_SHOWN
        } else {
            REMINDER_SHOWN
        };
        let cleared = self.extras.clear_pill.take();
        if let Some((_, since)) = &top.reminder
            && (cleared || top.presence.is_open() || now.duration_since(*since) >= shown_for)
        {
            top.reminder = None;
            top.ui.set_reminder("");
            self.extras.pill.set(0);
        }
        let reminding = top.reminder.is_some();
        let expired = self
            .extras
            .undo
            .borrow()
            .as_ref()
            .is_some_and(|(_, at)| now.duration_since(*at) >= UNDO_SHOWN);
        if expired {
            self.extras.undo.borrow_mut().take();
            top.ui.set_undo("");
        }
        let now = clock;
        let calendars = crate::calendar::with(|c| c.generation());
        let shown = (
            crate::workspace::generation(),
            calendars.unwrap_or(0),
            now.unix / 60,
        );
        let day = now.today().add_days(self.extras.day.get());
        let tab = self.extras.today_tab.get();
        let shown_view = top.ui.workspace_view_shown();
        let look = (
            board,
            carry,
            self.extras.day.get(),
            tab,
            shown_view,
            self.extras.cal.borrow().generation,
        );
        if top.today_shown == Some(shown) && top.board_shown == Some(look) {
            return reminding;
        }
        let (view, tiles, trash) = crate::workspace::with(&dir, |ws| {
            let view = today::view(&ws.tasks, &ws.notes, day, now, carry, ws.save_failed, tab);
            let tiles: Vec<NoteTileView> = ws
                .notes
                .pads
                .iter()
                .map(|pad| NoteTileView::new(pad, now.unix))
                .collect();
            let trash: Vec<(u64, String, String)> = ws
                .notes
                .trash
                .iter()
                .rev()
                .take(6)
                .map(|t| {
                    (
                        t.pad.id,
                        t.pad.name.clone(),
                        workspace_grid::ago(t.deleted, now.unix),
                    )
                })
                .collect();
            (view, tiles, trash)
        });
        let mut view = view;
        if calendars.is_some() {
            let (from, to) = (now.unix_at(day, 0), now.unix_at(day.add_days(1), 0));
            view.events =
                crate::calendar::with(|c| today::event_rows(&c.between(from, to, now), now))
                    .unwrap_or_default();
        }
        let event = calendars.and_then(|_| {
            let (from, to) = today::calendar_window(now);
            crate::calendar::with(|c| today::next_event(&c.between(from, to, now), now)).flatten()
        });
        let mut items: Vec<Tile> = Vec::new();
        if event.is_some() {
            items.push(Tile::Event);
        }
        items.extend(tiles.iter().enumerate().map(|(i, t)| Tile::Note(i, t.size)));
        let placed = workspace_grid::pack(&items, board);
        top.ui.set_workspace(&view, &tiles, event.as_ref(), &placed);
        if shown_view == 2 {
            let panel = self.runtime.borrow().settings().workspace.day_panel;
            let shown = calendar_shown(&dir, &self.extras, now, calendars.is_some(), panel);
            top.ui.set_calendar(&shown);
        }
        if shown_view == 1 {
            let today = now.today();
            let (from, to) = (
                now.unix_at(today, 0),
                now.unix_at(today.add_days(today::WEEK_DAYS), 0),
            );
            let occurrences = calendars
                .and_then(|_| crate::calendar::with(|c| c.between(from, to, now)))
                .unwrap_or_default();
            let week = crate::workspace::with(&dir, |ws| {
                today::week_view(&ws.tasks, &ws.notes, &occurrences, now, carry)
            });
            top.ui.set_week(&week);
        }
        top.ui.set_board(board);
        top.ui.set_trash(&trash);
        *self.extras.placed.borrow_mut() = placed;
        top.board_shown = Some(look);
        // Loading may have moved the generation.
        top.today_shown = Some((crate::workspace::generation(), shown.1, shown.2));
        reminding
    }

    /// True while a Today field holds the keyboard; ends once the island
    /// loses it (a click elsewhere).
    fn keep_typing(&mut self, now: Instant) -> bool {
        let Some(since) = self.extras.typing.get() else {
            return false;
        };
        let focused = self.top.as_ref().is_some_and(|top| top.ui.has_focus());
        // Focus arrives a beat after asking for it.
        if !focused && now.duration_since(since) > TYPING_GRACE {
            self.extras.typing.set(None);
            self.extras.typed_from.set(None);
            return false;
        }
        true
    }

    /// Read the coding agents' logs while the feature is installed.
    fn show_agents(&mut self) {
        let (installed, root) = {
            let runtime = self.runtime.borrow();
            (
                runtime.settings().is_installed(Feature::NotchAgents),
                runtime.data_root().to_path_buf(),
            )
        };
        let mut slot = self.extras.agents.borrow_mut();
        if !installed {
            if let Some(agents) = slot.take() {
                agents.forget();
            }
            if let Some(top) = self.top.as_mut() {
                top.ui.set_agents_on(false);
                top.agents_shown = None;
            }
            return;
        }
        let agents = slot.get_or_insert_with(|| crate::agents::Agents::start(root));
        let Some(top) = self.top.as_mut() else {
            return;
        };
        top.ui.set_agents_on(true);
        let version = agents.version();
        if top.agents_shown != Some(version) {
            top.agents_shown = Some(version);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64);
            top.ui.set_agents(agents.summary().as_ref(), now);
        }
    }

    /// Show the Screen time log while the feature is installed. The log is
    /// only copied while its tab is open, and when it or the day changed.
    fn show_usage(&mut self) {
        let (installed, skip) = {
            let runtime = self.runtime.borrow();
            let settings = runtime.settings();
            (
                settings.is_installed(Feature::ScreenTime),
                settings.screen_time.skip.clone(),
            )
        };
        let Some(top) = self.top.as_mut() else {
            return;
        };
        top.ui.set_usage_on(installed);
        if !installed {
            top.usage_shown = None;
            return;
        }
        if top.hidden || top.ui.tab() != Tab::ScreenTime {
            return;
        }
        let now = (crate::screen_time::version(), crate::screen_time::today());
        if top.usage_shown != Some(now) {
            top.usage_shown = Some(now);
            top.ui.set_usage(&crate::screen_time::shown(&skip), now.1);
        }
    }

    /// Watch the Downloads folder while the feature is installed and show
    /// what changed; true while something downloads.
    fn show_downloads(&mut self) -> bool {
        let installed = self
            .runtime
            .borrow()
            .settings()
            .is_installed(Feature::NotchDownloads);
        let mut slot = self.extras.downloads.borrow_mut();
        if !installed {
            *slot = None;
            self.extras.files.borrow_mut().clear();
            if let Some(top) = self.top.as_mut() {
                top.ui.set_downloads_on(false);
                top.files_shown = None;
                top.fetching = false;
            }
            return false;
        }
        let watcher = slot.get_or_insert_with(Watcher::start);
        let Some(top) = self.top.as_mut() else {
            return false;
        };
        top.ui.set_downloads_on(true);
        let count = watcher.count();
        if top.files_shown != Some(count) {
            top.files_shown = Some(count);
            let status = watcher.now();
            let active: Vec<DownloadInput> = status
                .downloads
                .iter()
                .map(|d| DownloadInput {
                    name: d.name.clone(),
                    bytes: d.bytes,
                    rate: d.rate,
                    stalled: d.stalled,
                    app: d.app.clone(),
                })
                .collect();
            let saved: Vec<SavedInput> = status
                .saved
                .iter()
                .map(|s| SavedInput {
                    name: s.name.clone(),
                    bytes: s.bytes,
                    new: s.new,
                })
                .collect();
            *self.extras.files.borrow_mut() = status
                .downloads
                .iter()
                .map(|d| d.path.clone())
                .chain(status.saved.iter().map(|s| s.path.clone()))
                .collect();
            let pill = downloads::pill(&active);
            top.fetching = pill.is_some();
            top.ui.set_downloads(
                // Not looked yet: not a folder that can't be read.
                count == 0 || status.folder.is_some(),
                &downloads::rows(&active, &saved),
                pill.as_deref(),
            );
        }
        top.fetching
    }

    /// Read the mixer while its tab is open, and show what changed.
    fn show_mixer(&mut self, installed: bool, mic_muted: bool) {
        let mut slot = self.extras.mixer.borrow_mut();
        if !installed {
            *slot = None;
            return;
        }
        let mixer = slot.get_or_insert_with(Mixer::start);
        let Some(top) = self.top.as_mut() else {
            return;
        };
        let looking = !top.hidden && top.ui.tab() == Tab::Mixer;
        mixer.watch(looking);
        if !looking {
            return;
        }
        let (reading, desk) = mixer.now();
        // The mic's mark follows mic mute at once, before the next reading.
        let key = reading * 2 + u64::from(mic_muted);
        if top.mixer_shown == Some(key) {
            return;
        }
        top.mixer_shown = Some(key);
        let fixed =
            |key: &str, name: &str, level: Option<volume::Level>, muted: bool| ChannelView {
                key: key.into(),
                name: name.into(),
                level: level.map(|l| l.volume),
                muted: muted || level.is_some_and(|l| l.muted),
                peak: 0.0,
                playing: true,
            };
        let output = fixed("", "Output", desk.output, false);
        let mic = fixed("mic", "Mic", desk.mic, mic_muted);
        let apps: Vec<ChannelView> = desk
            .apps
            .iter()
            .map(|app| ChannelView {
                key: app.key.clone(),
                name: app.name.clone(),
                level: Some(app.volume),
                muted: app.muted,
                peak: app.peak,
                playing: app.active,
            })
            .collect();
        top.ui.set_mixer(&output, &mic, &apps);
    }

    /// What the open lyrics show for the song playing now, asking the
    /// service when the user has allowed it; None while they are closed.
    fn lyrics_now(
        &mut self,
        open: bool,
        online: bool,
        music: Option<&MusicView>,
        now: Instant,
    ) -> Option<(Option<Song>, LyricsState, Option<usize>)> {
        if !open {
            return None;
        }
        let shown = music?;
        let (playing, _) = self.music.as_ref()?;
        let track = Track {
            title: playing.title.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
            duration_ms: playing.duration_ms,
        };
        if !online {
            return Some((None, LyricsState::AskFirst, None));
        }
        if !track.is_searchable() {
            return Some((None, LyricsState::Unsearchable, None));
        }
        let song = Song::of(&track);
        if self.extras.lyrics_retry.take() {
            self.lyrics_asked = None;
            self.lyrics_kept.retain(|(kept, _)| *kept != song);
        }
        if kept(&self.lyrics_kept, &song).is_none() {
            let seen = match &self.lyrics_seen {
                Some((seen, since)) if *seen == song => *since,
                _ => {
                    self.lyrics_seen = Some((song.clone(), now));
                    self.lyrics_kept
                        .retain(|(_, found)| *found != Found::Failed);
                    now
                }
            };
            let service = self.lyrics.get_or_insert_with(LyricsService::start);
            let asked = self.lyrics_asked.as_ref().filter(|(s, _)| *s == song);
            match asked {
                None if now.duration_since(seen) >= LYRICS_SETTLE => {
                    let ticket = service.ask(track);
                    self.lyrics_asked = Some((song.clone(), ticket));
                }
                None => {}
                Some((_, ticket)) => {
                    if let Some(found) = service.answer(*ticket) {
                        self.lyrics_asked = None;
                        self.lyrics_kept.push((song.clone(), found));
                        if self.lyrics_kept.len() > LYRICS_KEPT {
                            self.lyrics_kept.remove(0);
                        }
                    }
                }
            }
        }
        // A little ahead, so a line lights as it starts rather than after.
        let at = shown.position_ms + LYRICS_LEAD_MS;
        let (state, current) = match kept(&self.lyrics_kept, &song) {
            None => (LyricsState::Looking, None),
            Some(Found::Lyrics(Lyrics::Synced(lines))) => {
                (LyricsState::Timed, zeta_lyrics::current(lines, at))
            }
            Some(Found::Lyrics(Lyrics::Plain(_))) => (LyricsState::Plain, None),
            Some(Found::Lyrics(Lyrics::Instrumental)) => (LyricsState::Instrumental, None),
            Some(Found::Nothing) => (LyricsState::NoneFound, None),
            Some(Found::Failed) => (LyricsState::Failed, None),
        };
        Some((Some(song), state, current))
    }

    fn take_seek(&mut self, now: Instant) {
        let Some(fraction) = self.extras.seek.take() else {
            return;
        };
        let Some((playing, _)) = self.music.as_ref() else {
            return;
        };
        let ms = (f64::from(fraction) * playing.duration_ms as f64) as u64;
        if let Some(media) = self.extras.media.borrow().as_ref() {
            media.send(Command::Seek(ms));
        }
        self.sought = Some((ms, now));
        self.music_gen += 1;
    }

    /// What the Music tab shows now, its clock run on since the sample.
    /// The resting bars' heights while something plays, from how loud the
    /// output is; nothing when Windows will not say.
    fn beat_now(&mut self, playing: bool, now: Instant) -> Option<[f32; BARS]> {
        if !playing {
            (self.meter, self.meter_at, self.beat_at) = (None, None, None);
            return None;
        }
        if self
            .meter_at
            .is_none_or(|at| now.duration_since(at) >= METER_REOPEN)
        {
            self.meter_at = Some(now);
            self.meter = zeta_win::mixer::Meter::open().ok();
        }
        let peak = self.meter.as_ref()?.peak();
        let dt = self
            .beat_at
            .map_or(0.0, |at| now.duration_since(at).as_secs_f32());
        self.beat_at = Some(now);
        Some(self.beat.feed(peak, dt))
    }

    fn music_view(&self, now: Instant) -> Option<MusicView> {
        let (playing, sampled) = self.music.as_ref()?;
        let (from, since) = match self.sought {
            Some((ms, at)) if now.duration_since(at) < SEEK_HOLD => (ms, now.duration_since(at)),
            _ => (playing.position_ms, now.duration_since(*sampled)),
        };
        let since = since.as_millis() as u64;
        Some(MusicView {
            title: playing.title.clone(),
            artist: playing.artist.clone(),
            app: playing.app.clone(),
            playing: playing.playing,
            can_previous: playing.can_previous,
            can_next: playing.can_next,
            can_seek: playing.can_seek,
            shuffle: playing.shuffle,
            volume: playing.volume.map(|level| level.volume),
            muted: playing.volume.is_some_and(|level| level.muted),
            switchable: playing.sources > 1,
            outputs: playing
                .outputs
                .iter()
                .filter(|_| {
                    self.runtime
                        .borrow()
                        .settings()
                        .is_installed(Feature::SoundOutputSwitcher)
                })
                .map(|device| OutputView {
                    id: device.id.clone(),
                    name: device.name.clone(),
                    current: device.current,
                    headphones: zeta_win::outputs::is_headphones(&device.name),
                })
                .collect(),
            repeat: playing.repeat.map(|mode| match mode {
                Repeat::Off => RepeatView::Off,
                Repeat::All => RepeatView::All,
                Repeat::One => RepeatView::One,
            }),
            position_ms: music::position_now(from, playing.duration_ms, playing.playing, since),
            duration_ms: playing.duration_ms,
            art: self.art.clone(),
        })
    }

    /// The Clipboard tab's rows for its search and pinned switch, when
    /// they changed.
    fn collect_clips(&mut self) {
        self.extras.clips_stale.set(false);
        let (query, pinned_only) = self
            .top
            .as_ref()
            .map(|top| (top.ui.clip_query(), top.ui.clip_pinned_only()))
            .unwrap_or_default();
        let runtime = self.runtime.borrow();
        let images = runtime.clipboard_images_dir();
        let (shown, views, signature) = match runtime.history() {
            Some(history) => crate::island_clips::rows(
                history,
                &query,
                pinned_only,
                unix_now(),
                &images,
                &mut self.clip_thumbs,
            ),
            None => Default::default(),
        };
        drop(runtime);
        if signature != self.clip_signature {
            self.clip_signature = signature;
            self.clip_views = views;
            *self.extras.clips.borrow_mut() = shown;
            self.clips_gen += 1;
        }
    }

    /// Files dropped on either window go on the shelf; the window that took
    /// them opens to show them.
    fn take_drops(&mut self, t_ms: u64) {
        let now = unix_now();
        let (drops_on, root) = {
            let runtime = self.runtime.borrow();
            (
                runtime.settings().is_installed(Feature::Scratchpad)
                    && runtime.settings().workspace.drops,
                runtime.data_root().to_path_buf(),
            )
        };
        let titled: Vec<(String, String)> = self
            .titles
            .lock()
            .map(|mut ready| ready.drain(..).collect())
            .unwrap_or_default();
        if !titled.is_empty() {
            give_titles(&root, &titled);
        }
        let ready: Vec<(String, Vec<u8>)> = self
            .fetched
            .lock()
            .map(|mut ready| ready.drain(..).collect())
            .unwrap_or_default();
        if !ready.is_empty() {
            let kept_dir = kept_dir(&self.runtime.borrow());
            let paths = keep_all(&kept_dir, ready);
            self.runtime
                .borrow_mut()
                .shelf_edit(|shelf| shelf.add_paths(&paths, now) > 0);
            if let Some(top) = self.top.as_mut() {
                top.presence.open_now(t_ms);
            }
        }
        for surface in [self.top.as_mut(), self.popup.as_mut()]
            .into_iter()
            .flatten()
        {
            let drops: Vec<Dropped> = surface.dropped.borrow_mut().drain(..).collect();
            let (to_note, drops): (Vec<Dropped>, Vec<Dropped>) = drops
                .into_iter()
                .partition(|d| drops_on && matches!(d, Dropped::Text(_)));
            if !to_note.is_empty() {
                drop_to_note(&root, to_note, &self.titles);
                surface.presence.open_now(t_ms);
            }
            if drops.is_empty() {
                continue;
            }
            let kept_dir = kept_dir(&self.runtime.borrow());
            let paths: Vec<PathBuf> = drops
                .into_iter()
                .flat_map(|what| store(&kept_dir, what, &self.fetched))
                .collect();
            self.runtime
                .borrow_mut()
                .shelf_edit(|shelf| shelf.add_paths(&paths, now) > 0);
            surface.presence.open_now(t_ms);
        }
    }
}

/// Where the shelf keeps what it made files of itself.
fn kept_dir(runtime: &Runtime) -> PathBuf {
    runtime.data_root().join("shelf-drops")
}

/// Page titles for dropped links: (address, title).
type Titles = std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>;
const TITLE_MAX: u32 = 2 << 20;
const TITLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Text dropped on the island goes to the Drops note, one line
/// each; a lone https address has its page title looked up.
fn drop_to_note(dir: &std::path::Path, drops: Vec<Dropped>, titles: &Titles) {
    use zeta_workspace::drops;
    let now = crate::workspace::now().unix;
    crate::workspace::with(dir, |ws| {
        let id = ws.notes.drops_pad(now);
        let mut text = ws.notes.get(id).map(|p| p.text.clone()).unwrap_or_default();
        for dropped in drops {
            let (Dropped::Text(raw) | Dropped::Link(raw)) = dropped else {
                continue;
            };
            let raw = raw.trim();
            if raw.is_empty() {
                continue;
            }
            text = drops::append(&text, &drops::line(raw));
            if raw.starts_with("https://") && !raw.contains(char::is_whitespace) {
                fetch_title(raw.to_string(), titles.clone());
            }
        }
        if ws.notes.set_text(id, &text, now) {
            ws.notes_changed();
        }
    });
}

/// Put fetched titles on their links' lines in the Drops note.
fn give_titles(dir: &std::path::Path, titled: &[(String, String)]) {
    use zeta_workspace::drops;
    let now = crate::workspace::now().unix;
    crate::workspace::with(dir, |ws| {
        let Some(pad) = ws.notes.pads.iter().find(|p| p.drops) else {
            return;
        };
        let (id, mut text) = (pad.id, pad.text.clone());
        let mut changed = false;
        for (url, title) in titled {
            if let Some(next) = drops::titled(&text, url, title) {
                text = next;
                changed = true;
            }
        }
        if changed && ws.notes.set_text(id, &text, now) {
            ws.notes_changed();
        }
    });
}

/// Look a page's title up on a worker; only the host is ever logged.
fn fetch_title(url: String, titles: Titles) {
    let work = move || {
        zeta_win::web::init_thread();
        match zeta_win::web::get_bytes(&url, TITLE_MAX, TITLE_TIMEOUT) {
            Ok(Some(bytes)) => {
                let html = String::from_utf8_lossy(&bytes);
                if let Some(title) = zeta_workspace::drops::page_title(&html)
                    && let Ok(mut ready) = titles.lock()
                {
                    ready.push((url, title));
                }
            }
            Ok(None) => {}
            Err(err) => elog!(
                "drops: title for {} failed: {err}",
                crate::calendar::host(&url)
            ),
        }
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-title".into())
        .spawn(work)
    {
        elog!("drops: cannot look the title up: {err}");
    }
}

/// Files made from fetched pictures, for the next beat to put on the shelf.
type Fetched = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

const PICTURE_MAX: u32 = 50 << 20;
const PICTURE_TIMEOUT: Duration = Duration::from_secs(20);

/// Paths for what was dropped: files as they are, everything else saved as a
/// file in `dir` first. A picture known only by its address is fetched in
/// the background and lands in `fetched`.
fn store(dir: &std::path::Path, what: Dropped, fetched: &Fetched) -> Vec<PathBuf> {
    use zeta_shelf::keep;
    let made: Vec<(String, Vec<u8>)> = match what {
        Dropped::Files(paths) => return paths,
        Dropped::Virtual(files) => files.into_iter().map(|f| (f.name, f.bytes)).collect(),
        Dropped::WebPicture { src, link } => match inline_picture(&src) {
            Some(file) => vec![file],
            None => {
                fetch_picture(src, link, fetched.clone());
                return Vec::new();
            }
        },
        Dropped::Link(url) if keep::is_web_link(&url) => vec![keep::link_file(&url, None)],
        Dropped::Link(text) => vec![keep::text_file(&text)],
        Dropped::Text(text) => vec![keep::text_file(&text)],
    };
    keep_all(dir, made)
}

/// A `data:` picture, read where it is.
fn inline_picture(src: &str) -> Option<(String, Vec<u8>)> {
    use zeta_shelf::picture;
    let bytes = picture::data_url(src)?;
    let extension = picture::sniff(&bytes)?;
    Some((picture::file_name(src, extension), bytes))
}

/// Fetch a dragged picture from where the page showed it; keep the link
/// instead when that fails or the reply is not a picture.
fn fetch_picture(src: String, link: Option<String>, fetched: Fetched) {
    use zeta_shelf::{keep, picture};
    let work = move || {
        zeta_win::web::init_thread();
        let file = match zeta_win::web::get_bytes(&src, PICTURE_MAX, PICTURE_TIMEOUT) {
            Ok(Some(bytes)) => {
                picture::sniff(&bytes).map(|extension| (picture::file_name(&src, extension), bytes))
            }
            Ok(None) => None,
            Err(err) => {
                elog!("shelf: picture fetch failed: {err}");
                None
            }
        };
        let file = file.unwrap_or_else(|| {
            let link = link.filter(|l| keep::is_web_link(l)).unwrap_or(src);
            keep::link_file(&link, None)
        });
        if let Ok(mut ready) = fetched.lock() {
            ready.push(file);
        }
    };
    if let Err(err) = std::thread::Builder::new()
        .name("zeta-picture".into())
        .spawn(work)
    {
        elog!("shelf: cannot fetch the picture: {err}");
    }
}

fn keep_all(dir: &std::path::Path, made: Vec<(String, Vec<u8>)>) -> Vec<PathBuf> {
    use zeta_shelf::keep;
    made.into_iter()
        .filter_map(|(name, bytes)| match keep::keep(dir, &name, &bytes) {
            Ok(path) => Some(path),
            Err(err) => {
                elog!("shelf: cannot keep {name}: {err}");
                None
            }
        })
        .collect()
}

/// Delete files the shelf made itself once their items are gone.
fn forget(dir: &std::path::Path, paths: &[PathBuf]) {
    for path in paths {
        if zeta_shelf::keep::is_kept(path, dir) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A song as lyrics see it: its length may arrive late or keep changing,
/// so it is not part of what makes it the same song.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Song {
    title: String,
    artist: String,
    album: String,
}

impl Song {
    fn of(track: &Track) -> Self {
        Self {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
        }
    }
}

/// The answer kept for this song.
fn kept<'a>(answers: &'a [(Song, Found)], song: &Song) -> Option<&'a Found> {
    answers
        .iter()
        .rev()
        .find(|(kept, _)| kept == song)
        .map(|(_, found)| found)
}

/// The lines of what was found.
fn lyric_lines(found: Option<&Found>) -> Vec<String> {
    match found {
        Some(Found::Lyrics(Lyrics::Synced(lines))) => {
            lines.iter().map(|line| line.text.clone()).collect()
        }
        Some(Found::Lyrics(Lyrics::Plain(lines))) => lines.clone(),
        _ => Vec::new(),
    }
}

/// The timer as the island shows it now.
fn timer_view(timer: &zeta_timer::Timer, now_ms: i64) -> TimerView {
    use zeta_timer::{Mode, Run};
    TimerView {
        state: match timer.run {
            Run::Idle => TimerState::Idle,
            Run::Running { .. } => TimerState::Running,
            Run::Paused { .. } => TimerState::Paused,
            Run::Finished => TimerState::Finished,
        },
        mode: match timer.mode {
            Mode::Timer => TimerMode::Timer,
            Mode::Focus => TimerMode::Focus,
            Mode::Stopwatch => TimerMode::Stopwatch,
        },
        minutes: timer.minutes,
        label: timer.label(),
        clock: timer.clock(now_ms),
        // A thousandth is finer than the bar can show, and keeps the view
        // from changing (and being pushed again) on every beat.
        progress: (timer.progress(now_ms) * 1000.0).round() / 1000.0,
        next_label: timer.next_label().into(),
    }
}

/// Wall-clock milliseconds, what the timer runs on.
fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn hwnd_of(window: &slint::Window) -> Option<zeta_win::HWND> {
    use zeta_ui::slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    window
        .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(zeta_win::HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        })
        .flatten()
}

/// The Today tab's cards: tasks and notes go to the shared Workspace; a
/// field that is clicked takes the keyboard for the island.
fn wire_today(ui: &Rc<IslandUi>, runtime: &Rc<RefCell<Runtime>>, extras: &Rc<Extras>) {
    let dir = runtime.borrow().data_root().to_path_buf();
    let (at, window) = (dir.clone(), Rc::downgrade(ui));
    let shown = extras.clone();
    ui.on_task_add(move |text| {
        let now = crate::workspace::now();
        let day = now.today().add_days(shown.day.get());
        crate::workspace::with(&at, |ws| {
            if ws.tasks.add_on(&text, Some(day), now).is_some() {
                ws.tasks_changed();
            }
        });
        if let Some(ui) = window.upgrade() {
            ui.set_hint("", false);
        }
    });
    let window = Rc::downgrade(ui);
    ui.on_task_typed(move |text| {
        if let Some(ui) = window.upgrade() {
            let (hint, bell) = today::hint(&text, crate::workspace::now());
            ui.set_hint(&hint, bell);
        }
    });
    let (at, keep) = (dir.clone(), extras.clone());
    ui.on_today(move |event| today_event(&at, &keep, event));
    let (at, keep, window, settings) = (
        dir.clone(),
        extras.clone(),
        Rc::downgrade(ui),
        runtime.clone(),
    );
    ui.on_calendar(move |event| {
        let Some(ui) = window.upgrade() else { return };
        calendar_event(&ui, &at, &keep, &settings, event);
    });
    let (at, keep, window) = (dir.clone(), extras.clone(), Rc::downgrade(ui));
    let (open_at, open_keep, open_window) = (dir.clone(), extras.clone(), Rc::downgrade(ui));
    ui.on_search(
        move |query| {
            let Some(ui) = window.upgrade() else { return };
            search_changed(&ui, &at, &keep, &query);
        },
        move |i| {
            let Some(ui) = open_window.upgrade() else {
                return;
            };
            search_open(&ui, &open_at, &open_keep, i);
        },
    );
    let (at, keep) = (dir.clone(), extras.clone());
    ui.on_pill(move || match keep.pill.get() {
        1 => {
            let now = crate::workspace::now();
            let tomorrow = now.today().add_days(1);
            crate::workspace::with(&at, |ws| {
                let left: Vec<u64> = glance::left_today(&ws.tasks, now).map(|t| t.id).collect();
                let mut moved = false;
                for id in left {
                    moved |= ws.tasks.set_day(id, Some(tomorrow), now);
                }
                if moved {
                    ws.tasks_changed();
                }
            });
            keep.clear_pill.set(true);
        }
        _ => keep.open_island.set(true),
    });
    let (at, keep, gone) = (dir.clone(), extras.clone(), extras.clone());
    ui.on_capture(
        move |text| {
            crate::capture::save(&at, &text);
            if !keep.capture_stays.take() {
                give_keys_back(&keep);
                keep.close_island.set(true);
            }
        },
        move || {
            if !gone.capture_stays.take() {
                give_keys_back(&gone);
                gone.close_island.set(true);
            }
        },
    );
    let (to, add_at) = (dir.clone(), dir.clone());
    ui.on_week(
        move |id, column| {
            let now = crate::workspace::now();
            let day = column
                .checked_sub(1)
                .map(|i| now.today().add_days(i as i64));
            crate::workspace::with(&to, |ws| {
                if ws.tasks.set_day(id, day, now) {
                    ws.tasks_changed();
                }
            });
        },
        move |column, text| {
            let now = crate::workspace::now();
            let day = column
                .checked_sub(1)
                .map(|i| now.today().add_days(i as i64));
            crate::workspace::with(&add_at, |ws| {
                let Some(id) = ws.tasks.add_on(&text, day.or(Some(now.today())), now) else {
                    return;
                };
                if day.is_none() {
                    ws.tasks.set_day(id, None, now);
                }
                ws.tasks_changed();
            });
        },
    );
    let at = dir.clone();
    ui.on_task_toggle(move |id| {
        crate::workspace::with(&at, |ws| {
            if ws.tasks.toggle(id, crate::workspace::now()) {
                ws.tasks_changed();
            }
        });
    });
    let (at, window, keep) = (dir.clone(), Rc::downgrade(ui), extras.clone());
    ui.on_task_remove(move |id| {
        let removed = crate::workspace::with(&at, |ws| {
            let task = ws.tasks.get(id).cloned();
            if ws.tasks.remove(id) {
                ws.tasks_changed();
            }
            task
        });
        if let (Some(task), Some(ui)) = (removed, window.upgrade()) {
            ui.set_undo(&format!("Deleted \u{201c}{}\u{201d}", short(&task.title)));
            *keep.undo.borrow_mut() = Some((Undo::Task(task), Instant::now()));
        }
    });
    let (at, window, keep, settings) = (
        dir.clone(),
        Rc::downgrade(ui),
        extras.clone(),
        runtime.clone(),
    );
    ui.on_note_change(move |change| {
        let Some(ui) = window.upgrade() else { return };
        note_change(&ui, &at, &keep, &settings, change);
    });
    let (at, window, keep) = (dir.clone(), Rc::downgrade(ui), extras.clone());
    ui.on_open_note(move |id| {
        let Some(ui) = window.upgrade() else { return };
        ui.set_editor_still(false);
        open_editor(&ui, &at, &keep, Some(id));
    });
    let (window, keep) = (Rc::downgrade(ui), extras.clone());
    ui.on_editor(move |event| {
        let Some(ui) = window.upgrade() else { return };
        editor_event(&ui, &dir, &keep, event);
    });
    let (window, keys) = (Rc::downgrade(ui), extras.clone());
    ui.on_wants_keys(move || {
        if let Some(ui) = window.upgrade() {
            take_keys(&ui, &keys);
        }
    });
    let keys = extras.clone();
    ui.on_keys_done(move || give_keys_back(&keys));
}

/// Days of events search looks through, either side of today.
const SEARCH_BACK: i64 = 60;
const SEARCH_AHEAD: i64 = 365;

fn search_changed(ui: &IslandUi, dir: &std::path::Path, extras: &Extras, query: &str) {
    let now = crate::workspace::now();
    let today = now.today();
    let events = occurrences(
        now,
        today.add_days(-SEARCH_BACK),
        today.add_days(SEARCH_AHEAD),
    );
    let hits = crate::workspace::with(dir, |ws| {
        zeta_workspace::search::find(query, &ws.notes, &ws.tasks, &events)
    });
    ui.set_search_hits(&zeta_ui::island::search_rows(&hits, now));
    *extras.hits.borrow_mut() = hits;
}

/// A hit opened: a note in the editor, a task on its day in Today, an event
/// on its day in the Calendar.
fn search_open(ui: &IslandUi, dir: &std::path::Path, extras: &Extras, i: usize) {
    use zeta_workspace::search::Kind;
    let Some(hit) = extras.hits.borrow().get(i).cloned() else {
        return;
    };
    let now = crate::workspace::now();
    let day = hit.when.map(|at| now.split(at).0);
    match hit.kind {
        Kind::Note => {
            ui.set_workspace_view(0);
            ui.set_editor_still(false);
            open_editor(ui, dir, extras, Some(hit.id));
        }
        Kind::Task => {
            ui.set_workspace_view(0);
            if let Some(day) = day {
                extras.day.set(day.days() - now.today().days());
            }
        }
        Kind::Event => {
            let mut cal = extras.cal.borrow_mut();
            if let Some(day) = day {
                cal.picked = Some(day);
                cal.month = Some((day.year, day.month));
            }
            cal.mode = 0;
            cal.generation = cal.generation.wrapping_add(1);
            ui.set_workspace_view(2);
        }
    }
}

/// Occurrences between two local days, `[from, to)`, from every feed.
fn occurrences(now: zeta_workspace::clock::Now, from: Date, to: Date) -> Vec<Occurrence> {
    crate::calendar::with(|c| c.between(now.unix_at(from, 0), now.unix_at(to, 0), now))
        .unwrap_or_default()
}

/// Build what the Calendar shows from its state.
fn calendar_shown(
    dir: &std::path::Path,
    extras: &Extras,
    now: zeta_workspace::clock::Now,
    feeds: bool,
    panel: bool,
) -> CalendarShown {
    let mut state = extras.cal.borrow_mut();
    let today = now.today();
    let picked = *state.picked.get_or_insert(today);
    let (year, month) = *state.month.get_or_insert((picked.year, picked.month));
    let mode = state.mode;
    let fetch = |from: Date, to: Date| {
        if feeds {
            occurrences(now, from, to)
        } else {
            Vec::new()
        }
    };
    let day_events = fetch(picked, picked.add_days(1));
    let mut shown = CalendarShown {
        mode,
        panel,
        day_title: zeta_workspace::clock::date_text(picked),
        ..CalendarShown::default()
    };
    crate::workspace::with(dir, |ws| {
        shown.rows = cal::day_view(picked, &day_events, &ws.tasks, now);
        match mode {
            1 => {
                let first = Date::new(year, month, 1);
                let start = first.add_days(-i64::from(first.weekday()));
                let events = fetch(start, start.add_days(42));
                let view = cal::month_view(year, month, picked, &events, &ws.tasks, now);
                shown.title = view.title;
                shown.cells = view.cells;
            }
            2 => {
                let events = fetch(Date::new(year, 1, 1), Date::new(year + 1, 1, 1));
                shown.months = cal::year_view(year, &events, &ws.tasks, now);
                shown.title = year.to_string();
            }
            _ => shown.title = zeta_workspace::clock::date_text(picked),
        }
    });
    // Rows line up with the day's events first, as day_view orders them.
    state.rows = shown
        .rows
        .iter()
        .map(|row| {
            row.task
                .is_none()
                .then(|| {
                    day_events
                        .iter()
                        .find(|o| Some(o.start) == row.start && o.title == row.title)
                        .cloned()
                })
                .flatten()
        })
        .collect();
    shown
}

/// The Calendar asked for another view, day or month, or a change.
fn calendar_event(
    ui: &IslandUi,
    dir: &std::path::Path,
    extras: &Extras,
    runtime: &Rc<RefCell<Runtime>>,
    event: CalEvent,
) {
    let now = crate::workspace::now();
    let today = now.today();
    let mut open_note = None;
    {
        let mut state = extras.cal.borrow_mut();
        let picked = state.picked.unwrap_or(today);
        let (year, month) = state.month.unwrap_or((picked.year, picked.month));
        let first = Date::new(year, month, 1);
        let cell = |i: usize| first.add_days(i as i64 - i64::from(first.weekday()));
        match event {
            CalEvent::Mode(mode) => state.mode = mode,
            CalEvent::Panel(on) => {
                runtime.borrow_mut().update(|s| s.workspace.day_panel = on);
            }
            CalEvent::Step(n) => match state.mode {
                0 => {
                    let day = picked.add_days(i64::from(n));
                    state.picked = Some(day);
                    state.month = Some((day.year, day.month));
                }
                2 => state.month = Some((year + n, month)),
                _ => state.month = Some(cal::step_month(year, month, n)),
            },
            CalEvent::Today => {
                state.picked = Some(today);
                state.month = Some((today.year, today.month));
            }
            CalEvent::Pick(i) => {
                let day = cell(i);
                state.picked = Some(day);
                state.month = Some((day.year, day.month));
            }
            CalEvent::OpenDay(i) => {
                let day = cell(i);
                state.picked = Some(day);
                state.month = Some((day.year, day.month));
                state.mode = 0;
            }
            CalEvent::OpenMonth(i) => {
                state.month = Some((year, i as u32 + 1));
                state.mode = 1;
            }
            CalEvent::Notes(i) => {
                if let Some(Some(o)) = state.rows.get(i) {
                    let (day, seconds) = now.split(o.start);
                    let when = if o.all_day {
                        zeta_workspace::clock::date_text(day)
                    } else {
                        format!(
                            "{} · {}",
                            zeta_workspace::clock::date_text(day),
                            zeta_workspace::clock::clock_text(seconds)
                        )
                    };
                    let template = Template::Meeting {
                        title: o.title.clone(),
                        when,
                        location: o.location.clone(),
                        key: format!("{}@{}", o.title, o.start),
                    };
                    open_note = crate::workspace::with(dir, |ws| {
                        let id = ws.notes.add_from(template, now.unix);
                        if id.is_some() {
                            ws.notes_changed();
                        }
                        id
                    });
                }
            }
            CalEvent::Add(text) => {
                crate::workspace::with(dir, |ws| {
                    if ws.tasks.add_on(&text, Some(picked), now).is_some() {
                        ws.tasks_changed();
                    }
                });
            }
        }
        state.generation = state.generation.wrapping_add(1);
    }
    if let Some(id) = open_note {
        ui.set_workspace_view(0);
        ui.set_editor_still(true);
        open_editor(ui, dir, extras, Some(id));
    }
}

/// The Today tile changed a task or the day it shows.
fn today_event(dir: &std::path::Path, extras: &Extras, event: TodayEvent) {
    let now = crate::workspace::now();
    let changed = |f: &dyn Fn(&mut zeta_workspace::tasks::TaskList) -> bool| {
        crate::workspace::with(dir, |ws| {
            if f(&mut ws.tasks) {
                ws.tasks_changed();
            }
        });
    };
    match event {
        TodayEvent::Edit(id, text) => changed(&|tasks| tasks.edit(id, &text, now)),
        TodayEvent::High(id, on) => changed(&|tasks| tasks.set_high(id, on)),
        TodayEvent::Move(id, kind) => {
            let day = match kind {
                0 => Some(now.today()),
                1 => Some(now.today().add_days(1)),
                2 => Some(now.today().add_days(7)),
                _ => None,
            };
            changed(&|tasks| tasks.set_day(id, day, now));
        }
        TodayEvent::Step(n) => extras.day.set(extras.day.get() + n),
        TodayEvent::Reorder(id, before) => {
            let day = now.today().add_days(extras.day.get());
            changed(&|tasks| tasks.place_before(id, before, day, now));
        }
        TodayEvent::Today => extras.day.set(0),
        TodayEvent::Tab(tab) => extras.today_tab.set(tab),
    }
}

/// Bring the island forward to type in, remembering the window that had
/// the keyboard.
fn take_keys(ui: &IslandUi, keys: &Extras) {
    if keys.typing.get().is_some() && ui.has_focus() {
        return;
    }
    if let Some(hwnd) = hwnd_of(ui.window()) {
        if keys.typing.get().is_none() {
            keys.typed_from
                .set(os::foreground_window().filter(|w| *w != hwnd));
        }
        keys.typing.set(Some(Instant::now()));
        fluent::bring_forward(hwnd);
    }
}

fn give_keys_back(keys: &Extras) {
    keys.typing.set(None);
    if let Some(before) = keys.typed_from.take() {
        fluent::bring_forward(before);
    }
}

/// Expand note `id`, or the last one used (a new one if there is none),
/// with the cursor at the end of its last line.
fn open_editor(ui: &IslandUi, dir: &std::path::Path, extras: &Extras, id: Option<u64>) {
    let now = crate::workspace::now().unix;
    let opened = crate::workspace::with(dir, |ws| {
        let id = match id.or_else(|| ws.notes.selected().map(|p| p.id)) {
            Some(id) => id,
            None => {
                let id = ws.notes.add_from(Template::Note, now)?;
                ws.notes_changed();
                id
            }
        };
        if ws.notes.select(id) {
            ws.notes_changed();
        }
        let pad = ws.notes.get(id)?;
        let lines = markdown::lines(&pad.text);
        let index = ws.notes.pads.iter().position(|p| p.id == id)?;
        let view = EditorView::new(pad, &lines, &ws.notes, now);
        Some((id, lines, view, index))
    });
    let Some((id, lines, view, index)) = opened else {
        return;
    };
    let last = lines.len().saturating_sub(1);
    ui.set_editor(Some((&view, index)), last, None);
    *extras.editing.borrow_mut() = Some((id, lines));
}

/// Save the open note's lines; redraw every row with the cursor on `row`,
/// `cursor` bytes in, when the rows themselves changed.
fn save_lines(
    ui: &IslandUi,
    dir: &std::path::Path,
    id: u64,
    lines: &[Line],
    redraw: Option<(usize, Option<usize>)>,
) -> Option<Vec<Line>> {
    let now = crate::workspace::now().unix;
    let shown = crate::workspace::with(dir, |ws| {
        if ws.notes.set_text(id, &markdown::join(lines), now) {
            ws.notes_changed();
        }
        // Linking may have marked or ticked lines.
        let pad = ws.notes.get(id)?;
        let stored = markdown::lines(&pad.text);
        let index = ws.notes.pads.iter().position(|p| p.id == id)?;
        Some((EditorView::new(pad, &stored, &ws.notes, now), index, stored))
    });
    let Some((view, index, stored)) = shown else {
        ui.set_editor(None, 0, None);
        return None;
    };
    match redraw {
        Some((row, cursor)) => ui.set_editor(Some((&view, index)), row, cursor),
        None => {
            ui.set_editor_meta(&view.meta, &view.name);
            for (row, line) in stored.iter().enumerate() {
                if lines.get(row) != Some(line) {
                    ui.set_editor_row(row, &editor::row(line));
                }
            }
        }
    }
    Some(stored)
}

fn editor_event(ui: &IslandUi, dir: &std::path::Path, extras: &Extras, event: EditorEvent) {
    let Some((id, lines)) = extras.editing.borrow().clone() else {
        return;
    };
    // Capture, drops and link titles write notes too: edit what is stored
    // now, not the copy taken when the editor opened.
    let stored = crate::workspace::with(dir, |ws| ws.notes.get(id).map(|p| p.text.clone()));
    let (lines, stale) = match stored {
        Some(text) if text != markdown::join(&lines) => (markdown::lines(&text), true),
        _ => (lines, false),
    };
    let row_hint = match &event {
        EditorEvent::Edit(row, _)
        | EditorEvent::Enter(row, _, _)
        | EditorEvent::BackspaceStart(row)
        | EditorEvent::Tick(row)
        | EditorEvent::Tool(row, _) => *row,
        _ => 0,
    };
    let (lines, redraw) = match event {
        EditorEvent::Back => {
            ui.set_editor(None, 0, None);
            extras.editing.borrow_mut().take();
            return;
        }
        EditorEvent::Jump(other) => {
            ui.set_editor_still(true);
            open_editor(ui, dir, extras, Some(other));
            return;
        }
        EditorEvent::Rename(name) => {
            crate::workspace::with(dir, |ws| {
                if ws.notes.rename(id, &name) {
                    ws.notes_changed();
                }
            });
            (lines, None)
        }
        EditorEvent::Edit(row, raw) => {
            let lines = editor::edit(&lines, row, &raw);
            if let Some(line) = lines.get(row) {
                ui.set_editor_row(row, &editor::row(line));
            }
            (lines, None)
        }
        EditorEvent::Enter(row, raw, cursor) => {
            let tail = raw.len().saturating_sub(cursor.min(raw.len()));
            let (lines, focus) = editor::split(&lines, row, &raw, cursor);
            let at = lines
                .get(focus)
                .map_or(0, |l| markdown::raw(l).len().saturating_sub(tail));
            (lines, Some((focus, Some(at))))
        }
        EditorEvent::BackspaceStart(row) => {
            let (lines, focus, at) = editor::merge(&lines, row);
            (lines, Some((focus, Some(at))))
        }
        EditorEvent::Tick(row) => {
            let mut lines = lines;
            if let Some(line) = lines.get_mut(row)
                && let Mark::Check(done) = line.mark
            {
                line.set_checked(!done);
                ui.set_editor_row(row, &editor::row(line));
            }
            (lines, None)
        }
        EditorEvent::Tool(row, mark) => {
            let mut lines = lines;
            let mark = match mark {
                0 => Mark::Bullet,
                1 => Mark::Check(false),
                2 => Mark::Quote,
                _ => Mark::Heading(1),
            };
            if let Some(line) = lines.get_mut(row) {
                markdown::toggle_mark(line, mark);
            }
            (lines, Some((row, None)))
        }
    };
    let redraw = redraw.or(stale.then_some((row_hint, None)));
    let stored = save_lines(ui, dir, id, &lines, redraw);
    *extras.editing.borrow_mut() = stored.map(|lines| (id, lines));
}

/// The note menu changed the open note: show it again, or close it when
/// it was deleted.
fn editor_follow(ui: &IslandUi, dir: &std::path::Path, extras: &Extras) {
    let Some((id, lines)) = extras.editing.borrow().clone() else {
        return;
    };
    let gone = crate::workspace::with(dir, |ws| ws.notes.get(id).is_none());
    if gone {
        ui.set_editor(None, 0, None);
        extras.editing.borrow_mut().take();
    } else {
        let stored = save_lines(
            ui,
            dir,
            id,
            &lines,
            Some((lines.len().saturating_sub(1), None)),
        );
        *extras.editing.borrow_mut() = stored.map(|lines| (id, lines));
    }
}

/// A menu or tile asked the notes for something.
fn note_change(
    ui: &IslandUi,
    dir: &std::path::Path,
    extras: &Extras,
    runtime: &Rc<RefCell<Runtime>>,
    change: NoteChange,
) {
    let now = crate::workspace::now();
    match change {
        NoteChange::Board(on) => {
            runtime.borrow_mut().update(|s| s.workspace.board = on);
            return;
        }
        NoteChange::Settings => {
            if let Some(open) = extras.settings.borrow().as_ref() {
                open("scratchpad");
            }
            return;
        }
        _ => {}
    }
    let mut toast = None;
    crate::workspace::with(dir, |ws| {
        let notes = &mut ws.notes;
        let changed = match change {
            NoteChange::Rename(id, name) => notes.rename(id, &name),
            NoteChange::Color(id, c) => notes.set_color(id, c),
            NoteChange::Size(id, s) => notes.set_size(id, s),
            NoteChange::Pin(id, on) => notes.set_pinned(id, on),
            NoteChange::Duplicate(id) => notes.duplicate(id).is_some(),
            NoteChange::Delete(id) => {
                let name = notes.get(id).map(|p| p.name.clone());
                let gone = notes.delete(id, now.unix);
                if let (true, Some(name)) = (gone, name) {
                    toast = Some((
                        format!("Deleted \u{201c}{}\u{201d}", short(&name)),
                        Undo::Note(id),
                    ));
                }
                gone
            }
            NoteChange::Drop { id, page, col, row } => {
                match workspace_grid::drop_index(&extras.placed.borrow(), page, col, row) {
                    Some(to) => {
                        notes.reorder(id, to);
                        true
                    }
                    None => false,
                }
            }
            NoteChange::New(kind) => {
                let template = match kind {
                    1 => Template::Checklist,
                    2 => Template::Meeting {
                        title: "Meeting".into(),
                        when: format!(
                            "{} · {}",
                            zeta_workspace::clock::date_text(now.today()),
                            zeta_workspace::clock::clock_text(now.split(now.unix).1)
                        ),
                        location: String::new(),
                        key: format!("adhoc-{}", now.unix),
                    },
                    3 => Template::Daily(now.today()),
                    _ => Template::Note,
                };
                notes.add_from(template, now.unix).is_some()
            }
            NoteChange::Restore(id) => notes.restore(id),
            NoteChange::Undo => {
                let undo = extras.undo.borrow_mut().take();
                match undo {
                    Some((Undo::Note(id), _)) => notes.restore(id),
                    Some((Undo::Task(task), _)) => {
                        ws.tasks.restore(task);
                        ws.tasks_changed();
                        false
                    }
                    None => false,
                }
            }
            NoteChange::Board(_) | NoteChange::Settings => false,
        };
        if changed {
            ws.notes_changed();
        }
    });
    editor_follow(ui, dir, extras);
    match toast {
        Some((text, undo)) => {
            ui.set_undo(&text);
            *extras.undo.borrow_mut() = Some((undo, Instant::now()));
        }
        None if extras.undo.borrow().is_none() => ui.set_undo(""),
        None => {}
    }
}

/// A title cut to fit the Undo toast.
fn short(text: &str) -> String {
    if text.chars().count() > 24 {
        text.chars().take(23).chain(std::iter::once('…')).collect()
    } else {
        text.to_string()
    }
}

/// Sample notes, tasks and an event for the Workspace shots, not the
/// user's.
fn smoke_workspace(ui: &IslandUi, board: bool, tab: u8) {
    use zeta_workspace::calendar::Occurrence;
    use zeta_workspace::clock::{DAY, Date, Now};
    use zeta_workspace::notes::Notebook;
    let now = Now {
        unix: Date::new(2026, 11, 10).days() * DAY + 14 * 3600 + 20 * 60,
        offset: 0,
    };
    let mut tasks = zeta_workspace::tasks::TaskList::default();
    tasks.add("Prep slides for review at 5pm !", now);
    tasks.add("Pay electricity bill #home", now);
    tasks.add_on("Call mom", Some(now.today().add_days(-1)), now);
    let done = tasks.add("Stand-up notes", now).unwrap_or(0);
    tasks.toggle(done, now);
    let mut book = Notebook::default();
    let samples: [(&str, Template, &str); 5] = [
        (
            "Ideas",
            Template::Note,
            "## Landing page\nLead with the notch\n- weekly review **Fri**\n- ask Sam about the API\n> The notch is the product.",
        ),
        (
            "Groceries",
            Template::Checklist,
            "- [ ] oat milk\n- [ ] eggs\n- [x] bread\n- [ ] coffee",
        ),
        (
            "Trip to Goa",
            Template::Checklist,
            "- [ ] book cab\n- [ ] pack charger",
        ),
        (
            "Standup notes",
            Template::Note,
            "yesterday: island tabs\ntoday: the bento grid",
        ),
        (
            "Reading",
            Template::Note,
            "1. Piranesi\n2. Tomorrow, and tomorrow",
        ),
    ];
    book.pads.clear();
    for (name, template, text) in samples {
        if let Some(id) = book.add_from(template, now.unix - 600) {
            book.rename(id, name);
            book.set_text(id, text, now.unix - 120);
        }
    }
    book.set_pinned(book.pads[0].id, true);
    let mut view = today::view(&tasks, &book, now.today(), now, true, false, tab);
    let tiles: Vec<NoteTileView> = book
        .pads
        .iter()
        .map(|pad| NoteTileView::new(pad, now.unix))
        .collect();
    let at = |minutes: i64| now.unix + minutes * 60;
    let events = [Occurrence {
        title: "1:1 with Priya".into(),
        location: String::new(),
        start: at(25),
        end: at(55),
        all_day: false,
        color: 0,
    }];
    let event = today::next_event(&events, now);
    view.events = today::event_rows(&events, now);
    let mut items = vec![Tile::Event];
    items.extend(tiles.iter().enumerate().map(|(i, t)| Tile::Note(i, t.size)));
    let placed = workspace_grid::pack(&items, board);
    ui.set_workspace(&view, &tiles, event.as_ref(), &placed);
    ui.set_hint(if board { "" } else { "Tmrw 5:00 PM · #home" }, !board);
    ui.set_undo("");
    ui.set_editor(None, 0, None);
    ui.show_menu(0, 0.0, 0.0, 0);
    ui.set_workspace_view(0);
    ui.set_capture(false);
    ui.hide_search();
}

/// Sample search hits, not the user's.
fn smoke_search(ui: &IslandUi) {
    use zeta_workspace::clock::{DAY, Now};
    use zeta_workspace::notes::{Notebook, Template};
    let now = Now {
        unix: Date::new(2026, 11, 10).days() * DAY + 14 * 3600,
        offset: 0,
    };
    let mut book = Notebook::default();
    let trip = book.add_from(Template::Note, now.unix).unwrap_or(0);
    book.rename(trip, "Pune trip");
    book.set_text(
        trip,
        "Pack charger\nBook the train early, window seat",
        now.unix,
    );
    let list = book.add_from(Template::Note, now.unix).unwrap_or(0);
    book.rename(list, "Weekend");
    book.set_text(list, "Train set for Ravi's birthday", now.unix);
    let mut tasks = zeta_workspace::tasks::TaskList::default();
    tasks.add("Book train tickets #travel", now);
    tasks.add_on("Pay for train pass", Some(now.today().add_days(3)), now);
    let events = [Occurrence {
        title: "Train to Pune".into(),
        location: "Platform 4".into(),
        start: now.unix_at(Date::new(2026, 11, 20), 7 * 3600),
        end: now.unix_at(Date::new(2026, 11, 20), 9 * 3600),
        all_day: false,
        color: 4,
    }];
    let hits = zeta_workspace::search::find("train", &book, &tasks, &events);
    ui.set_search_hits(&zeta_ui::island::search_rows(&hits, now));
    ui.show_search("train");
}

/// A sample Calendar, not the user's.
fn smoke_calendar(ui: &IslandUi, mode: i32, panel: bool) {
    use zeta_workspace::clock::{DAY, Now};
    let now = Now {
        unix: Date::new(2026, 11, 10).days() * DAY + 14 * 3600 + 50 * 60,
        offset: 0,
    };
    let at = |day: u32, hour: i64, minute: i64| {
        now.unix_at(Date::new(2026, 11, day), hour * 3600 + minute * 60)
    };
    let event = |title: &str, start: i64, minutes: i64, color: u8, location: &str| Occurrence {
        title: title.into(),
        location: location.into(),
        start,
        end: start + minutes * 60,
        all_day: false,
        color,
    };
    let mut events = vec![
        event("Standup", at(10, 9, 30), 15, 0, ""),
        event("1:1 with Priya", at(10, 14, 45), 30, 1, "Room 4B"),
        event("Design review", at(10, 16, 0), 60, 0, "Zoom"),
        event("Dentist", at(12, 15, 0), 45, 3, "Indiranagar"),
        event("Diwali dinner", at(8, 19, 0), 120, 2, ""),
        event("Flight to Pune", at(20, 7, 10), 90, 4, "BLR T2"),
        event("Book club", at(25, 18, 30), 60, 5, ""),
    ];
    for day in [3u32, 17, 24] {
        events.push(event("Standup", at(day, 9, 30), 15, 0, ""));
    }
    let mut tasks = zeta_workspace::tasks::TaskList::default();
    tasks.add("Prep slides for review at 5pm", now);
    tasks.add("Pay electricity bill", now);
    tasks.add_on("Renew passport", Some(Date::new(2026, 11, 18)), now);
    let picked = now.today();
    let day: Vec<Occurrence> = events
        .iter()
        .filter(|o| now.split(o.start).0 == picked)
        .cloned()
        .collect();
    let mut shown = CalendarShown {
        mode,
        panel,
        day_title: zeta_workspace::clock::date_text(picked),
        rows: cal::day_view(picked, &day, &tasks, now),
        ..CalendarShown::default()
    };
    match mode {
        1 => {
            let month = cal::month_view(2026, 11, picked, &events, &tasks, now);
            shown.title = month.title;
            shown.cells = month.cells;
        }
        2 => {
            shown.months = cal::year_view(2026, &events, &tasks, now);
            shown.title = "2026".into();
        }
        _ => shown.title = zeta_workspace::clock::date_text(picked),
    }
    ui.set_workspace_view(2);
    ui.set_calendar(&shown);
}

/// A sample Week, not the user's.
fn smoke_week(ui: &IslandUi) {
    use zeta_workspace::calendar::Occurrence;
    use zeta_workspace::clock::{DAY, Date, Now};
    let now = Now {
        unix: Date::new(2026, 11, 10).days() * DAY + 14 * 3600 + 20 * 60,
        offset: 0,
    };
    let mut tasks = zeta_workspace::tasks::TaskList::default();
    tasks.add("Prep slides for review at 5pm !", now);
    tasks.add("Pay electricity bill #home", now);
    tasks.add_on("Call mom", Some(now.today().add_days(-1)), now);
    tasks.add_on("Book train to Pune", Some(now.today().add_days(1)), now);
    tasks.add_on("Gym 7am", Some(now.today().add_days(2)), now);
    tasks.add_on("Send invoice", Some(now.today().add_days(3)), now);
    for title in ["Read Piranesi", "Fix bike brakes"] {
        if let Some(id) = tasks.add(title, now) {
            tasks.set_day(id, None, now);
        }
    }
    let at = |days: i64, hour: i64, minute: i64| {
        now.unix_at(now.today().add_days(days), hour * 3600 + minute * 60)
    };
    let event = |title: &str, start: i64, minutes: i64, all_day: bool| Occurrence {
        title: title.into(),
        location: String::new(),
        start,
        end: start + minutes * 60,
        all_day,
        color: 0,
    };
    let events = [
        event("1:1 with Priya", at(0, 14, 45), 30, false),
        event("Design review", at(1, 11, 0), 60, false),
        event("Diwali", at(3, 0, 0), 24 * 60, true),
        event("Standup", at(4, 9, 30), 15, false),
    ];
    let week = today::week_view(
        &tasks,
        &zeta_workspace::notes::Notebook::default(),
        &events,
        now,
        true,
    );
    ui.set_workspace_view(1);
    ui.set_week(&week);
}

/// A note open in the editor: a short list with the cursor on a checkbox,
/// or every mark rendered.
fn smoke_editor(ui: &IslandUi, every_mark: bool) {
    use zeta_workspace::notes::Notebook;
    let now = 1_800_000_000;
    let text = if every_mark {
        "# Trip to Goa\n## Before we go\nPack light, **really** light. Check *the* weather.\n- sunscreen\n- charger\n- [x] book cab\n- [ ] confirm hotel\n1. Day one: beach\n2. Day two: fort\n> Holidays are for doing nothing.\nhttps://example.com/itinerary"
    } else {
        "Pick up on the way home\n- [x] bread\n- [ ] oat milk\n- [ ] eggs\n- [ ] coffee beans"
    };
    let mut book = Notebook::default();
    book.pads.clear();
    let Some(id) = book.add_from(Template::Note, now - 600) else {
        return;
    };
    book.rename(
        id,
        if every_mark {
            "Trip to Goa"
        } else {
            "Groceries"
        },
    );
    book.set_text(id, text, now - 120);
    book.set_color(id, if every_mark { 3 } else { 2 });
    for name in ["Ideas", "Standup", "Reading"] {
        if let Some(other) = book.add_from(Template::Note, now) {
            book.rename(other, name);
        }
    }
    let Some(pad) = book.get(id) else { return };
    let lines = markdown::lines(&pad.text);
    let view = EditorView::new(pad, &lines, &book, now);
    ui.set_editor_still(true);
    // With every mark, no row has the cursor, so every line renders.
    let row = if every_mark { usize::MAX } else { 3 };
    ui.set_editor(Some((&view, 0)), row, None);
}

/// How wide the owner wants the open island.
fn open_width(island: &zeta_settings::IslandSettings) -> f32 {
    let (least, most) = zeta_ui::island::quick::WIDTHS;
    (island.width as f32).clamp(least, most)
}

/// A panel of the usual width takes the owner's; the Workspace keeps its own.
fn widened(size: (f32, f32), width: f32) -> (f32, f32) {
    if size.0 == goo::OPEN_WIDTH {
        (width, size.1)
    } else {
        size
    }
}

/// What the Island page's picture of the island shows.
#[derive(Clone, PartialEq)]
pub struct PreviewAsk {
    pub island: zeta_settings::IslandSettings,
    pub tab: Tab,
    /// Timer, mixer, system, downloads, workspace, agents and screen time
    /// are installed.
    pub on: [bool; 7],
    /// The room the picture has on the page, in pixels; nothing for as it comes.
    pub room: (u32, u32),
    pub shelf: Vec<Item>,
}

/// A second island, kept off-screen and filled with sample content, so the
/// Island page can show how a section will look. Nothing in it is wired,
/// and it is on show only for the moment a picture is taken.
pub struct Preview {
    ui: Rc<IslandUi>,
    wait: slint::Timer,
}

impl Preview {
    pub fn new() -> Option<Self> {
        CREATING_OVERLAY.store(true, Ordering::Relaxed);
        let ui = IslandUi::new();
        CREATING_OVERLAY.store(false, Ordering::Relaxed);
        match ui {
            Ok(ui) => Some(Self {
                ui: Rc::new(ui),
                wait: slint::Timer::default(),
            }),
            Err(err) => {
                elog!("island preview failed: {err}");
                None
            }
        }
    }

    /// Draw the island as `ask` describes it and hand the picture to `done`.
    pub fn draw(&self, ask: &PreviewAsk, done: impl FnOnce(Image) + 'static) {
        use zeta_ui::island::quick;
        let (ui, tab, island) = (&self.ui, ask.tab, &ask.island);
        let [timer, mixer, system, downloads, workspace, agents, usage] = ask.on;
        ui.set_sections(&quick::shown(&island.sections, &island.hidden_sections));
        ui.set_tiles(&tiles(&ask.shelf), |_| None);
        let scene = match tab {
            Tab::Clipboard => "clipboard",
            Tab::Music => "music",
            Tab::Timer => "timer",
            Tab::Mixer => "mixer",
            Tab::System => "system",
            Tab::Downloads => "downloads",
            Tab::Workspace => "workspace",
            Tab::Agents => "agents",
            Tab::ScreenTime => "screentime",
            Tab::Shelf | Tab::Explore => "open",
        };
        smoke_tab(ui, scene, &[]);
        if timer && tab != Tab::Timer {
            ui.set_timer(Some(&TimerView {
                state: TimerState::Idle,
                mode: TimerMode::Timer,
                minutes: 25,
                label: "Timer".into(),
                clock: "25:00".into(),
                progress: 0.0,
                next_label: "Done".into(),
            }));
        }
        // The other sections' tabs are there only when they are installed.
        ui.set_mixer_on(mixer || tab == Tab::Mixer);
        ui.set_system_on(system || tab == Tab::System);
        ui.set_downloads_on(downloads || tab == Tab::Downloads);
        ui.set_agents_on(agents || tab == Tab::Agents);
        ui.set_usage_on(usage || tab == Tab::ScreenTime);
        ui.set_today_on(workspace || tab == Tab::Workspace);
        ui.set_tab(tab);
        ui.set_menu_grid(island.menu == "grid");
        ui.explore_count();
        // The page draws the buttons round the picture itself, to be moved.
        ui.set_quick(None);
        let (width, height) = match tab {
            Tab::Shelf => (
                goo::OPEN_WIDTH,
                zeta_ui::island::open_height(ask.shelf.len()),
            ),
            Tab::Clipboard => music::panel_size(tab, 0, 4),
            Tab::Downloads => (goo::OPEN_WIDTH, music::downloads_height(5)),
            tab => music::panel_size(tab, 0, 0),
        };
        let (width, height) = widened((width, height), open_width(island));
        let mut shape = Goo::new(Pose::Open { width, height });
        shape.snap();
        shape.set_border(match island.border.as_str() {
            "off" => None,
            kind => Some(goo::Border {
                rgb: zeta_ui::pages::island::border_rgb(&island.border_color),
                gradient: kind == "gradient",
                phase: 0.0,
            }),
        });
        ui.set_frame(&shape);

        let window = ui.window();
        window.set_position(slint::PhysicalPosition::new(-4000, -4000));
        CREATING_OVERLAY.store(true, Ordering::Relaxed);
        let shown = window.show();
        CREATING_OVERLAY.store(false, Ordering::Relaxed);
        if let Err(err) = shown {
            elog!("island preview: {err}");
            return;
        }
        if let Some(hwnd) = hwnd_of(window) {
            fluent::make_overlay(hwnd);
        }
        // The picture is cut down to the island.
        let cut = (
            (goo::WIDTH - width) / 2.0 - 3.0,
            (goo::TOP - 3.0).max(0.0),
            width + 6.0,
            height + 6.0,
        );
        // Long enough for the tabs to settle into their widths.
        let (ui, mut done, room) = (ui.clone(), Some(done), ask.room);
        self.wait.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(220),
            move || {
                if let Some(hwnd) = hwnd_of(ui.window()) {
                    fluent::make_overlay(hwnd);
                }
                match ui.window().take_snapshot() {
                    Ok(shot) => {
                        if let Some(done) = done.take() {
                            done(Image::from_rgba8_premultiplied(fitted(
                                &cropped(&shot, cut),
                                room,
                            )));
                        }
                    }
                    Err(err) => elog!("island preview: {err}"),
                }
                let _ = ui.window().hide();
            },
        );
    }
}

/// The part of a picture of the island window inside `cut`: x, y, width
/// and height in the units the window is laid out in.
fn cropped(
    shot: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    cut: (f32, f32, f32, f32),
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let scale = shot.width() as f32 / goo::WIDTH;
    let px = |v: f32, most: u32| ((v * scale).round().max(0.0) as u32).min(most);
    let (x0, y0) = (px(cut.0, shot.width()), px(cut.1, shot.height()));
    let (x1, y1) = (
        px(cut.0 + cut.2, shot.width()),
        px(cut.1 + cut.3, shot.height()),
    );
    if x1 <= x0 || y1 <= y0 {
        return shot.clone();
    }
    let mut out = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(x1 - x0, y1 - y0);
    let (from, row) = (shot.as_slice(), (x1 - x0) as usize);
    for (y, line) in out.make_mut_slice().chunks_exact_mut(row).enumerate() {
        let start = (y0 as usize + y) * shot.width() as usize + x0 as usize;
        line.copy_from_slice(&from[start..start + row]);
    }
    out
}

/// A picture made smaller to fit `room`; never larger.
/// Each pixel is the average of the ones it covers, which keeps small text
/// readable where a plain shrink smears it.
fn fitted(
    shot: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
    room: (u32, u32),
) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let (w, h) = (shot.width(), shot.height());
    if room.0 == 0 || room.1 == 0 || w == 0 || h == 0 {
        return shot.clone();
    }
    let scale = (room.0 as f32 / w as f32)
        .min(room.1 as f32 / h as f32)
        .min(1.0);
    let (tw, th) = (
        ((w as f32 * scale) as u32).clamp(1, room.0),
        ((h as f32 * scale) as u32).clamp(1, room.1),
    );
    // For each new pixel along one side: the old ones under it and how much of each.
    let spans = |from: u32, to: u32| -> Vec<Vec<(usize, f32)>> {
        let step = from as f32 / to as f32;
        (0..to)
            .map(|i| {
                let (a, b) = (i as f32 * step, ((i + 1) as f32 * step).min(from as f32));
                (a as usize..(b.ceil() as usize).min(from as usize))
                    .map(|s| (s, (b.min(s as f32 + 1.0) - a.max(s as f32)).max(0.0)))
                    .filter(|(_, part)| *part > 0.0)
                    .collect()
            })
            .collect()
    };
    let (across, down) = (spans(w, tw), spans(h, th));
    let mut out = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(tw, th);
    let from = shot.as_slice();
    for (y, line) in out
        .make_mut_slice()
        .chunks_exact_mut(tw as usize)
        .enumerate()
    {
        for (x, cols) in across.iter().enumerate() {
            let (mut sum, mut weight) = ([0.0f32; 4], 0.0f32);
            for (sy, py) in &down[y] {
                for (sx, px) in cols {
                    let p = from[sy * w as usize + sx];
                    let part = py * px;
                    for (acc, v) in sum.iter_mut().zip([p.r, p.g, p.b, p.a]) {
                        *acc += f32::from(v) * part;
                    }
                    weight += part;
                }
            }
            let v = sum.map(|s| (s / weight.max(1e-6)).round().clamp(0.0, 255.0) as u8);
            line[x] = slint::Rgba8Pixel {
                r: v[0],
                g: v[1],
                b: v[2],
                a: v[3],
            };
        }
    }
    out
}

/// `zeta --island-smoke`: draw the island in each pose off-screen, with a
/// sample shelf, and save a PNG of each under `<data>\ui-smoke`. Never
/// touches the real shelf and never takes focus.
fn workspace_pose() -> Pose {
    let (width, height) = music::WORKSPACE_SIZE;
    Pose::Open { width, height }
}

pub fn smoke(data_root: &std::path::Path) -> i32 {
    let selected = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| attributes.with_active(false))
        .select();
    if let Err(err) = selected {
        elog!("island-smoke: no winit backend: {err}");
        return 1;
    }
    let dir = data_root.join("ui-smoke");
    let samples = match smoke_samples(&dir.join("island-samples")) {
        Ok(samples) => samples,
        Err(err) => {
            elog!("island-smoke: cannot write samples: {err}");
            return 1;
        }
    };
    let mut shelf = zeta_shelf::Shelf::default();
    shelf.add_paths(&samples, 0);
    let ui = match IslandUi::new() {
        Ok(ui) => Rc::new(ui),
        Err(err) => {
            elog!("island-smoke: {err}");
            return 1;
        }
    };
    ui.window()
        .set_position(slint::PhysicalPosition::new(-4000, -4000));
    if let Err(err) = ui.window().show() {
        elog!("island-smoke: {err}");
        return 1;
    }
    let steps: Vec<(&'static str, Pose, bool)> = vec![
        ("rest-empty", Pose::Rest { wide: false }, false),
        ("rest", Pose::Rest { wide: true }, true),
        ("hover", Pose::Hover, true),
        ("drop", Pose::Drop, true),
        ("open", Pose::open(zeta_ui::island::open_height(3)), true),
        ("at-top-round-rest", Pose::Rest { wide: true }, true),
        ("at-top-left-rest", Pose::Rest { wide: true }, true),
        ("at-left-pill-rest", Pose::Rest { wide: true }, true),
        (
            "at-right-pill-open",
            Pose::open(zeta_ui::island::open_height(3)),
            true,
        ),
        ("at-right-pill-drop", Pose::Drop, true),
        ("at-bottom-pill-rest", Pose::Rest { wide: true }, true),
        ("carry", Pose::Rest { wide: false }, true),
        ("at-top-left-hover", Pose::Hover, true),
        (
            "at-top-left-open",
            Pose::open(zeta_ui::island::open_height(3)),
            true,
        ),
        ("at-right-drop", Pose::Drop, true),
        (
            "at-left-open",
            Pose::open(zeta_ui::island::open_height(3)),
            true,
        ),
        ("at-bottom-left-drop", Pose::Drop, true),
        (
            "at-bottom-right-open",
            Pose::open(zeta_ui::island::open_height(3)),
            true,
        ),
        (
            "open-empty",
            Pose::open(zeta_ui::island::open_height(0)),
            false,
        ),
        ("rest-playing", Pose::Rest { wide: true }, false),
        ("at-top-round-playing", Pose::Rest { wide: true }, false),
        ("rest-note", Pose::Rest { wide: true }, false),
        (
            "clipboard",
            Pose::open(panel_height(Tab::Clipboard, 0, 4)),
            false,
        ),
        ("music", Pose::open(panel_height(Tab::Music, 0, 0)), false),
        (
            "music-outputs",
            Pose::open(panel_height(Tab::Music, 0, 0)),
            false,
        ),
        ("music-lyrics", Pose::open(music::LYRICS_HEIGHT), false),
        ("music-lyrics-ask", Pose::open(music::LYRICS_HEIGHT), false),
        ("timer", Pose::open(panel_height(Tab::Timer, 0, 0)), false),
        (
            "timer-running",
            Pose::open(music::TIMER_RUNNING_HEIGHT),
            false,
        ),
        ("rest-timer", Pose::Rest { wide: true }, false),
        ("mixer", Pose::open(panel_height(Tab::Mixer, 0, 0)), false),
        ("rest-mic", Pose::Rest { wide: true }, false),
        ("system", Pose::open(panel_height(Tab::System, 0, 0)), false),
        (
            "system-drives",
            Pose::open(panel_height(Tab::System, 0, 0)),
            false,
        ),
        ("downloads", Pose::open(music::downloads_height(5)), false),
        ("rest-downloading", Pose::Rest { wide: true }, false),
        ("agents", Pose::open(music::AGENTS_HEIGHT), false),
        ("screentime", Pose::open(music::SCREEN_TIME_HEIGHT), false),
        (
            "screentime-week",
            Pose::open(music::SCREEN_TIME_HEIGHT),
            false,
        ),
        (
            "explore",
            Pose::open(zeta_ui::island::quick::explore_height(9)),
            false,
        ),
        ("quick", Pose::open(panel_height(Tab::Music, 0, 0)), false),
        (
            "at-top-left-quick",
            Pose::open(panel_height(Tab::Music, 0, 0)),
            false,
        ),
        (
            "at-bottom-quick",
            Pose::open(panel_height(Tab::Music, 0, 0)),
            false,
        ),
        ("workspace", workspace_pose(), false),
        ("rest-reminder", Pose::Rest { wide: true }, true),
        ("rest-evening", Pose::Rest { wide: true }, true),
        ("rest-glance", Pose::Rest { wide: true }, true),
        ("workspace-board", workspace_pose(), false),
        ("workspace-note-menu", workspace_pose(), false),
        ("workspace-more", workspace_pose(), false),
        ("week", workspace_pose(), false),
        ("search", workspace_pose(), false),
        ("capture", workspace_pose(), false),
        ("calendar-month", workspace_pose(), false),
        ("calendar-month-panel", workspace_pose(), false),
        ("calendar-day", workspace_pose(), false),
        ("calendar-year", workspace_pose(), false),
        ("today-done", workspace_pose(), false),
        ("today-menu", workspace_pose(), false),
        ("note-open", workspace_pose(), false),
        ("note-markdown", workspace_pose(), false),
    ];
    let failed = Rc::new(Cell::new(false));
    let dropped = Rc::new(RefCell::new(Vec::<Dropped>::new()));
    let check: Rc<dyn Fn(Rc<IslandUi>)> = {
        let (failed, samples) = (failed.clone(), samples.clone());
        Rc::new(move |ui| smoke_drop(&ui, &samples, &dropped, &failed))
    };
    smoke_step(
        ui,
        Rc::new(shelf.items),
        Rc::new(dir),
        steps,
        0,
        failed.clone(),
        check,
    );
    if let Err(err) = slint::run_event_loop_until_quit() {
        elog!("island-smoke: {err}");
        return 1;
    }
    i32::from(failed.get())
}

fn smoke_step(
    ui: Rc<IslandUi>,
    items: Rc<Vec<Item>>,
    dir: Rc<PathBuf>,
    steps: Vec<(&'static str, Pose, bool)>,
    index: usize,
    failed: Rc<Cell<bool>>,
    check: Rc<dyn Fn(Rc<IslandUi>)>,
) {
    let Some(&(name, pose, filled)) = steps.get(index) else {
        smoke_preview(dir, failed, 0, None, Rc::new(move || check(ui.clone())));
        return;
    };
    let shown: &[Item] = if filled { &items } else { &[] };
    ui.set_tiles(&tiles(shown), |path| Image::load_from_path(path).ok());
    smoke_tab(&ui, name, &items);
    if name == "rest-note" {
        ui.set_pill_note("\u{E767}", "62%");
    } else {
        ui.set_pill_note("", "");
    }
    let mut shape = Goo::new(pose);
    shape.snap();
    if name.starts_with("at-") {
        shape.set_border(Some(goo::Border {
            rgb: [255, 255, 255],
            gradient: name.contains("open"),
            phase: 0.0,
        }));
    }
    if let Some(spot) = name.strip_prefix("at-").and_then(|n| n.rsplit_once('-')) {
        let (key, setting) = match spot.0 {
            k if k.ends_with("-round") => (k.trim_end_matches("-round"), "drop"),
            k if k.ends_with("-pill") => (k.trim_end_matches("-pill"), "pill"),
            k => (k, "auto"),
        };
        let anchor = goo::Anchor::from_key(key);
        let look = goo::Look::for_setting(setting, anchor);
        shape.set_place(anchor, look);
    }
    if name == "carry" {
        shape.carry_start();
        let (cx, cy) = (goo::WIDTH / 2.0, goo::HEIGHT / 2.0);
        shape.set_border(Some(goo::Border {
            rgb: [255, 255, 255],
            gradient: true,
            phase: 0.0,
        }));
        shape.carry_to(cx + 60.0, cy + 30.0, (0.0, 0.0));
        shape.step(1.0 / 60.0);
        shape.carry_to(cx + 110.0, cy + 70.0, (0.0, 0.0));
        shape.step(1.0 / 60.0);
    }
    ui.set_frame(&shape);
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        let path = dir.join(format!("island-{name}.png"));
        let saved = ui
            .window()
            .take_snapshot()
            .map_err(|err| err.to_string())
            .and_then(|shot| crate::save_png(&path, &shot));
        match saved {
            Ok(()) => out!("island-smoke: {}", path.display()),
            Err(err) => {
                elog!("island-smoke {name}: {err}");
                failed.set(true);
            }
        }
        smoke_step(ui, items, dir, steps, index + 1, failed, check);
    });
}

/// The Island page's picture, drawn twice: its island is hidden between
/// pictures and has to come back for the second.
fn smoke_preview(
    dir: Rc<PathBuf>,
    failed: Rc<Cell<bool>>,
    turn: usize,
    preview: Option<Rc<Preview>>,
    then: Rc<dyn Fn()>,
) {
    let Some(preview) = preview.or_else(|| Preview::new().map(Rc::new)) else {
        failed.set(true);
        then();
        return;
    };
    let mut island = zeta_settings::IslandSettings::default();
    let (name, tab) = match turn {
        0 => {
            island.quick = true;
            island.menu = "grid".into();
            island.width = 600;
            ("music", Tab::Music)
        }
        1 => {
            island.sections = vec!["system".into(), "music".into()];
            island.hidden_sections = vec!["clipboard".into()];
            island.border = "gradient".into();
            island.width = 660;
            ("system", Tab::System)
        }
        _ => {
            then();
            return;
        }
    };
    let ask = PreviewAsk {
        island,
        tab,
        on: [true, true, true, false, true, false, false],
        room: if turn == 0 { (0, 0) } else { (460, 280) },
        shelf: Vec::new(),
    };
    let keep = preview.clone();
    preview.draw(&ask, move |image| {
        let path = dir.join(format!("island-preview-{name}.png"));
        let saved = image
            .to_rgba8()
            .ok_or_else(|| "no pixels".to_string())
            .and_then(|shot| crate::save_png(&path, &shot));
        match saved {
            Ok(()) => out!("island-smoke: {}", path.display()),
            Err(err) => {
                elog!("island-smoke preview {name}: {err}");
                failed.set(true);
            }
        }
        // The next picture waits for this one's island to be hidden.
        slint::Timer::single_shot(Duration::from_millis(50), move || {
            smoke_preview(dir, failed, turn + 1, Some(keep), then);
        });
    });
}

/// Sample clipboard entries and a sample song for the Clipboard and Music pictures.
fn smoke_tab(ui: &IslandUi, name: &str, items: &[Item]) {
    let music = MusicView {
        title: "Golden Hour".into(),
        artist: "The Sample Band".into(),
        app: "Spotify".into(),
        playing: true,
        can_previous: true,
        can_next: true,
        can_seek: true,
        shuffle: Some(true),
        repeat: Some(RepeatView::All),
        volume: Some(0.6),
        muted: false,
        switchable: true,
        outputs: vec![
            OutputView {
                id: "spk".into(),
                name: "Speakers (Realtek Audio)".into(),
                current: true,
                headphones: false,
            },
            OutputView {
                id: "hp".into(),
                name: "Headphones (WH-1000XM4)".into(),
                current: false,
                headphones: true,
            },
        ],
        position_ms: 83_000,
        duration_ms: 214_000,
        art: items
            .iter()
            .find(|item| item.path.extension().is_some_and(|ext| ext == "png"))
            .and_then(|item| Image::load_from_path(&item.path).ok()),
    };
    let clip = |kind, label: &str, detail: &str, pinned| ClipView {
        kind,
        label: label.into(),
        detail: detail.into(),
        pinned,
        thumb: None,
    };
    ui.set_clips(
        &[
            clip(
                ClipKind::Link,
                "github.com",
                "/rust-lang/rust/issues/1234",
                false,
            ),
            ClipView {
                thumb: music.art.clone(),
                ..clip(
                    ClipKind::Picture,
                    "Picture 1920 × 1080",
                    "2 min ago · 2.4 MB",
                    false,
                )
            },
            clip(
                ClipKind::Text,
                "Meet at 6 by the north entrance",
                "1 h ago · 2 lines",
                true,
            ),
            clip(
                ClipKind::Text,
                "cargo run -p zeta -- --ui",
                "Yesterday",
                false,
            ),
        ],
        true,
    );
    let mut timer = TimerView {
        state: TimerState::Idle,
        mode: TimerMode::Timer,
        minutes: 25,
        label: "Timer".into(),
        clock: "25:00".into(),
        progress: 0.0,
        next_label: "Done".into(),
    };
    if name != "timer" {
        timer.state = TimerState::Running;
        timer.mode = TimerMode::Focus;
        timer.label = "Focus 2 of 4".into();
        timer.clock = "18:42".into();
        timer.progress = 0.25;
    }
    ui.set_timer((name.contains("timer") || name.starts_with("workspace")).then_some(&timer));
    ui.set_menu_grid(false);
    ui.set_quick(None);
    match name {
        "clipboard" => ui.set_tab(Tab::Clipboard),
        "timer" | "timer-running" => ui.set_tab(Tab::Timer),
        "rest-reminder" => {
            ui.set_reminder_icon(BELL);
            ui.set_reminder("Call mom");
        }
        "rest-evening" => {
            ui.set_reminder_icon(MOVE_ON);
            ui.set_reminder("Move 2 to tomorrow?");
        }
        "rest-glance" => {
            ui.set_reminder_icon(SUN);
            ui.set_reminder("3 tasks · 1st 9:30 AM");
        }
        "note-open" | "note-markdown" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, 0);
            smoke_editor(ui, name == "note-markdown");
        }
        "calendar-month" | "calendar-month-panel" | "calendar-day" | "calendar-year" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, 0);
            let mode = match name {
                "calendar-day" => 0,
                "calendar-year" => 2,
                _ => 1,
            };
            smoke_calendar(ui, mode, name == "calendar-month-panel");
        }
        "search" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, 0);
            smoke_search(ui);
        }
        "capture" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, 0);
            ui.set_capture(true);
        }
        "week" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, 0);
            smoke_week(ui);
        }
        "today-done" | "today-menu" => {
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, false, u8::from(name == "today-done"));
            if name == "today-menu" {
                ui.show_menu(4, 300.0, 120.0, 0);
            }
        }
        "workspace" | "workspace-board" | "workspace-note-menu" | "workspace-more" => {
            ui.set_system_on(true);
            ui.set_mixer_on(true);
            ui.set_downloads_on(true);
            ui.set_today_on(true);
            ui.set_tab(Tab::Workspace);
            smoke_workspace(ui, name == "workspace-board", 0);
            match name {
                "workspace-note-menu" => {
                    ui.show_menu(1, 560.0, 120.0, 1);
                    ui.set_undo("Deleted “Standup notes”");
                }
                "workspace-more" => {
                    ui.set_trash(&[
                        (9, "Old ideas".into(), "2h ago".into()),
                        (8, "List 3".into(), "3d ago".into()),
                    ]);
                    ui.show_menu(3, 470.0, 44.0, 0);
                }
                _ => {}
            }
        }
        "mixer" | "rest-mic" => {
            ui.set_mixer_on(true);
            ui.set_tab(Tab::Mixer);
            ui.set_mic_muted(true, false);
            let channel = |key: &str, name: &str, level: f32, muted: bool, peak: f32| ChannelView {
                key: key.into(),
                name: name.into(),
                level: Some(level),
                muted,
                peak,
                playing: peak > 0.0,
            };
            ui.set_mixer(
                &channel("", "Output", 0.62, false, 0.0),
                &channel("mic", "Mic", 0.8, true, 0.0),
                &[
                    channel("spotify", "Spotify", 0.9, false, 0.7),
                    channel("discord", "Discord", 0.45, false, 0.3),
                    channel("browser", "Dia", 0.1, false, 0.0),
                    channel("system", "System sounds", 1.0, true, 0.0),
                ],
            );
        }
        "explore" | "quick" | "at-top-left-quick" | "at-bottom-quick" => {
            ui.set_system_on(true);
            ui.set_mixer_on(true);
            ui.set_downloads_on(true);
            ui.set_agents_on(true);
            ui.set_menu_grid(true);
            ui.set_quick(Some([
                vec!["explore".into(), "timer".into()],
                vec!["settings".into(), "mixer".into()],
                vec!["music".into(), "pin".into(), "awake".into()],
            ]));
            ui.set_quick_state([true, false, false, false], [true, false, false, true]);
            ui.explore_count();
            ui.set_tab(if name == "explore" {
                Tab::Explore
            } else {
                Tab::Music
            });
        }
        "screentime" | "screentime-week" => {
            ui.set_system_on(true);
            ui.set_usage_on(true);
            ui.set_tab(Tab::ScreenTime);
            ui.set_usage_icons(usage_icon);
            let today = 20_781;
            ui.set_usage(&smoke_usage(today), today);
            if name == "screentime-week" {
                ui.show_usage_week(5);
            }
        }
        "agents" => {
            ui.set_system_on(true);
            ui.set_downloads_on(true);
            ui.set_agents_on(true);
            ui.set_tab(Tab::Agents);
            ui.set_agents(Some(&smoke_agents()), 1_794_300_000);
        }
        "downloads" | "rest-downloading" => {
            // Every tab offered, so the crowded header shows too.
            ui.set_system_on(true);
            ui.set_mixer_on(true);
            ui.set_downloads_on(true);
            ui.set_tab(Tab::Downloads);
            let active = [
                DownloadInput {
                    name: Some("ubuntu-24.04-desktop-amd64.iso".into()),
                    bytes: 1_342_177_280,
                    rate: Some(12.4 * 1024.0 * 1024.0),
                    stalled: false,
                    app: None,
                },
                DownloadInput {
                    name: None,
                    bytes: 0,
                    rate: None,
                    stalled: false,
                    app: Some("Microsoft Edge".into()),
                },
            ];
            let saved = [
                SavedInput {
                    name: "Quarterly report.pdf".into(),
                    bytes: 2_411_724,
                    new: true,
                },
                SavedInput {
                    name: "photo_2026-11-08.jpg".into(),
                    bytes: 812_000,
                    new: false,
                },
                SavedInput {
                    name: "setup.exe".into(),
                    bytes: 94_371_840,
                    new: false,
                },
            ];
            ui.set_downloads(
                true,
                &downloads::rows(&active, &saved),
                downloads::pill(&active).as_deref(),
            );
        }
        "system" | "system-drives" => {
            ui.set_system_on(true);
            ui.set_tab(Tab::System);
            let wave = |base: f32, swing: f32| {
                let mut history = system::History::default();
                for i in 0..system::HISTORY {
                    history.push(base + swing * ((i as f32) / 5.0).sin());
                }
                history
            };
            let input = SystemInput {
                cpu: Some((0.23, wave(0.25, 0.1))),
                gpu: Some((0.91, wave(0.8, 0.12))),
                memory: Some((9_610_000_000, 16_540_000_000, wave(0.58, 0.01))),
                network: Some((
                    1_258_291,
                    40 * 1024,
                    wave(900_000.0, 400_000.0),
                    wave(40_000.0, 20_000.0),
                )),
                disk: Some((
                    43_000_000_000,
                    208_000_000_000,
                    Some(12 << 20),
                    wave(8_000_000.0, 6_000_000.0),
                )),
                batteries: Vec::new(),
                battery: Some(BatteryInput {
                    percent: 64,
                    charging: false,
                    plugged: false,
                    left_s: Some(3 * 3600 + 5 * 60),
                    history: wave(0.66, 0.01),
                }),
                cpu_temp: Some(71.0),
                gpus: vec![
                    GpuInput {
                        name: "NVIDIA GeForce RTX 3060 Laptop GPU".into(),
                        share: Some(0.91),
                        temp: Some(78.4),
                        fan_rpm: Some(2100),
                    },
                    GpuInput {
                        name: "AMD Radeon(TM) Graphics".into(),
                        share: Some(0.05),
                        temp: Some(52.7),
                        fan_rpm: None,
                    },
                ],
                drives: [
                    ("C:", "", 43_000_000_000, 208_000_000_000, true, false),
                    ("D:", "", 192_000_000_000, 195_000_000_000, false, false),
                    (
                        "E:",
                        "New Volume",
                        26_000_000_000,
                        107_000_000_000,
                        false,
                        false,
                    ),
                    ("F:", "", 776_000_000_000, 1_000_000_000_000, false, false),
                    ("G:", "SANDISK", 3_000_000_000, 32_000_000_000, false, true),
                ]
                .map(|(root, label, free, total, system, removable)| DriveInput {
                    root: root.into(),
                    label: label.into(),
                    free,
                    total,
                    system,
                    removable,
                })
                .into(),
            };
            ui.set_cards(&system::cards(&input));
            if name == "system-drives" {
                ui.set_system_detail(Some(system::Detail::Drives));
                let (title, rows) = system::rows(system::Detail::Drives, &input);
                ui.set_rows(&title, &rows);
            } else {
                ui.set_system_detail(None);
            }
        }
        "music"
        | "music-outputs"
        | "music-lyrics"
        | "music-lyrics-ask"
        | "rest-playing"
        | "at-top-round-playing" => {
            ui.set_tab(Tab::Music);
            ui.set_music(Some(&music));
            ui.set_beat(Some([0.55, 0.95, 0.7, 0.4]));
            ui.set_outputs_open(name == "music-outputs");
            ui.set_lyrics_open(name.starts_with("music-lyrics"));
            let lines: Vec<String> = [
                "When the night comes down",
                "And the city lights glow",
                "I keep a golden hour",
                "Somewhere only we know",
                "",
                "Hold on, hold on",
            ]
            .map(String::from)
            .into();
            if name == "music-lyrics" {
                ui.set_lyrics(LyricsState::Timed, &lines, Some(2));
            } else {
                ui.set_lyrics(LyricsState::AskFirst, &[], None);
            }
        }
        _ => {
            ui.set_tab(Tab::Shelf);
            ui.set_music(None);
        }
    }
    ui.explore_count();
}

/// Drop the samples on the window's own drop target and wait for winit to
/// report them, the path a drag from Explorer takes.
/// A synthetic input for the interaction checks, at screenshot pixels.
#[derive(Clone, Copy)]
enum Poke {
    Press(f32, f32),
    Move(f32, f32),
    Release(f32, f32),
    /// Text typed, a character at a time.
    Type(&'static str),
    Key(slint::platform::Key),
    /// A key with Shift held.
    Shifted(slint::platform::Key),
    /// The wheel turned at a point: sideways and up, in pixels.
    Wheel(f32, f32, f32, f32),
}

type Check = (&'static str, &'static str, Vec<Poke>, &'static str);

/// Click, drag and type into the island as a person would (synthetic
/// events, no focus taken) and check the right callbacks fire.
fn smoke_interact(ui: Rc<IslandUi>, failed: Rc<Cell<bool>>) {
    use slint::platform::Key;
    let log = Rc::new(RefCell::new(Vec::<String>::new()));
    let say = |log: &Rc<RefCell<Vec<String>>>| {
        let log = log.clone();
        move |text: String| log.borrow_mut().push(text)
    };
    let l = say(&log);
    ui.on_pill_wheel(move |dx, dy| l(format!("pill-wheel {dx} {dy}")));
    ui.set_gestures_on(true);
    let l = say(&log);
    ui.on_open_note(move |id| l(format!("open {id}")));
    let l = say(&log);
    ui.on_note_change(move |change| l(format!("note {change:?}")));
    let l = say(&log);
    ui.on_editor(move |event| l(format!("editor {event:?}")));
    let (l, m) = (say(&log), say(&log));
    ui.on_week(
        move |_, column| l(format!("week-drop {column}")),
        move |column, text| m(format!("week-add {column} {text}")),
    );
    let l = say(&log);
    ui.on_today(move |event| l(format!("today {event:?}")));
    let l = say(&log);
    ui.on_task_add(move |text| l(format!("add {text}")));
    let l = say(&log);
    ui.on_task_toggle(move |_| l("toggle".into()));
    let l = say(&log);
    ui.on_calendar(move |event| l(format!("cal {event:?}")));
    let (l, m) = (say(&log), say(&log));
    ui.on_search(
        move |q| l(format!("search-changed {q}")),
        move |i| m(format!("search-open {i}")),
    );
    let (l, m) = (say(&log), say(&log));
    ui.on_capture(
        move |text| l(format!("capture {text}")),
        move || m("capture-cancel".into()),
    );
    let l = say(&log);
    ui.on_clip(move |event| l(format!("clip {event:?}")));
    let click = |x: f32, y: f32| vec![Poke::Press(x, y), Poke::Release(x, y)];
    // A row's buttons show once the pointer is on it.
    let hover_click = |x: f32, y: f32| {
        vec![
            Poke::Move(400.0, y),
            Poke::Move(x, y),
            Poke::Press(x, y),
            Poke::Release(x, y),
        ]
    };
    let drag = |from: (f32, f32), to: (f32, f32)| {
        let mut pokes = vec![Poke::Press(from.0, from.1)];
        pokes.extend((1..=8).map(|i| {
            let t = i as f32 / 8.0;
            Poke::Move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
        }));
        pokes.push(Poke::Release(to.0, to.1));
        pokes
    };
    let then = |mut a: Vec<Poke>, b: &[Poke]| {
        a.extend_from_slice(b);
        a
    };
    let enter = Poke::Key(Key::Return);
    let checks: Vec<Check> = vec![
        // Control: the tile's name is plain text, which never blocked clicks.
        ("tile-click-name", "workspace", click(545.0, 271.0), "open"),
        ("tile-click-text", "workspace", click(558.0, 299.0), "open"),
        (
            "tile-drag",
            "workspace",
            drag((558.0, 299.0), (820.0, 300.0)),
            "note Drop",
        ),
        (
            "clip-paste",
            "clipboard",
            click(400.0, 190.0),
            "clip Paste(1)",
        ),
        (
            "clip-open",
            "clipboard",
            hover_click(666.0, 135.0),
            "clip Open(0)",
        ),
        (
            "clip-copy",
            "clipboard",
            hover_click(703.0, 190.0),
            "clip Copy(1)",
        ),
        (
            "clip-pin",
            "clipboard",
            hover_click(741.0, 245.0),
            "clip Pin(2)",
        ),
        (
            "clip-delete",
            "clipboard",
            hover_click(778.0, 300.0),
            "clip Delete(3)",
        ),
        (
            "clip-drag",
            "clipboard",
            drag((400.0, 190.0), (420.0, 280.0)),
            "clip Drag(1)",
        ),
        (
            "clip-search",
            "clipboard",
            then(click(400.0, 81.0), &[Poke::Type("git")]),
            "clip Filter",
        ),
        (
            "clip-filter",
            "clipboard",
            click(731.0, 81.0),
            "clip Filter",
        ),
        (
            "clip-clear",
            "clipboard",
            then(click(778.0, 81.0), &click(737.0, 81.0)),
            "clip Clear",
        ),
        ("today-tick", "workspace", click(75.0, 163.0), "toggle"),
        (
            "today-add",
            "workspace",
            then(click(180.0, 379.0), &[Poke::Type("buy milk"), enter]),
            "add buy milk",
        ),
        (
            "today-next-day",
            "workspace",
            click(457.0, 99.0),
            "today Step(1)",
        ),
        (
            "today-done-tab",
            "workspace",
            click(173.0, 129.0),
            "today Tab(1)",
        ),
        (
            "today-drag",
            "workspace",
            drag((240.0, 228.0), (240.0, 150.0)),
            "today Reorder",
        ),
        ("editor-enter", "note-open", vec![enter], "editor Enter"),
        (
            "editor-type",
            "note-open",
            vec![Poke::Type("s")],
            "editor Edit",
        ),
        (
            "editor-backspace",
            "note-open",
            vec![Poke::Key(Key::Home), Poke::Key(Key::Backspace)],
            "editor BackspaceStart",
        ),
        (
            "editor-click-line",
            "note-open",
            then(click(130.0, 193.0), &[Poke::Type("x")]),
            "editor Edit(2",
        ),
        (
            "editor-tick",
            "note-open",
            click(82.0, 193.0),
            "editor Tick(2)",
        ),
        (
            "editor-tool",
            "note-open",
            click(125.0, 390.0),
            "editor Tool",
        ),
        (
            "editor-back",
            "note-open",
            click(122.0, 92.0),
            "editor Back",
        ),
        (
            "editor-jump",
            "note-open",
            click(871.0, 390.0),
            "editor Jump",
        ),
        (
            "week-drag",
            "week",
            drag((140.0, 121.0), (600.0, 300.0)),
            "week-drop 2",
        ),
        (
            "week-drag-inbox",
            "week",
            drag((560.0, 201.0), (150.0, 250.0)),
            "week-drop 0",
        ),
        ("week-tick", "week", click(73.0, 121.0), "toggle"),
        (
            "week-add",
            "week",
            then(click(820.0, 390.0), &[Poke::Type("gym"), enter]),
            "week-add 3 gym",
        ),
        (
            "cal-pick",
            "calendar-month-panel",
            click(141.0, 294.0),
            "cal Pick",
        ),
        (
            "cal-year",
            "calendar-month-panel",
            click(892.0, 87.0),
            "cal Mode(2)",
        ),
        (
            "cal-next",
            "calendar-month-panel",
            click(246.0, 87.0),
            "cal Step(1)",
        ),
        (
            "cal-today",
            "calendar-month-panel",
            click(297.0, 87.0),
            "cal Today",
        ),
        (
            "cal-panel",
            "calendar-month",
            click(348.0, 87.0),
            "cal Panel(true)",
        ),
        (
            "cal-tick",
            "calendar-month-panel",
            click(517.0, 305.0),
            "toggle",
        ),
        (
            "cal-add",
            "calendar-month-panel",
            then(click(700.0, 390.0), &[Poke::Type("call"), enter]),
            "cal Add",
        ),
        (
            "cal-day-add",
            "calendar-day",
            then(click(400.0, 400.0), &[Poke::Type("call"), enter]),
            "cal Add",
        ),
        (
            "search-type",
            "search",
            vec![Poke::Type("s")],
            "search-changed",
        ),
        ("search-enter", "search", vec![enter], "search-open 0"),
        (
            "search-click",
            "search",
            click(140.0, 214.0),
            "search-open 1",
        ),
        (
            "capture-enter",
            "capture",
            vec![Poke::Type("milk"), enter],
            "capture milk",
        ),
        (
            "capture-lines",
            "capture",
            vec![
                Poke::Type("milk"),
                Poke::Shifted(Key::Return),
                Poke::Type("eggs"),
                enter,
            ],
            "capture milk\neggs",
        ),
        (
            "capture-escape",
            "capture",
            vec![Poke::Key(Key::Escape)],
            "capture-cancel",
        ),
        (
            "pill-scroll",
            "rest-playing",
            vec![Poke::Wheel(487.0, 26.0, 0.0, 60.0)],
            "pill-wheel 0 60",
        ),
    ];
    interact_step(ui, Rc::new(checks), 0, log, failed);
}

fn interact_step(
    ui: Rc<IslandUi>,
    checks: Rc<Vec<Check>>,
    index: usize,
    log: Rc<RefCell<Vec<String>>>,
    failed: Rc<Cell<bool>>,
) {
    use slint::platform::{PointerEventButton, WindowEvent};
    let Some((name, scene, pokes, want)) = checks.get(index).cloned() else {
        let _ = slint::quit_event_loop();
        return;
    };
    smoke_tab(&ui, scene, &[]);
    let pose = if scene == "clipboard" {
        Pose::open(panel_height(Tab::Clipboard, 0, 4))
    } else if scene == "rest-playing" {
        Pose::Rest { wide: true }
    } else {
        workspace_pose()
    };
    let mut shape = Goo::new(pose);
    shape.snap();
    ui.set_frame(&shape);
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        log.borrow_mut().clear();
        let window = ui.window();
        let scale = window.scale_factor();
        let at = |x: f32, y: f32| slint::LogicalPosition::new(x / scale, y / scale);
        let left = PointerEventButton::Left;
        let key = |text: slint::SharedString| {
            window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            window.dispatch_event(WindowEvent::KeyReleased { text });
        };
        for poke in pokes {
            match poke {
                Poke::Press(x, y) => window.dispatch_event(WindowEvent::PointerPressed {
                    position: at(x, y),
                    button: left,
                }),
                Poke::Move(x, y) => {
                    window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) })
                }
                Poke::Release(x, y) => {
                    window.dispatch_event(WindowEvent::PointerReleased {
                        position: at(x, y),
                        button: left,
                    });
                    window.dispatch_event(WindowEvent::PointerExited);
                }
                Poke::Wheel(x, y, dx, dy) => {
                    window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
                    window.dispatch_event(WindowEvent::PointerScrolled {
                        position: at(x, y),
                        delta_x: dx,
                        delta_y: dy,
                    });
                    window.dispatch_event(WindowEvent::PointerExited);
                }
                Poke::Type(text) => text.chars().for_each(|c| key(c.to_string().into())),
                Poke::Key(k) => key(k.into()),
                Poke::Shifted(k) => {
                    let shift: slint::SharedString = slint::platform::Key::Shift.into();
                    window.dispatch_event(WindowEvent::KeyPressed {
                        text: shift.clone(),
                    });
                    key(k.into());
                    window.dispatch_event(WindowEvent::KeyReleased { text: shift });
                }
            }
        }
        slint::Timer::single_shot(Duration::from_millis(450), move || {
            let seen = log.borrow().clone();
            if seen.iter().any(|s| s.starts_with(want)) {
                out!("island-check {name}: ok");
            } else {
                elog!("island-check {name}: wanted {want:?}, saw {seen:?}");
                failed.set(true);
            }
            interact_step(ui, checks, index + 1, log, failed);
        });
    });
}

fn smoke_drop(
    ui: &Rc<IslandUi>,
    samples: &[PathBuf],
    dropped: &Rc<RefCell<Vec<Dropped>>>,
    failed: &Rc<Cell<bool>>,
) {
    let text = "Meet at the north gate";
    if let Some(hwnd) = hwnd_of(ui.window()) {
        let seen = dropped.clone();
        let on: Rc<dyn Fn(DropEvent)> = Rc::new(move |event| {
            if let DropEvent::Drop(what) = event {
                seen.borrow_mut().push(what);
            }
        });
        let sent = drop::register(hwnd, on)
            .and_then(|()| os::files_data_object(samples))
            .and_then(|data| os::deliver_drop(hwnd, &data))
            .and_then(|()| os::text_data_object(text))
            .and_then(|data| os::deliver_drop(hwnd, &data))
            .and_then(|()| os::virtual_data_object("cat.png", b"meow"))
            .and_then(|data| os::deliver_drop(hwnd, &data))
            .and_then(|()| os::linked_picture_data_object(SMOKE_LINK, SMOKE_PICTURE))
            .and_then(|data| os::deliver_drop(hwnd, &data));
        if let Err(err) = sent {
            elog!("island-smoke drop: {err}");
            failed.set(true);
        }
    }
    let want = vec![
        Dropped::Files(samples.to_vec()),
        Dropped::Text(text.to_string()),
        Dropped::Virtual(vec![drop::VirtualFile {
            name: "cat.png".into(),
            bytes: b"meow".to_vec(),
        }]),
        Dropped::WebPicture {
            src: SMOKE_PICTURE.into(),
            link: Some(SMOKE_LINK.into()),
        },
    ];
    let (dropped, failed, ui) = (dropped.clone(), failed.clone(), ui.clone());
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        if *dropped.borrow() == want {
            out!(
                "island-smoke: files, text, a browser picture and a linked picture reached the drop target"
            );
        } else {
            elog!("island-smoke drop: got {:?}", dropped.borrow());
            failed.set(true);
        }
        smoke_interact(ui, failed);
    });
}

const SMOKE_LINK: &str = "https://example.com/gallery/42";
const SMOKE_PICTURE: &str = "https://img.example.com/42/full.jpg";

/// A picture, a text file and a PDF-named file for the sample shelf.
fn smoke_samples(dir: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let picture = dir.join("Sunset.png");
    let mut pixels = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64u32 {
        for x in 0..64u32 {
            pixels.extend_from_slice(&[255, (120 + y * 2) as u8, (90 + x) as u8, 255]);
        }
    }
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&pixels, 64, 64);
    crate::save_png(&picture, &buffer).map_err(std::io::Error::other)?;
    let notes = dir.join("Meeting notes.txt");
    std::fs::write(&notes, "Sample shelf item.\n")?;
    let report = dir.join("Quarterly report.pdf");
    std::fs::write(&report, "%PDF-1.4\n% sample\n")?;
    Ok(vec![report, notes, picture])
}

/// A program's icon for the Screen time tab, as the shell draws it.
fn usage_icon(path: &str) -> Option<zeta_ui::island::IconPixels> {
    let icon = zeta_win::icons::file_icon(std::path::Path::new(path))?;
    Some((icon.width, icon.height, icon.rgba))
}

/// A week of sample screen time; the icons are real when the programs are
/// on this PC, and letters when they are not.
pub fn smoke_usage(today: i64) -> zeta_usage::Log {
    let windir = std::env::var("WINDIR").unwrap_or_default();
    let apps = [
        ("code.exe", "Visual Studio Code", "explorer.exe", 100),
        ("arc.exe", "Arc", "notepad.exe", 62),
        ("discord.exe", "Discord", "HelpPane.exe", 31),
        ("spotify.exe", "Spotify", "hh.exe", 18),
        ("explorer.exe", "File Explorer", "write.exe", 9),
        ("figma.exe", "Figma", "nowhere.exe", 6),
        ("slack.exe", "Slack", "winhlp32.exe", 3),
    ];
    let mut log = zeta_usage::Log::default();
    for (back, minutes) in [
        (0, 252),
        (1, 318),
        (2, 95),
        (3, 0),
        (4, 401),
        (5, 276),
        (6, 188),
    ] {
        if minutes == 0 {
            continue;
        }
        let day = log
            .days
            .entry(zeta_usage::day_key(today - back))
            .or_default();
        let weight: u32 = apps.iter().map(|a| a.3).sum();
        for (key, name, file, share) in apps {
            day.apps.insert(
                key.into(),
                zeta_usage::App {
                    name: name.into(),
                    path: format!("{windir}\\{file}"),
                    secs: minutes * 60 * share / weight,
                    opens: share,
                },
            );
        }
        day.hours = [
            0, 0, 0, 0, 0, 0, 0, 0, 5, 38, 52, 60, 24, 0, 41, 60, 47, 12, 0, 0, 30, 44, 8, 0,
        ]
        .iter()
        .map(|m| m * 60 * minutes / 421)
        .map(|secs: u32| secs.min(3600))
        .collect();
    }
    log
}

fn smoke_agents() -> zeta_agents::Summary {
    use zeta_agents::{Block, Limit, Live, Provider, ProviderSummary, Summary, Totals};
    let now = 1_794_300_000;
    let day = |cost: f64| Totals {
        tokens: (cost * 2.0e6) as u64,
        requests: (cost * 9.0) as u32,
        cost,
        ..Totals::default()
    };
    let mut claude = ProviderSummary {
        provider: Provider::Claude,
        found: true,
        top_model: "claude-opus-5-5".into(),
        block: Some(Block {
            start: now - 5400,
            end: now + 12_600,
            totals: day(28.4),
        }),
        ..ProviderSummary::default()
    };
    claude.days = [
        day(31.0),
        day(55.2),
        day(12.0),
        day(80.5),
        day(64.0),
        day(95.1),
        day(68.15),
    ];
    claude.today = claude.days[6];
    let mut codex = ProviderSummary {
        provider: Provider::Codex,
        found: true,
        top_model: "gpt-6.1-sol".into(),
        limits: vec![Limit {
            label: "Weekly".into(),
            used_percent: 42.0,
            resets_at: now + 3 * 86_400,
            plan: "pro".into(),
        }],
        ..ProviderSummary::default()
    };
    codex.days = [
        day(4.0),
        day(0.0),
        day(9.5),
        day(2.0),
        day(0.0),
        day(6.0),
        day(3.2),
    ];
    codex.today = codex.days[6];
    let mut copilot = ProviderSummary {
        provider: Provider::Copilot,
        found: true,
        top_model: "claude-sonnet-4.5".into(),
        ..ProviderSummary::default()
    };
    copilot.days = [2.0, 0.0, 1.0, 0.0, 3.0, 0.5, 1.2].map(day);
    copilot.today = copilot.days[6];
    let mut opencode = ProviderSummary {
        provider: Provider::OpenCode,
        found: true,
        top_model: "deepseek-v4.1-flash".into(),
        ..ProviderSummary::default()
    };
    opencode.days = [0.4, 1.1, 0.0, 0.9, 0.2, 1.5, 0.31].map(day);
    opencode.today = opencode.days[6];
    Summary {
        local_day: crate::screen_time::today(),
        providers: vec![claude, codex, copilot, opencode],
        live: vec![Live {
            provider: Provider::Claude,
            project: "zeta".into(),
            last_at: now,
        }],
        projects: vec![("zeta".into(), 406.0)],
    }
}
