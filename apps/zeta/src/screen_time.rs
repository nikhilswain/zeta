// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen time: while the feature is installed, one thread looks every two
//! seconds at which program is in front and adds the time to today's log.
//! Time away is left out: no input for the chosen minutes (unless the front
//! app is playing sound), the lock screen, sleep. The log is `usage.json`
//! in the data root; it stays there when the feature is removed.

mod reminders;

use reminders::Notice;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeta_core::Feature;
use zeta_settings::Settings;
use zeta_usage::{Log, Sample, Tracker};

const EVERY: Duration = Duration::from_secs(2);
const SAVE_EVERY: Duration = Duration::from_secs(60);
const FILE: &str = "usage.json";

#[derive(Clone, PartialEq)]
struct Config {
    idle_ms: u64,
    count_sound: bool,
    skip: Vec<String>,
    reminders: BTreeMap<String, u32>,
}

#[derive(Default)]
struct Shared {
    /// Changes whenever the log does.
    version: u64,
    log: Log,
    config: Option<Config>,
    notice: Option<Notice>,
    /// Set by [`clear`]; the thread then deletes the file.
    cleared: bool,
    /// The log has changes the file does not.
    unsaved: bool,
}

struct Worker {
    root: PathBuf,
    running: Arc<AtomicBool>,
}

static SHARED: Mutex<Option<Arc<Mutex<Shared>>>> = Mutex::new(None);
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);

