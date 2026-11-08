// SPDX-License-Identifier: GPL-3.0-or-later
//! What is downloading into a folder and what just arrived there, read from
//! the folder alone: browsers write a download under a partial name
//! (`.crdownload`, `.part`, ...) and rename it when it is done. Nothing here
//! asks a browser anything, so it works with every browser and on Linux.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// The names browsers give a file while it downloads: Chrome, Edge, Brave
/// and Vivaldi; Firefox; Opera; Safari; old Edge.
const PARTIAL: [&str; 5] = ["crdownload", "part", "opdownload", "download", "partial"];
/// Downloads followed at once.
pub const ACTIVE_KEPT: usize = 32;
/// A partial file this long unchanged is shown as stalled.
pub const STALLED_AFTER: Duration = Duration::from_secs(120);
/// A partial file this long unchanged was left behind by a download that
/// ended without cleaning up; it is not shown.
pub const ABANDONED_AFTER: Duration = Duration::from_secs(30 * 60);
/// How long a finished download is called new.
pub const NEW_FOR: Duration = Duration::from_secs(15);

/// One file in the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub modified: SystemTime,
}

impl Entry {
    pub fn partial(&self) -> bool {
        is_partial(&self.name)
    }
}

/// The name is one a browser writes while downloading.
pub fn is_partial(name: &str) -> bool {
    extension(name).is_some_and(|ext| PARTIAL.iter().any(|p| ext.eq_ignore_ascii_case(p)))
}

/// The file a partial name becomes; `None` while the browser has not named
/// it yet (Chrome's "Unconfirmed 123456.crdownload") or for a plain file.
pub fn final_name(name: &str) -> Option<&str> {
    if !is_partial(name) {
        return None;
    }
    let stem = &name[..name.rfind('.')?];
    let unnamed = stem
        .strip_prefix("Unconfirmed ")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()));
    (!stem.is_empty() && !unnamed).then_some(stem)
}

fn extension(name: &str) -> Option<&str> {
    let dot = name.rfind('.')?;
    (dot > 0).then(|| &name[dot + 1..])
}

/// The folder's files (not folders, not hidden ones), downloads in progress
/// first, then the rest newest first. Every finished file is kept, so one
/// that slides into the newest few is never taken for a new arrival.
pub fn scan(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut partial = Vec::new();
    let mut finished = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let Ok(meta) = item.metadata() else { continue };
        if !meta.is_file() || hidden(&meta) {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let entry = Entry {
            path: item.path(),
            name,
            bytes: meta.len(),
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        };
        if entry.partial() {
            // A directory listing has the size and date from when the file
            // was last closed; one being written is read from the file itself.
            let fresh = std::fs::metadata(&entry.path).ok();
            let entry = Entry {
                bytes: fresh.as_ref().map_or(entry.bytes, std::fs::Metadata::len),
                modified: fresh
                    .and_then(|meta| meta.modified().ok())
                    .unwrap_or(entry.modified),
                ..entry
            };
            let idle = SystemTime::now()
                .duration_since(entry.modified)
                .unwrap_or_default();
            if idle < ABANDONED_AFTER {
                partial.push(entry);
            }
        } else {
            finished.push(entry);
        }
    }
    let newest = |a: &Entry, b: &Entry| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name));
    partial.sort_by(newest);
    partial.truncate(ACTIVE_KEPT);
    finished.sort_by(newest);
    partial.extend(finished);
    Ok(partial)
}

#[cfg(windows)]
fn hidden(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn hidden(_meta: &std::fs::Metadata) -> bool {
    false
}

/// A download in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub path: PathBuf,
    /// The file it will be, or `None` while the browser has not named it.
    pub name: Option<String>,
    pub bytes: u64,
    /// Bytes a second, once two readings are a second apart.
    pub rate: Option<f64>,
    pub stalled: bool,
    /// The app downloading it, when the caller can tell.
    pub app: Option<String>,
}

/// A finished file in the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    /// It finished downloading while Zeta watched, within [`NEW_FOR`].
    pub new: bool,
}

#[derive(Debug, Clone, Copy)]
struct Progress {
    bytes: u64,
    /// The reading the rate is measured from.
    from: (u64, Instant),
    rate: Option<f64>,
    changed: Instant,
}

/// Follows one folder from scan to scan.
#[derive(Debug, Default)]
pub struct Tracker {
    /// Finished files at the last scan; `None` before the first.
    finished: Option<HashSet<PathBuf>>,
    active: HashMap<PathBuf, Progress>,
    arrived: Vec<(PathBuf, Instant)>,
}

