// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Downloads tab: the Downloads folder looked at once a second
//! on a worker thread, while the feature is installed. Read-only.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeta_downloads::{Download, Saved, Tracker};

const EVERY: Duration = Duration::from_secs(1);
/// Finished files the tab lists.
pub const SAVED_SHOWN: usize = 12;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// `None` while the folder cannot be found or read.
    pub folder: Option<PathBuf>,
    pub downloads: Vec<Download>,
    pub saved: Vec<Saved>,
}

type Latest = Arc<Mutex<(u64, Status)>>;

/// Dropping it stops the thread.
pub struct Watcher {
    latest: Latest,
    running: Arc<AtomicBool>,
}

impl Watcher {
    pub fn start() -> Self {
        let latest: Latest = Arc::new(Mutex::new((0, Status::default())));
        let running = Arc::new(AtomicBool::new(true));
        let (shared, alive) = (latest.clone(), running.clone());
        let spawned = std::thread::Builder::new()
            .name("zeta-downloads".into())
            .spawn(move || {
                let mut tracker = Tracker::default();
                while alive.load(Ordering::SeqCst) {
                    // Asked each time, so a moved Downloads folder is followed.
                    let folder = zeta_win::downloads_folder();
                    let status = look(folder.as_deref(), &mut tracker);
                    if let Ok(mut slot) = shared.lock()
                        && (slot.0 == 0 || slot.1 != status)
                    {
                        slot.1 = status;
                        slot.0 += 1;
                    }
                    std::thread::sleep(EVERY);
                }
            });
        if let Err(err) = spawned {
            elog!("downloads: cannot start: {err}");
        }
        Self { latest, running }
    }

    /// Moves on each time what the tab shows changes; 0 before the first look.
    pub fn count(&self) -> u64 {
        self.latest.lock().map(|slot| slot.0).unwrap_or(0)
    }

    pub fn now(&self) -> Status {
        self.latest
            .lock()
            .map(|slot| slot.1.clone())
            .unwrap_or_default()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

fn look(folder: Option<&std::path::Path>, tracker: &mut Tracker) -> Status {
    let Some(folder) = folder else {
        return Status::default();
    };
    let Ok(entries) = zeta_downloads::scan(folder) else {
        return Status::default();
    };
    let now = Instant::now();
    tracker.update(&entries, now);
    Status {
        folder: Some(folder.to_path_buf()),
        downloads: tracker.downloads(&entries, now),
        saved: tracker.saved(&entries, now, SAVED_SHOWN),
    }
}
