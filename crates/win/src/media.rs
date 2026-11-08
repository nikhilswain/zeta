// SPDX-License-Identifier: GPL-3.0-or-later
//! What is playing, from Windows' media controls (the ones behind the volume
//! flyout), and play/pause/skip for it. A worker thread polls the current
//! session; the UI reads the latest snapshot and sends commands.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::outputs::{self, Device};
use crate::volume::{Level, Output};

/// Album art, decoded and scaled down for the island.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Art {
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA.
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    /// The playing app, readable ("Spotify", "Chrome").
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    /// The app takes a new position.
    pub can_seek: bool,
    /// None when the app has no shuffle switch.
    pub shuffle: Option<bool>,
    /// None when the app has no repeat switch.
    pub repeat: Option<Repeat>,
    /// The system output, shown with the player; None when there is none.
    pub volume: Option<Level>,
    /// Apps with a media session; above 1, the user can switch between them.
    pub sources: u32,
    /// The sound outputs, refreshed every few seconds.
    pub outputs: Vec<Device>,
    /// Where playback was when sampled, and the track length; 0 when unknown.
    pub position_ms: u64,
    pub duration_ms: u64,
    pub art: Option<Art>,
}

impl NowPlaying {
    fn same_track(&self, other: &NowPlaying) -> bool {
        self.app == other.app && self.title == other.title && self.artist == other.artist
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    /// The whole list or album.
    All,
    /// This one track.
    One,
}

impl Repeat {
    /// The next mode on a press, the order players cycle through.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    PlayPause,
    Next,
    Previous,
    /// Jump to this far into the track.
    Seek(u64),
    Shuffle(bool),
    Repeat(Repeat),
    /// The system output's volume, 0..1.
    Volume(f32),
    Mute(bool),
    /// Follow the next app with a media session.
    NextSource,
    /// Play to this sound output (its id) from now on.
    Output(String),
}

/// A readable app name from an app user model ID.
pub fn app_label(id: &str) -> String {
    let file = id.rsplit(['\\', '/']).next().unwrap_or(id);
    let name = match file.split_once('!') {
        // A Store app: "Publisher.Package_hash!App.Entry" -> "Entry".
        Some((_, entry)) => entry.rsplit('.').next().unwrap_or(entry),
        None => {
            let lower = file.to_ascii_lowercase();
            if lower.ends_with(".exe") {
                &file[..file.len() - 4]
            } else {
                file
            }
        }
    };
    let mut chars = name.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Media".into(),
    }
}

/// The latest snapshot, with a counter that moves on every change.
type Latest = Arc<Mutex<(u64, Option<NowPlaying>)>>;

/// The running media watcher; dropping it stops the thread.
pub struct Media {
    commands: Sender<Option<Command>>,
    latest: Latest,
}

impl Media {
    pub fn start() -> Media {
        let (commands, inbox) = mpsc::channel();
        let latest: Latest = Arc::new(Mutex::new((0, None)));
        let shared = latest.clone();
        let spawned = std::thread::Builder::new()
            .name("zeta-media".into())
            .spawn(move || watch(&inbox, &shared));
        if let Err(err) = spawned {
            eprintln!("media: cannot start: {err}");
        }
        Media { commands, latest }
    }

    /// The snapshot, when it changed since `seen`; with its new counter.
    pub fn changed(&self, seen: u64) -> Option<(u64, Option<NowPlaying>)> {
        let latest = self.latest.lock().ok()?;
        (latest.0 != seen).then(|| latest.clone())
    }

    /// The latest snapshot.
    pub fn now(&self) -> Option<NowPlaying> {
        self.latest.lock().ok()?.1.clone()
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(Some(command));
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.commands.send(None);
    }
}

const POLL: Duration = Duration::from_millis(400);

