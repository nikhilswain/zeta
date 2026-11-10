// SPDX-License-Identifier: GPL-3.0-or-later
//! Calendar feeds, fetched on a worker thread: when the list changes, every
//! fifteen minutes, and on Refresh. Each feed's last good copy is kept in
//! `calendars\` in the data root so events show while offline.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use zeta_workspace::calendar::{self, Calendar, Occurrence};
use zeta_workspace::clock::Now;

const EVERY: Duration = Duration::from_secs(15 * 60);
const MAX_BYTES: u32 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const CACHE_DIR: &str = "calendars";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub name: String,
    pub url: String,
    /// Its events' colour, 0..6.
    pub color: u8,
}

/// How a feed is doing, for the settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedStatus {
    pub name: String,
    pub host: String,
    /// Why the last fetch failed; the kept copy is still shown.
    pub error: Option<String>,
    /// Unix seconds of the last good fetch (or of the kept copy).
    pub updated: Option<i64>,
    pub loaded: bool,
}

struct FeedState {
    feed: Feed,
    calendar: Option<Calendar>,
    error: Option<String>,
    updated: Option<i64>,
}

#[derive(Default)]
struct Shared {
    generation: u64,
    feeds: Vec<FeedState>,
}

enum Ask {
    Feeds(Vec<Feed>),
    Refresh,
}

pub struct Calendars {
    shared: Arc<Mutex<Shared>>,
    ask: Sender<Ask>,
    feeds: Vec<Feed>,
}

impl Calendars {
    pub fn start(dir: &Path, feeds: Vec<Feed>) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (ask, asked) = mpsc::channel();
        let (worker, cache) = (shared.clone(), dir.join(CACHE_DIR));
        let first = feeds.clone();
        let spawned = std::thread::Builder::new()
            .name("zeta-calendar".into())
            .spawn(move || {
                zeta_win::web::init_thread();
                let mut feeds = first;
                load_kept(&worker, &cache, &feeds);
                loop {
                    fetch_all(&worker, &cache, &feeds);
                    match asked.recv_timeout(EVERY) {
                        Ok(Ask::Feeds(new)) => {
                            feeds = new;
                            forget_others(&worker, &cache, &feeds);
                            load_kept(&worker, &cache, &feeds);
                        }
                        Ok(Ask::Refresh) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            });
        if let Err(err) = spawned {
            elog!("calendar: {err}");
        }
        Self { shared, ask, feeds }
    }

    /// Follow the settings; fetches again only when the list changed.
    pub fn set_feeds(&mut self, feeds: Vec<Feed>) {
        if feeds != self.feeds {
            self.feeds = feeds.clone();
            let _ = self.ask.send(Ask::Feeds(feeds));
        }
    }

    pub fn refresh(&self) {
        let _ = self.ask.send(Ask::Refresh);
    }

    pub fn generation(&self) -> u64 {
        self.shared.lock().map_or(0, |s| s.generation)
    }

    /// Every feed's occurrences overlapping `from..to`, soonest first.
    pub fn between(&self, from: i64, to: i64, now: Now) -> Vec<Occurrence> {
        let Ok(shared) = self.shared.lock() else {
            return Vec::new();
        };
        let mut all: Vec<Occurrence> = shared
            .feeds
            .iter()
            .filter_map(|f| f.calendar.as_ref().map(|c| (c, f.feed.color)))
            .flat_map(|(c, color)| {
                let mut list = c.between(from, to, now);
                for o in &mut list {
                    o.color = color;
                }
                list
            })
            .collect();
        all.sort_by_key(|o| (o.start, !o.all_day));
        all
    }

    pub fn statuses(&self) -> Vec<FeedStatus> {
        let Ok(shared) = self.shared.lock() else {
            return Vec::new();
        };
        self.feeds
            .iter()
            .map(|feed| {
                let state = shared.feeds.iter().find(|s| s.feed.url == feed.url);
                FeedStatus {
                    name: feed.name.clone(),
                    host: host(&feed.url),
                    error: state.and_then(|s| s.error.clone()),
                    updated: state.and_then(|s| s.updated),
                    loaded: state.is_some_and(|s| s.calendar.is_some()),
                }
            })
            .collect()
    }
}

thread_local! {
    static CALENDARS: RefCell<Option<Calendars>> = const { RefCell::new(None) };
}

/// Run the worker while Scratchpad is installed and feeds are listed.
pub fn sync(dir: &Path, installed: bool, feeds: Vec<Feed>) {
    CALENDARS.with(|slot| {
        let mut slot = slot.borrow_mut();
        if !installed || feeds.is_empty() {
            // The worker stops once it sees nobody is asking.
            *slot = None;
            return;
        }
        match slot.as_mut() {
            Some(calendars) => calendars.set_feeds(feeds),
            None => *slot = Some(Calendars::start(dir, feeds)),
        }
    });
}

/// Use the running feeds; None while there are none.
pub fn with<R>(f: impl FnOnce(&Calendars) -> R) -> Option<R> {
    CALENDARS.with(|slot| slot.borrow().as_ref().map(f))
}

/// The host of an address, the only part shown or logged: the rest is a
/// secret.
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Never the user name or token some addresses carry before the host.
    let host = authority.rsplit('@').next().unwrap_or("");
    host.to_ascii_lowercase()
}

