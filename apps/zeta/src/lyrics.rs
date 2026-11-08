// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks lyrics up on lrclib.net on a worker thread, one song at a time.
//! Only asked while the lyrics are open and the user has allowed it; a
//! newer song replaces an older request that has not gone out yet.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zeta_lyrics::{Lyrics, Track};
use zeta_win::web::{self, Fetched};

const MAX_BYTES: u32 = 1 << 20;
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Lyrics(Lyrics),
    Nothing,
    Failed,
}

type Latest = Arc<Mutex<Option<(Track, Found)>>>;

/// Dropping it ends the thread after any request in flight.
pub struct LyricsService {
    requests: Sender<Track>,
    latest: Latest,
}

impl LyricsService {
    pub fn start() -> Self {
        let (requests, inbox) = mpsc::channel();
        let latest: Latest = Arc::new(Mutex::new(None));
        let shared = latest.clone();
        let spawned = std::thread::Builder::new()
            .name("zeta-lyrics".into())
            .spawn(move || serve(&inbox, &shared));
        if let Err(err) = spawned {
            elog!("lyrics: cannot start: {err}");
        }
        Self { requests, latest }
    }

    pub fn ask(&self, track: Track) {
        let _ = self.requests.send(track);
    }

    /// The answer for this track, once there is one.
    pub fn answer(&self, track: &Track) -> Option<Found> {
        let latest = self.latest.lock().ok()?;
        latest
            .as_ref()
            .filter(|(asked, _)| asked == track)
            .map(|(_, found)| found.clone())
    }
}

fn serve(inbox: &Receiver<Track>, latest: &Latest) {
    web::init_thread();
    while let Ok(mut track) = inbox.recv() {
        // Only the newest song matters.
        while let Ok(newer) = inbox.try_recv() {
            track = newer;
        }
        let found = look_up(&track);
        if let Ok(mut slot) = latest.lock() {
            *slot = Some((track, found));
        }
    }
}

/// The exact lookup first, then a checked search.
fn look_up(track: &Track) -> Found {
    let Some(exact) = zeta_lyrics::get_url(track) else {
        return Found::Nothing;
    };
    match web::get(&exact, MAX_BYTES, TIMEOUT) {
        Ok(Fetched::Body(body)) => {
            if let Some(lyrics) = zeta_lyrics::from_get(&body, track) {
                return Found::Lyrics(lyrics);
            }
        }
        Ok(Fetched::NotFound) => {}
        Err(err) => {
            elog!("lyrics: lookup failed: {err}");
            return Found::Failed;
        }
    }
    let Some(search) = zeta_lyrics::search_url(track) else {
        return Found::Nothing;
    };
    match web::get(&search, MAX_BYTES, TIMEOUT) {
        Ok(Fetched::Body(body)) => {
            zeta_lyrics::from_search(&body, track).map_or(Found::Nothing, Found::Lyrics)
        }
        Ok(Fetched::NotFound) => Found::Nothing,
        Err(err) => {
            elog!("lyrics: search failed: {err}");
            Found::Failed
        }
    }
}

/// `zeta --lyrics-probe "<title>" "<artist>" [album] [seconds]`: one lookup,
/// printed; checks the whole path against the real service.
pub fn probe(args: &[String]) -> i32 {
    let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
    let track = Track {
        title: arg(1),
        artist: arg(2),
        album: arg(3),
        duration_ms: arg(4).parse::<u64>().map_or(0, |s| s * 1000),
    };
    web::init_thread();
    if !track.is_searchable() {
        out!("usage: zeta --lyrics-probe \"<title>\" \"<artist>\" [album] [seconds]");
        return 2;
    }
    match look_up(&track) {
        Found::Lyrics(Lyrics::Synced(lines)) => {
            out!("timed lyrics, {} lines", lines.len());
            for line in lines.iter().take(4) {
                out!("  {:>6} ms  {}", line.at_ms.unwrap_or(0), line.text);
            }
            0
        }
        Found::Lyrics(Lyrics::Plain(lines)) => {
            out!(
                "plain lyrics, {} lines; first: {:?}",
                lines.len(),
                lines.first()
            );
            0
        }
        Found::Lyrics(Lyrics::Instrumental) => {
            out!("instrumental");
            0
        }
        Found::Nothing => {
            out!("no lyrics found");
            1
        }
        Found::Failed => {
            out!("lookup failed");
            1
        }
    }
}