impl Tracker {
    /// Take a new scan. Returns the files that finished since the last one;
    /// what was there at the first scan never counts.
    pub fn update(&mut self, entries: &[Entry], now: Instant) -> Vec<PathBuf> {
        let pending: HashSet<&str> = entries.iter().filter_map(|e| final_name(&e.name)).collect();
        // Firefox makes the finished file empty at the start, beside its
        // `.part`; it is not finished while that is there. An older file of
        // the same name, not empty, stays finished.
        let finished: HashSet<PathBuf> = entries
            .iter()
            .filter(|e| !e.partial() && !(e.bytes == 0 && pending.contains(e.name.as_str())))
            .map(|e| e.path.clone())
            .collect();
        let new: Vec<PathBuf> = match &self.finished {
            None => Vec::new(),
            Some(before) => {
                let mut new: Vec<PathBuf> = finished.difference(before).cloned().collect();
                new.sort();
                new
            }
        };
        self.arrived
            .retain(|(path, at)| now.duration_since(*at) < NEW_FOR && finished.contains(path));
        self.arrived
            .extend(new.iter().map(|path| (path.clone(), now)));
        self.finished = Some(finished);

        let mut active = HashMap::new();
        for entry in entries.iter().filter(|e| e.partial()) {
            let progress = match self.active.get(&entry.path) {
                None => Progress {
                    bytes: entry.bytes,
                    from: (entry.bytes, now),
                    rate: None,
                    changed: now,
                },
                Some(old) => {
                    let mut next = *old;
                    if entry.bytes != old.bytes {
                        next.changed = now;
                    }
                    next.bytes = entry.bytes;
                    let elapsed = now.duration_since(old.from.1).as_secs_f64();
                    if elapsed >= 1.0 {
                        let gained = entry.bytes.saturating_sub(old.from.0) as f64 / elapsed;
                        // Smoothed, so the figure does not jump each second.
                        next.rate = Some(old.rate.map_or(gained, |r| r * 0.6 + gained * 0.4));
                        next.from = (entry.bytes, now);
                    }
                    next
                }
            };
            active.insert(entry.path.clone(), progress);
        }
        self.active = active;
        new
    }

    fn is_finished(&self, path: &Path) -> bool {
        self.finished.as_ref().is_some_and(|set| set.contains(path))
    }

    /// Downloads in progress, newest first, as `entries` lists them.
    pub fn downloads(&self, entries: &[Entry], now: Instant) -> Vec<Download> {
        entries
            .iter()
            .filter(|e| e.partial())
            .filter_map(|e| {
                let progress = self.active.get(&e.path)?;
                Some(Download {
                    path: e.path.clone(),
                    name: final_name(&e.name).map(str::to_owned),
                    bytes: e.bytes,
                    rate: progress.rate,
                    stalled: now.duration_since(progress.changed) >= STALLED_AFTER,
                    app: None,
                })
            })
            .collect()
    }