fn kept_file(cache: &Path, url: &str) -> PathBuf {
    // FNV-1a: a stable name that does not repeat the secret address.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    cache.join(format!("{hash:016x}.ics"))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn state_of<'a>(shared: &'a mut Shared, feed: &Feed) -> &'a mut FeedState {
    if let Some(i) = shared.feeds.iter().position(|s| s.feed.url == feed.url) {
        shared.feeds[i].feed = feed.clone();
        return &mut shared.feeds[i];
    }
    shared.feeds.push(FeedState {
        feed: feed.clone(),
        calendar: None,
        error: None,
        updated: None,
    });
    shared.feeds.last_mut().expect("just pushed")
}

fn load_kept(shared: &Mutex<Shared>, cache: &Path, feeds: &[Feed]) {
    for feed in feeds {
        let path = kept_file(cache, &feed.url);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let updated = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        if let Ok(mut shared) = shared.lock() {
            let state = state_of(&mut shared, feed);
            if state.calendar.is_none() {
                state.calendar = Some(calendar::parse(&text));
                state.updated = updated;
                shared.generation += 1;
            }
        }
    }
}

/// Drop feeds no longer listed, and their kept copies.
fn forget_others(shared: &Mutex<Shared>, cache: &Path, feeds: &[Feed]) {
    if let Ok(mut shared) = shared.lock() {
        let before = shared.feeds.len();
        shared.feeds.retain(|s| {
            let keep = feeds.iter().any(|f| f.url == s.feed.url);
            if !keep {
                let _ = std::fs::remove_file(kept_file(cache, &s.feed.url));
            }
            keep
        });
        if shared.feeds.len() != before {
            shared.generation += 1;
        }
    }
}

fn fetch_all(shared: &Mutex<Shared>, cache: &Path, feeds: &[Feed]) {
    for feed in feeds {
        let result = fetch(&feed.url);
        let mut kept = None;
        let outcome = match result {
            Ok(text) => {
                let parsed = calendar::parse(&text);
                kept = Some(text);
                Ok(parsed)
            }
            Err(err) => {
                elog!("calendar {}: {err}", host(&feed.url));
                Err(err)
            }
        };
        if let Some(text) = kept {
            let path = kept_file(cache, &feed.url);
            let written = std::fs::create_dir_all(cache).and_then(|()| {
                let temporary = path.with_extension("ics.tmp");
                std::fs::write(&temporary, text)?;
                std::fs::rename(&temporary, &path)
            });
            if let Err(err) = written {
                elog!("calendar {}: keep: {err}", host(&feed.url));
            }
        }
        if let Ok(mut shared) = shared.lock() {
            let state = state_of(&mut shared, feed);
            match outcome {
                Ok(calendar) => {
                    state.calendar = Some(calendar);
                    state.error = None;
                    state.updated = Some(unix_now());
                }
                Err(err) => state.error = Some(err),
            }
            shared.generation += 1;
        }
    }
}

fn fetch(url: &str) -> Result<String, String> {
    match zeta_win::web::get_bytes(url, MAX_BYTES, TIMEOUT) {
        Ok(Some(bytes)) => {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if text.contains("BEGIN:VCALENDAR") {
                Ok(text)
            } else {
                Err("The address does not give a calendar".into())
            }
        }
        Ok(None) => Err("Nothing at that address (404)".into()),
        Err(err) => Err(match err {
            zeta_win::web::WebError::Status(code @ (401 | 403)) => {
                format!("Not allowed (HTTP {code}): copy the private address again")
            }
            other => other.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_hides_the_secret() {
        assert_eq!(
            host("https://calendar.google.com/x/basic.ics?k=1"),
            "calendar.google.com"
        );
        assert_eq!(host("HTTPS://user:token@Outlook.com/x.ics"), "outlook.com");
        assert_eq!(host("https://example.com#frag"), "example.com");
    }

    #[test]
    fn only_the_host_is_shown_and_kept_names_hide_the_address() {
        assert_eq!(
            host("https://calendar.google.com/calendar/ical/x%40gmail.com/private-abc/basic.ics"),
            "calendar.google.com"
        );
        let name = kept_file(Path::new("c"), "https://a.example/secret");
        let name = name.file_name().unwrap().to_string_lossy();
        assert!(!name.contains("secret") && name.ends_with(".ics"));
        assert_ne!(
            kept_file(Path::new("c"), "https://a.example/1"),
            kept_file(Path::new("c"), "https://a.example/2")
        );
    }
}
