// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's mixer: each app's volume, the system volume and the mic
//! level, read on a worker thread only while the Mixer tab is open.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zeta_win::mixer::AppAudio;
use zeta_win::volume::{Level, Output};
use zeta_win::{mic, mixer};

/// Often enough for the level meters to move.
const POLL: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Desk {
    pub output: Option<Level>,
    pub mic: Option<Level>,
    pub apps: Vec<AppAudio>,
}

pub enum Change {
    App(String, f32),
    AppMute(String, bool),
    Output(f32),
    OutputMute(bool),
    Mic(f32),
    MicMute(bool),
}

type Latest = Arc<Mutex<(u64, Desk)>>;

/// Dropping it stops the thread.
pub struct Mixer {
    changes: Sender<Change>,
    latest: Latest,
    watching: Arc<AtomicBool>,
}

impl Mixer {
    pub fn start() -> Self {
        let (changes, inbox) = mpsc::channel();
        let latest: Latest = Arc::new(Mutex::new((0, Desk::default())));
        let watching = Arc::new(AtomicBool::new(false));
        let (shared, watched) = (latest.clone(), watching.clone());
        let spawned = std::thread::Builder::new()
            .name("zeta-mixer".into())
            .spawn(move || serve(&inbox, &shared, &watched));
        if let Err(err) = spawned {
            elog!("mixer: cannot start: {err}");
        }
        Self {
            changes,
            latest,
            watching,
        }
    }

    /// Read the levels only while someone looks.
    pub fn watch(&self, on: bool) {
        self.watching.store(on, Ordering::SeqCst);
    }

    pub fn send(&self, change: Change) {
        let _ = self.changes.send(change);
    }

    /// The desk with a counter that moves when it changes.
    pub fn now(&self) -> (u64, Desk) {
        self.latest
            .lock()
            .map(|latest| latest.clone())
            .unwrap_or_default()
    }
}

fn serve(inbox: &Receiver<Change>, latest: &Latest, watching: &AtomicBool) {
    zeta_win::web::init_thread();
    let mut output: Option<Output> = None;
    let mut opened = 0u32;
    loop {
        let wait = if watching.load(Ordering::SeqCst) {
            POLL
        } else {
            IDLE
        };
        match inbox.recv_timeout(wait) {
            Ok(change) => {
                // Drain a burst of drags, keeping each one's last value.
                let mut changes = vec![change];
                while let Ok(more) = inbox.try_recv() {
                    changes.push(more);
                }
                for change in latest_of_each(changes) {
                    apply(&change, &mut output);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if !watching.load(Ordering::SeqCst) {
            continue;
        }
        // The default output changes with headphones: reopen now and then.
        opened += 1;
        if output.is_none() || opened > 20 {
            output = Output::open().ok();
            opened = 0;
        }
        let desk = Desk {
            output: output.as_ref().and_then(|o| o.level().ok()),
            mic: mic::level().ok(),
            apps: mixer::list().unwrap_or_default(),
        };
        if let Ok(mut slot) = latest.lock()
            && slot.1 != desk
        {
            slot.0 += 1;
            slot.1 = desk;
        }
    }
}

/// A drag sends many levels for one control; only its last matters.
fn latest_of_each(changes: Vec<Change>) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    for change in changes {
        let same = |a: &Change| match (a, &change) {
            (Change::App(x, _), Change::App(y, _)) => x == y,
            (Change::Output(_), Change::Output(_)) | (Change::Mic(_), Change::Mic(_)) => true,
            _ => false,
        };
        if let Some(at) = kept.iter().position(same) {
            kept[at] = change;
        } else {
            kept.push(change);
        }
    }
    kept
}

fn apply(change: &Change, output: &mut Option<Output>) {
    if output.is_none() {
        *output = Output::open().ok();
    }
    let done = match change {
        Change::App(key, level) => mixer::set_volume(key, *level),
        Change::AppMute(key, muted) => mixer::set_muted(key, *muted),
        Change::Output(level) => match output {
            Some(o) => o.set_volume(*level),
            None => Ok(()),
        },
        Change::OutputMute(muted) => match output {
            Some(o) => o.set_muted(*muted),
            None => Ok(()),
        },
        Change::Mic(level) => mic::set_level(*level),
        Change::MicMute(muted) => mic::set_default_muted(*muted),
    };
    if let Err(err) = done {
        elog!("mixer: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_keeps_only_its_last_level() {
        let kept = latest_of_each(vec![
            Change::App("a".into(), 0.1),
            Change::Output(0.2),
            Change::App("a".into(), 0.3),
            Change::App("b".into(), 0.4),
            Change::Output(0.5),
        ]);
        let levels: Vec<f32> = kept
            .iter()
            .map(|c| match c {
                Change::App(_, v) | Change::Output(v) => *v,
                _ => -1.0,
            })
            .collect();
        assert_eq!(levels, [0.3, 0.5, 0.4]);
    }
}