fn watch(inbox: &Receiver<Option<Command>>, latest: &Latest) {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: this thread's own apartment, for the volume control.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut reader = Reader::default();
    loop {
        let now = reader.read();
        if let Ok(mut slot) = latest.lock()
            && slot.1 != now
        {
            slot.0 += 1;
            slot.1 = now;
        }
        match inbox.recv_timeout(POLL) {
            Ok(Some(command)) => {
                reader.run(command);
                // A dragged slider sends many; take them all before reading.
                loop {
                    match inbox.try_recv() {
                        Ok(Some(command)) => reader.run(command),
                        Ok(None) | Err(mpsc::TryRecvError::Disconnected) => return,
                        Err(mpsc::TryRecvError::Empty) => break,
                    }
                }
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode as RepeatMode;

#[derive(Default)]
struct Reader {
    manager: Option<Manager>,
    last: Option<NowPlaying>,
    /// Polls spent on the current track's cover.
    art_tries: u32,
    /// Reads that failed in a row while a session existed.
    errors: u32,
    output: Option<Output>,
    /// Polls since the output was opened.
    output_age: u32,
    /// The app the user switched to, instead of the one Windows picks.
    chosen: Option<String>,
    /// Listed whenever the output is reopened.
    devices: Vec<Device>,
}

/// Polls between reopening the default output, to follow a new one.
const OUTPUT_POLLS: u32 = 12;

impl Reader {
    fn session(&mut self) -> Option<Session> {
        if self.manager.is_none() {
            self.manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
        }
        let manager = self.manager.as_ref()?;
        if let Some(chosen) = &self.chosen {
            let found = manager.GetSessions().ok().and_then(|sessions| {
                sessions.into_iter().find(|session| {
                    session
                        .SourceAppUserModelId()
                        .is_ok_and(|id| id == chosen.as_str())
                })
            });
            if found.is_some() {
                return found;
            }
            self.chosen = None;
        }
        manager.GetCurrentSession().ok()
    }

    fn source_ids(&self) -> Vec<String> {
        let Some(sessions) = self.manager.as_ref().and_then(|m| m.GetSessions().ok()) else {
            return Vec::new();
        };
        sessions
            .into_iter()
            .filter_map(|session| session.SourceAppUserModelId().ok())
            .map(|id| id.to_string())
            .collect()
    }

    fn read(&mut self) -> Option<NowPlaying> {
        let Some(session) = self.session() else {
            self.last = None;
            return None;
        };
        let mut now = match snapshot(&session) {
            Ok(now) => now,
            // A getter failing once is noise: show what was there a moment ago.
            Err(_) if self.errors < 3 => {
                self.errors += 1;
                return self.last.clone();
            }
            Err(_) => {
                self.last = None;
                return None;
            }
        };
        self.errors = 0;
        now.volume = self.level();
        now.outputs = self.devices.clone();
        now.sources = u32::try_from(self.source_ids().len()).unwrap_or(u32::MAX);
        let same = self.last.as_ref().is_some_and(|last| last.same_track(&now));
        if !same {
            self.art_tries = 0;
        }
        now.art = self
            .last
            .as_ref()
            .filter(|_| same)
            .and_then(|last| last.art.clone());
        if art_due(same, self.art_tries) {
            self.art_tries += 1;
            // The newest cover wins; a failed fetch keeps the one shown.
            if let Some(cover) = art(&session) {
                now.art = Some(cover);
            }
        }
        self.last = Some(now.clone());
        Some(now)
    }

    fn output(&mut self) -> Option<&Output> {
        self.output_age += 1;
        if self.output_age > OUTPUT_POLLS {
            self.output = None;
        }
        if self.output.is_none() {
            self.output_age = 0;
            self.output = Output::open().ok();
            // A failed listing keeps the last one rather than hiding the picker.
            if let Ok(devices) = outputs::list() {
                self.devices = devices;
            }
        }
        self.output.as_ref()
    }

    fn level(&mut self) -> Option<Level> {
        let level = self.output()?.level();
        if level.is_err() {
            self.output = None;
        }
        level.ok()
    }

    fn run(&mut self, command: Command) {
        if let Command::Output(id) = &command {
            if let Err(err) = outputs::choose(id) {
                eprintln!("media: choosing an output failed: {err}");
            }
            // The volume follows the new default; reopen it and list again.
            self.output = None;
            return;
        }
        if let Command::Volume(_) | Command::Mute(_) = command {
            let done = match (self.output.as_ref(), &command) {
                (Some(output), Command::Volume(volume)) => output.set_volume(*volume),
                (Some(output), Command::Mute(muted)) => output.set_muted(*muted),
                _ => return,
            };
            if let Err(err) = done {
                eprintln!("media: {command:?} failed: {err}");
                self.output = None;
            }
            return;
        }
        let Some(session) = self.session() else {
            return;
        };
        if command == Command::NextSource {
            let current = session
                .SourceAppUserModelId()
                .map(|id| id.to_string())
                .unwrap_or_default();
            self.chosen = next_source(&self.source_ids(), &current);
            return;
        }
        let sent = match &command {
            Command::PlayPause => session.TryTogglePlayPauseAsync(),
            Command::Next => session.TrySkipNextAsync(),
            Command::Previous => session.TrySkipPreviousAsync(),
            Command::Seek(ms) => seek(&session, *ms),
            Command::Shuffle(on) => session.TryChangeShuffleActiveAsync(*on),
            Command::Volume(_) | Command::Mute(_) | Command::NextSource | Command::Output(_) => {
                return;
            }
            Command::Repeat(mode) => session.TryChangeAutoRepeatModeAsync(match mode {
                Repeat::Off => RepeatMode::None,
                Repeat::All => RepeatMode::List,
                Repeat::One => RepeatMode::Track,
            }),
        };
        if let Err(err) = sent.and_then(|op| op.get()) {
            eprintln!("media: {command:?} failed: {err}");
        }
    }
}

/// Polls spent fetching a track's cover: apps often publish it a moment
/// after the title, and some never do.
const ART_TRIES: u32 = 5;

/// Fetch the cover on this poll? `tries`: polls already spent on this track.
fn art_due(same_track: bool, tries: u32) -> bool {
    !same_track || tries < ART_TRIES
}

/// 100 ns ticks to milliseconds.
fn ticks_ms(ticks: i64) -> u64 {
    u64::try_from(ticks / 10_000).unwrap_or(0)
}

fn snapshot(session: &Session) -> windows::core::Result<NowPlaying> {
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let timeline = session.GetTimelineProperties()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let mut position = ticks_ms(timeline.Position()?.Duration);
    let duration = ticks_ms(timeline.EndTime()?.Duration - timeline.StartTime()?.Duration);
    // Apps report the position now and then; add the time since, while playing.
    if playing && let Ok(updated) = timeline.LastUpdatedTime() {
        let since = ticks_ms(now_ticks() - updated.UniversalTime);
        if since < 24 * 3600 * 1000 {
            position += since;
        }
    }
    Ok(NowPlaying {
        app: app_label(&session.SourceAppUserModelId()?.to_string()),
        title: props.Title()?.to_string(),
        album: props
            .AlbumTitle()
            .map(|a| a.to_string())
            .unwrap_or_default(),
        artist: props.Artist()?.to_string(),
        playing,
        can_previous: controls.IsPreviousEnabled()?,
        can_next: controls.IsNextEnabled()?,
        can_seek: controls.IsPlaybackPositionEnabled()? && duration > 0,
        shuffle: if controls.IsShuffleEnabled()? {
            Some(
                info.IsShuffleActive()
                    .and_then(|on| on.Value())
                    .unwrap_or(false),
            )
        } else {
            None
        },
        repeat: if controls.IsRepeatEnabled()? {
            let mode = info.AutoRepeatMode().and_then(|mode| mode.Value());
            Some(match mode {
                Ok(RepeatMode::List) => Repeat::All,
                Ok(RepeatMode::Track) => Repeat::One,
                _ => Repeat::Off,
            })
        } else {
            None
        },
        position_ms: if duration > 0 {
            position.min(duration)
        } else {
            position
        },
        duration_ms: duration,
        art: None,
        volume: None,
        sources: 1,
        outputs: Vec::new(),
    })
}

/// The app after `current` among those with a session, wrapping round.
fn next_source(ids: &[String], current: &str) -> Option<String> {
    let at = ids.iter().position(|id| id == current);
    let next = at.map_or(0, |at| (at + 1) % ids.len().max(1));
    ids.get(next).cloned()
}

fn seek(
    session: &Session,
    ms: u64,
) -> windows::core::Result<windows::Foundation::IAsyncOperation<bool>> {
    let start = session.GetTimelineProperties()?.StartTime()?.Duration;
    session.TryChangePlaybackPositionAsync(start + ms_ticks(ms))
}

fn ms_ticks(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX / 10_000) * 10_000
}

/// Now in Windows' DateTime ticks (100 ns since 1601).
fn now_ticks() -> i64 {
    const UNIX_TO_1601_SECS: i64 = 11_644_473_600;
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    (unix.as_secs() as i64 + UNIX_TO_1601_SECS) * 10_000_000 + i64::from(unix.subsec_nanos() / 100)
}

/// The track's cover, scaled to fit 128 px.
fn art(session: &Session) -> Option<Art> {
    use windows::Storage::Streams::DataReader;
    const MAX_BYTES: u64 = 16 << 20;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_BYTES {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let picture = image::load_from_memory(&bytes)
        .ok()?
        .thumbnail(128, 128)
        .to_rgba8();
    Some(Art {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

/// Print what is playing; a read-only check of this module on a real machine.
pub fn probe() -> Option<NowPlaying> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    // SAFETY: the calling thread's apartment, for the volume control.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    Reader::default().read()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_is_fetched_for_a_new_track_then_left_alone() {
        assert!(art_due(false, 7), "a new track always asks");
        for tries in 0..ART_TRIES {
            assert!(
                art_due(true, tries),
                "covers can arrive late: keep asking a while"
            );
        }
        assert!(
            !art_due(true, ART_TRIES),
            "a track without a cover stops asking"
        );
    }

    #[test]
    fn switching_apps_goes_round_them_all() {
        let ids: Vec<String> = ["Spotify.exe", "Arc.exe", "vlc.exe"]
            .map(String::from)
            .into();
        assert_eq!(next_source(&ids, "Spotify.exe").as_deref(), Some("Arc.exe"));
        assert_eq!(next_source(&ids, "vlc.exe").as_deref(), Some("Spotify.exe"));
        assert_eq!(
            next_source(&ids, "gone.exe").as_deref(),
            Some("Spotify.exe"),
            "an app that went away starts the round again"
        );
        assert_eq!(next_source(&[], "Spotify.exe"), None);
    }

    #[test]
    fn repeat_cycles_like_a_player() {
        assert_eq!(Repeat::Off.next(), Repeat::All);
        assert_eq!(Repeat::All.next(), Repeat::One);
        assert_eq!(Repeat::One.next(), Repeat::Off);
    }

    #[test]
    fn app_ids_read_as_app_names() {
        assert_eq!(app_label("Spotify.exe"), "Spotify");
        assert_eq!(app_label("chrome"), "Chrome");
        assert_eq!(app_label("C:\\Apps\\Arc\\Arc.exe"), "Arc");
        assert_eq!(
            app_label("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "ZuneMusic"
        );
        assert_eq!(
            app_label("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(app_label(""), "Media");
    }
}