fn shared() -> Arc<Mutex<Shared>> {
    let mut slot = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    slot.get_or_insert_with(Default::default).clone()
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Today's day number in local time.
pub fn today() -> i64 {
    zeta_usage::day_number(unix_now(), zeta_win::utc_offset())
}

/// Start, stop or re-tune the watcher to match the settings. Cheap; called
/// on every tick.
pub fn sync(root: &Path, settings: &Settings, allowed: bool) {
    let wanted = allowed && settings.is_installed(Feature::ScreenTime);
    let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if !wanted {
        if let Some(old) = worker.take() {
            halt(&old);
        }
        return;
    }
    let options = &settings.screen_time;
    let config = Config {
        idle_ms: u64::from(options.idle_minutes.clamp(1, 60)) * 60_000,
        count_sound: options.count_sound,
        skip: options.skip.clone(),
        reminders: if settings.is_installed(Feature::Notch) && settings.island.enabled {
            options.reminders.clone()
        } else {
            BTreeMap::new()
        },
    };
    let state = shared();
    if let Ok(mut state) = state.lock()
        && state.config.as_ref() != Some(&config)
    {
        state.notice = None;
        state.version += 1;
        state.config = Some(config);
    }
    if worker.as_ref().is_some_and(|w| w.root == root) {
        return;
    }
    if let Some(old) = worker.take() {
        halt(&old);
    }
    let running = Arc::new(AtomicBool::new(true));
    let (alive, path) = (running.clone(), root.join(FILE));
    let spawned = std::thread::Builder::new()
        .name("zeta-screen-time".into())
        .spawn(move || watch(&path, &state, &alive));
    match spawned {
        Ok(_) => {
            *worker = Some(Worker {
                root: root.to_path_buf(),
                running,
            });
        }
        Err(err) => elog!("screen time: cannot start: {err}"),
    }
}

fn watch(path: &Path, state: &Arc<Mutex<Shared>>, alive: &AtomicBool) {
    let loaded: Log = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    if let Ok(mut state) = state.lock() {
        state.log = loaded;
        state.notice = None;
        state.log.prune(today());
        state.version += 1;
    }
    let mut watch = zeta_win::front::Watch::new();
    let mut tracker = Tracker::default();
    let mut names: std::collections::HashMap<String, String> = Default::default();
    let mut saved = Instant::now();
    while alive.load(Ordering::SeqCst) {
        let mut crossed = false;
        let config = state.lock().ok().and_then(|s| s.config.clone());
        if let Some(config) = config {
            let front = watch.front();
            let present = front.as_deref().is_some_and(|path| {
                zeta_win::idle_ms().is_none_or(|idle| idle < config.idle_ms)
                    || (config.count_sound && watch.sounding(path))
            });
            let name = front.as_deref().map(|path| {
                names
                    .entry(path.to_string())
                    .or_insert_with(|| watch.name(path))
                    .clone()
            });
            let sample = Sample {
                now: unix_now(),
                offset: zeta_win::utc_offset(),
                app: front.as_deref().zip(name.as_deref()),
                present,
            };
            if let Ok(mut state) = state.lock() {
                if state.cleared {
                    state.cleared = false;
                    tracker = Tracker::default();
                    let _ = std::fs::remove_file(path);
                    state.unsaved = false;
                }
                if let Some(change) = tracker.feed(&mut state.log, sample, &config.skip) {
                    if let Some(&minutes) = config.reminders.get(change.key)
                        && change.crossed(minutes)
                    {
                        let notice = Notice::new(&change.app.name, minutes, Instant::now());
                        state.notice = Some(notice);
                        crossed = true;
                    }
                    state.version += 1;
                    state.unsaved = true;
                }
            }
        }
        if crossed || saved.elapsed() >= SAVE_EVERY {
            save(path, state);
            saved = Instant::now();
        }
        let until = Instant::now() + EVERY;
        while alive.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Stop a watcher and write what it had. Whoever stops it saves, so two
/// threads never write the file at once.
fn halt(worker: &Worker) {
    worker.running.store(false, Ordering::SeqCst);
    save(&worker.root.join(FILE), &shared());
}

fn save(path: &Path, state: &Arc<Mutex<Shared>>) {
    let text = match state.lock() {
        Ok(mut state) if state.unsaved => {
            state.unsaved = false;
            state.log.prune(today());
            serde_json::to_vec(&state.log)
        }
        _ => return,
    };
    let Ok(text) = text else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn notice(now: Instant) -> Option<String> {
    let state = shared();
    let mut state = state.try_lock().ok()?;
    let message = state.notice.as_mut()?.message(now);
    if message.is_none() {
        state.notice = None;
    }
    message
}

/// Changes whenever the log does.
pub fn version() -> u64 {
    shared().lock().map_or(0, |state| state.version)
}

pub fn log() -> Log {
    shared()
        .lock()
        .map(|state| state.log.clone())
        .unwrap_or_default()
}

/// What is shown depends on something that changed (the apps left out).
pub fn touch() {
    if let Ok(mut state) = shared().lock() {
        state.version += 1;
    }
}

/// Forget everything recorded.
pub fn clear() {
    if let Ok(mut state) = shared().lock() {
        state.log = Log::default();
        state.notice = None;
        state.cleared = true;
        state.version += 1;
    }
}

/// The log without the apps left out. Their time stays on record, so
/// counting one again brings it back.
pub fn shown(skip: &[String]) -> Log {
    let mut log = log();
    for key in skip {
        log.forget(key);
    }
    log
}

/// The names of the apps left out, as the record knows them.
pub fn names(skip: &[String]) -> Vec<String> {
    let log = log();
    skip.iter()
        .map(|key| zeta_ui::window::skipped_name(&log, key))
        .collect()
}

/// Save now: Zeta is quitting.
pub fn stop() {
    let worker = WORKER.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(worker) = worker {
        halt(&worker);
    }
}

/// `zeta --screen-time`: what is in front now, read once. Changes nothing.
pub fn probe() -> i32 {
    let mut watch = zeta_win::front::Watch::new();
    match watch.front() {
        Some(path) => {
            out!("front: {} ({path})", watch.name(&path));
            out!("playing sound: {}", watch.sounding(&path));
        }
        None => out!("front: nothing (locked, or a program Windows will not name)"),
    }
    out!("idle: {:?} ms", zeta_win::idle_ms());
    0
}