    /// Finished files, at most `limit`: the ones that just arrived first
    /// (a browser can date a file by the server's copy, so it may not be the
    /// newest), then the newest.
    pub fn saved(&self, entries: &[Entry], now: Instant, limit: usize) -> Vec<Saved> {
        let is_new = |path: &Path| {
            self.arrived
                .iter()
                .any(|(arrived, at)| arrived == path && now.duration_since(*at) < NEW_FOR)
        };
        let finished = entries.iter().filter(|e| self.is_finished(&e.path));
        let (new, old): (Vec<&Entry>, Vec<&Entry>) = finished.partition(|e| is_new(&e.path));
        new.into_iter()
            .map(|e| (e, true))
            .chain(old.into_iter().map(|e| (e, false)))
            .take(limit)
            .map(|(e, new)| Saved {
                path: e.path.clone(),
                name: e.name.clone(),
                bytes: e.bytes,
                new,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, bytes: u64, age_s: u64) -> Entry {
        Entry {
            path: PathBuf::from("dl").join(name),
            name: name.into(),
            bytes,
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age_s),
        }
    }

    #[test]
    fn partial_names_and_what_they_become() {
        assert!(is_partial("setup.exe.crdownload"));
        assert!(is_partial("photo.JPG.part"));
        assert!(!is_partial("notes.txt"));
        assert!(!is_partial(".part"));
        assert_eq!(final_name("setup.exe.crdownload"), Some("setup.exe"));
        assert_eq!(final_name("Unconfirmed 812345.crdownload"), None);
        assert_eq!(
            final_name("Unconfirmed plans.pdf.crdownload"),
            Some("Unconfirmed plans.pdf")
        );
        assert_eq!(final_name("notes.txt"), None);
    }

    #[test]
    fn a_chrome_download_is_followed_then_arrives() {
        let t0 = Instant::now();
        let mut tracker = Tracker::default();
        let old = entry("old.zip", 10, 500);
        assert!(tracker.update(std::slice::from_ref(&old), t0).is_empty());

        let mut scan = vec![entry("Unconfirmed 4242.crdownload", 0, 0), old.clone()];
        assert!(
            tracker
                .update(&scan, t0 + Duration::from_secs(1))
                .is_empty()
        );
        let downloads = tracker.downloads(&scan, t0 + Duration::from_secs(1));
        assert_eq!(downloads.len(), 1);
        assert_eq!(downloads[0].name, None);

        scan[0] = entry("movie.mp4.crdownload", 1_000, 0);
        tracker.update(&scan, t0 + Duration::from_secs(2));
        scan[0].bytes = 3_000;
        tracker.update(&scan, t0 + Duration::from_secs(3));
        let downloads = tracker.downloads(&scan, t0 + Duration::from_secs(3));
        assert_eq!(downloads[0].name.as_deref(), Some("movie.mp4"));
        assert_eq!(downloads[0].rate, Some(2_000.0));

        scan[0] = entry("movie.mp4", 3_500, 0);
        let arrived = tracker.update(&scan, t0 + Duration::from_secs(4));
        assert_eq!(arrived, vec![PathBuf::from("dl").join("movie.mp4")]);
        assert!(
            tracker
                .downloads(&scan, t0 + Duration::from_secs(4))
                .is_empty()
        );
        let saved = tracker.saved(&scan, t0 + Duration::from_secs(4), 10);
        assert_eq!(saved.len(), 2);
        assert!(saved[0].new && !saved[1].new);
        let later = tracker.saved(&scan, t0 + Duration::from_secs(30), 10);
        assert!(!later[0].new);
    }

    #[test]
    fn firefox_empty_placeholder_is_not_an_arrival() {
        let t0 = Instant::now();
        let mut tracker = Tracker::default();
        tracker.update(&[], t0);
        let scan = [entry("song.mp3", 0, 0), entry("song.mp3.part", 400, 0)];
        assert!(
            tracker
                .update(&scan, t0 + Duration::from_secs(1))
                .is_empty()
        );
        assert!(tracker.saved(&scan, t0, 10).is_empty());
        let done = [entry("song.mp3", 900, 0)];
        assert_eq!(tracker.update(&done, t0 + Duration::from_secs(2)).len(), 1);
    }

    #[test]
    fn an_old_file_is_not_new_and_a_new_old_dated_one_comes_first() {
        let t0 = Instant::now();
        let mut tracker = Tracker::default();
        let scan = [entry("recent.txt", 5, 10), entry("movie.mp4", 900, 50)];
        tracker.update(&scan, t0);
        // A partial of the same name beside a real older file.
        let busy = [
            scan[0].clone(),
            scan[1].clone(),
            entry("movie.mp4.part", 9, 0),
        ];
        assert!(
            tracker
                .update(&busy, t0 + Duration::from_secs(1))
                .is_empty()
        );
        // A download dated long ago still comes first.
        let done = [
            scan[0].clone(),
            scan[1].clone(),
            entry("paper.pdf", 70, 9_000),
        ];
        assert_eq!(tracker.update(&done, t0 + Duration::from_secs(2)).len(), 1);
        let saved = tracker.saved(&done, t0 + Duration::from_secs(2), 2);
        assert_eq!(saved[0].name, "paper.pdf");
        assert!(saved[0].new);
    }

    #[test]
    fn a_download_that_stops_growing_is_stalled() {
        let t0 = Instant::now();
        let mut tracker = Tracker::default();
        let scan = [entry("big.iso.part", 50, 0)];
        tracker.update(&scan, t0);
        tracker.update(&scan, t0 + STALLED_AFTER);
        assert!(tracker.downloads(&scan, t0 + STALLED_AFTER)[0].stalled);
    }

    #[test]
    fn scan_lists_partials_first_and_skips_folders() {
        let dir = std::env::temp_dir().join(format!("zeta-downloads-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        std::fs::write(dir.join("b.bin.crdownload"), b"xx").unwrap();
        std::fs::write(dir.join(".hidden"), b"x").unwrap();
        let left = std::fs::File::create(dir.join("old.iso.part")).unwrap();
        left.set_modified(SystemTime::now() - ABANDONED_AFTER * 2)
            .unwrap();
        drop(left);
        let names: Vec<String> = scan(&dir).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["b.bin.crdownload", "a.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
