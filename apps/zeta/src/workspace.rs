// SPDX-License-Identifier: GPL-3.0-or-later
//! The Workspace's notes and tasks, held once on the UI thread and shared
//! by the scratchpad window, the island's Workspace tab and the settings
//! page. Changes are written half a second after the last one, and at quit.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zeta_settings::{Settings, TodayCard};
use zeta_ui::island::today::{self, CardChoice, CardKind};
use zeta_ui::slint;
use zeta_workspace::clock::Now;
use zeta_workspace::notes::Notebook;
use zeta_workspace::store;
use zeta_workspace::tasks::TaskList;

const SAVE_AFTER: Duration = Duration::from_millis(500);

pub struct State {
    dir: PathBuf,
    pub notes: Notebook,
    pub tasks: TaskList,
    notes_dirty: bool,
    tasks_dirty: bool,
    /// Moves on every change, so views know to redraw.
    pub generation: u64,
    /// The last write failed; the data is still in memory.
    pub save_failed: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static SAVE: slint::Timer = slint::Timer::default();
}

/// The time and the local offset now.
pub fn now() -> Now {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    Now {
        unix,
        offset: zeta_win::utc_offset(),
    }
}

/// Use the Workspace, loading it from `dir` the first time.
pub fn with<R>(dir: &Path, f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let state = slot.get_or_insert_with(|| State {
            dir: dir.to_path_buf(),
            notes: store::load_notes(dir),
            tasks: store::load_tasks(dir, now()),
            notes_dirty: false,
            tasks_dirty: false,
            generation: 1,
            save_failed: false,
        });
        f(state)
    })
}

/// How many changes there have been; 0 before the Workspace is loaded.
pub fn generation() -> u64 {
    STATE.with(|slot| slot.borrow().as_ref().map_or(0, |s| s.generation))
}

impl State {
    pub fn notes_changed(&mut self) {
        self.notes_dirty = true;
        self.changed();
    }

    pub fn tasks_changed(&mut self) {
        self.tasks_dirty = true;
        self.changed();
    }

    fn changed(&mut self) {
        self.generation += 1;
        SAVE.with(|timer| timer.start(slint::TimerMode::SingleShot, SAVE_AFTER, flush));
    }

    fn write(&mut self) {
        let mut failed = false;
        if self.notes_dirty {
            match store::save_notes(&self.dir, &self.notes) {
                Ok(()) => self.notes_dirty = false,
                Err(err) => {
                    elog!("workspace: notes: {err}");
                    failed = true;
                }
            }
        }
        if self.tasks_dirty {
            match store::save_tasks(&self.dir, &self.tasks) {
                Ok(()) => self.tasks_dirty = false,
                Err(err) => {
                    elog!("workspace: tasks: {err}");
                    failed = true;
                }
            }
        }
        if failed != self.save_failed {
            self.save_failed = failed;
            self.generation += 1;
        }
    }
}

/// The Today cards as arranged, or the default arrangement.
pub fn card_choices(settings: &Settings) -> Vec<CardChoice> {
    let saved = &settings.workspace.cards;
    if saved.is_empty() {
        return today::default_choices(!settings.workspace.calendars.is_empty());
    }
    today::complete(
        saved
            .iter()
            .filter_map(|card| {
                Some(CardChoice {
                    kind: CardKind::from_key(&card.kind)?,
                    on: card.on,
                    wide: card.wide,
                })
            })
            .collect(),
    )
}

/// The arrangement as it is saved.
pub fn saved_cards(choices: &[CardChoice]) -> Vec<TodayCard> {
    choices
        .iter()
        .map(|c| TodayCard {
            kind: c.kind.key().into(),
            on: c.on,
            wide: c.wide,
        })
        .collect()
}

/// Write what changed now (the save timer, and at quit).
pub fn flush() {
    SAVE.with(slint::Timer::stop);
    STATE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.write();
        }
    });
}
