// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's Agents tab: coding agents' local logs read on a worker
//! thread while the feature is installed. Only new lines are read; what has
//! been read is cached in the data root and deleted when the feature goes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeta_agents::{Book, Prices, Summary};

const EVERY: Duration = Duration::from_secs(5);
const SAVE_EVERY: Duration = Duration::from_secs(300);
const CACHE: &str = "agents-cache.json";

/// (version, summary or `None` before the first read finishes).
type Latest = Arc<Mutex<(u64, Option<Summary>)>>;

/// Dropping it stops the thread and saves what was read.
pub struct Agents {
    latest: Latest,
    running: Arc<AtomicBool>,
    /// Set before stopping: the thread deletes the cache instead of saving.
    forgotten: Arc<AtomicBool>,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

impl Agents {
    pub fn start(data_root: PathBuf) -> Self {
        let cache = data_root.join(CACHE);
        let latest: Latest = Arc::new(Mutex::new((0, None)));
        let running = Arc::new(AtomicBool::new(true));
        let forgotten = Arc::new(AtomicBool::new(false));
        let (shared, alive, gone) = (latest.clone(), running.clone(), forgotten.clone());
        let path = cache;
        let spawned = std::thread::Builder::new()
            .name("zeta-agents".into())
            .spawn(move || {
                let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
                    elog!("agents: no home folder");
                    return;
                };
                let roots = zeta_agents::log_roots(&home);
                let prices = Prices::bundled();
                let mut book: Book = std::fs::read(&path)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default();
                let mut saved = Instant::now();
                let mut first = true;
                while alive.load(Ordering::SeqCst) {
                    let now = unix_now();
                    let read = book.refresh(&roots, now);
                    let summary = book.summary(now, i64::from(zeta_win::utc_offset()), &prices);
                    if let Ok(mut slot) = shared.lock()
                        && slot.1.as_ref() != Some(&summary)
                    {
                        slot.1 = Some(summary);
                        slot.0 += 1;
                    }
                    if (first && read > 0) || saved.elapsed() >= SAVE_EVERY {
                        save(&path, &book);
                        saved = Instant::now();
                    }
                    first = false;
                    let until = Instant::now() + EVERY;
                    while alive.load(Ordering::SeqCst) && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
                if gone.load(Ordering::SeqCst) {
                    let _ = std::fs::remove_file(&path);
                } else {
                    save(&path, &book);
                }
            });
        if let Err(err) = spawned {
            elog!("agents: cannot start: {err}");
        }
        Self {
            latest,
            running,
            forgotten,
        }
    }

    /// Changes whenever the summary does.
    pub fn version(&self) -> u64 {
        self.latest.lock().map_or(0, |slot| slot.0)
    }

    pub fn summary(&self) -> Option<Summary> {
        self.latest.lock().ok().and_then(|slot| slot.1.clone())
    }

    /// Stop and delete the cache (the feature was removed).
    pub fn forget(self) {
        self.forgotten.store(true, Ordering::SeqCst);
    }
}

impl Drop for Agents {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

fn save(path: &std::path::Path, book: &Book) {
    let Ok(text) = serde_json::to_vec(book) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}
