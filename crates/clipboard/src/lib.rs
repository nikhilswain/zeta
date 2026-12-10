// SPDX-License-Identifier: GPL-3.0-or-later
//! Clipboard history: the model and its file.
//!
//! Text first, platform-neutral on purpose. The Win32 side (reading the
//! clipboard, the listener, sensitive-format filtering) lives in `zeta-win`;
//! everything a user could disagree about is here and tested without an OS.
//!
//! Rules, matching upstream where it has one:
//! * an identical newest entry is ignored, not duplicated;
//! * re-copying an older entry moves it to the front;
//! * entries longer than [`MAX_TEXT_CHARS`] are rejected (upstream caps at 1M);
//! * the list keeps [`DEFAULT_CAPACITY`] entries, evicting the oldest unpinned;
//! * loading sanitizes: empty/oversized entries dropped, duplicates collapsed.

#![forbid(unsafe_code)]

pub mod links;

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Longest single entry we keep, in characters.
pub const MAX_TEXT_CHARS: usize = 1_000_000;

/// How many entries a fresh history keeps.
pub const DEFAULT_CAPACITY: usize = 200;
/// Pictures are kept as raw bitmaps, so a few screenshots are tens of
/// megabytes. Past this total, the oldest unpinned pictures go.
pub const MAX_IMAGE_BYTES: usize = 200_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Text payload; empty for an image entry.
    pub text: String,
    /// Unix seconds, for ordering and display.
    pub at: u64,
    pub pinned: bool,
    /// Image payload, when this entry came from a copy of a picture.
    #[serde(default)]
    pub image: Option<ImageMeta>,
}

impl Entry {
    /// One line for a list: the text, or what the picture is.
    pub fn label(&self, max_chars: usize) -> String {
        match &self.image {
            None => self
                .text
                .chars()
                .take(max_chars)
                .collect::<String>()
                .replace(['\r', '\n'], " "),
            Some(image) => format!(
                "[image {}x{} - {:.1} MB]",
                image.width,
                image.height,
                image.bytes as f64 / 1_000_000.0
            ),
        }
    }
}

/// Where an image entry's bytes live, beside the history file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageMeta {
    /// File name inside `clipboard-images/` (raw `CF_DIB` bytes).
    pub file: String,
    /// Same picture as PNG, when the source offered it.
    #[serde(default)]
    pub png: Option<String>,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    /// Content hash, so copying the same picture twice does not duplicate it.
    pub hash: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    #[serde(default = "default_capacity")]
    pub capacity: usize,
    /// Newest first.
    #[serde(default)]
    pub entries: Vec<Entry>,
    /// Directory holding image payloads; set by [`History::load`] and never
    /// persisted.
    #[serde(skip)]
    image_dir: Option<std::path::PathBuf>,
}

const fn default_capacity() -> usize {
    DEFAULT_CAPACITY
}

impl Default for History {
    fn default() -> Self {
        Self {
            capacity: DEFAULT_CAPACITY,
            entries: Vec::new(),
            image_dir: None,
        }
    }
}

impl History {
    /// Record a copy. Returns true when the list changed.
    pub fn push(&mut self, text: &str, at: u64) -> bool {
        if text.trim().is_empty() || text.chars().count() > MAX_TEXT_CHARS {
            return false;
        }
        if self.entries.first().is_some_and(|entry| entry.text == text) {
            return false;
        }

        // Re-copying an old entry promotes it instead of duplicating it, pin and all.
        let pinned = self
            .entries
            .iter()
            .any(|entry| entry.text == text && entry.pinned);
        self.entries.retain(|entry| entry.text != text);
        self.entries.insert(
            0,
            Entry {
                text: text.to_string(),
                at,
                pinned,
                image: None,
            },
        );
        self.trim();
        true
    }

    /// Record a picture. Repeating the same copy is ignored.
    pub fn push_image(&mut self, image: ImageMeta, at: u64) -> bool {
        if self
            .entries
            .first()
            .and_then(|entry| entry.image.as_ref())
            .is_some_and(|newest| newest.hash == image.hash)
        {
            return false;
        }
        let same = |entry: &Entry| entry.image.as_ref().map(|other| other.hash) == Some(image.hash);
        let pinned = self.entries.iter().any(|entry| same(entry) && entry.pinned);
        self.entries.retain(|entry| !same(entry));
        self.entries.insert(
            0,
            Entry {
                text: String::new(),
                at,
                pinned,
                image: Some(image),
            },
        );
        self.trim();
        true
    }

    /// Newest first, the order the panel would show.
    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        let mut kept = Vec::with_capacity(self.entries.len());
        let mut dropped = Vec::new();
        for entry in self.entries.drain(..) {
            if entry.pinned {
                kept.push(entry);
            } else {
                dropped.push(entry);
            }
        }
        self.entries = kept;
        for entry in &dropped {
            self.forget_files(entry);
        }
    }

    /// FNV-1a of the payload, used to recognise the same picture twice.
    pub fn content_hash(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        hash
    }

    /// Pin or unpin one entry. Returns true when it changed.
    pub fn set_pinned(&mut self, index: usize, pinned: bool) -> bool {
        match self.entries.get_mut(index) {
            Some(entry) if entry.pinned != pinned => {
                entry.pinned = pinned;
                true
            }
            _ => false,
        }
    }

    /// Drop one entry, and its image files. Returns true when it existed.
    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.entries.len() {
            let entry = self.entries.remove(index);
            self.forget_files(&entry);
            true
        } else {
            false
        }
    }

    /// Delete the payload files of an entry that is leaving the history.
    fn forget_files(&self, entry: &Entry) {
        let (Some(dir), Some(image)) = (&self.image_dir, &entry.image) else {
            return;
        };
        let _ = fs::remove_file(dir.join(&image.file));
        if let Some(png) = &image.png {
            let _ = fs::remove_file(dir.join(png));
        }
    }

    /// Indices of the entries whose text contains `query`: pinned ones first, each part newest first.
    pub fn matching(&self, query: &str) -> Vec<usize> {
        let needle = query.trim().to_lowercase();
        let mut found: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| needle.is_empty() || entry.text.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect();
        found.sort_by_key(|&index| !self.entries[index].pinned);
        found
    }

    /// Evict the oldest unpinned entries beyond capacity.
    fn trim(&mut self) {
        while self.entries.len() > self.capacity {
            match self.entries.iter().rposition(|entry| !entry.pinned) {
                Some(index) => {
                    let entry = self.entries.remove(index);
                    self.forget_files(&entry);
                }
                None => break,
            }
        }
        while self.image_bytes() > MAX_IMAGE_BYTES {
            // The newest entry stays, whatever its size.
            let oldest = self
                .entries
                .iter()
                .enumerate()
                .skip(1)
                .rfind(|(_, entry)| entry.image.is_some() && !entry.pinned);
            match oldest {
                Some((index, _)) => {
                    let entry = self.entries.remove(index);
                    self.forget_files(&entry);
                }
                None => break,
            }
        }
    }

    /// What the stored pictures take, as their bitmaps.
    pub fn image_bytes(&self) -> usize {
        self.entries
            .iter()
            .filter_map(|entry| entry.image.as_ref())
            .map(|image| image.bytes)
            .sum()
    }

    /// Delete picture files no entry points at (left by a crash between
    /// writing a picture and saving the list). Returns how many went. A file
    /// written in the last minute may be a picture still on its way in.
    pub fn sweep_images(&self) -> usize {
        let Some(dir) = &self.image_dir else {
            return 0;
        };
        let Ok(files) = fs::read_dir(dir) else {
            return 0;
        };
        let kept: Vec<&str> = self
            .entries
            .iter()
            .filter_map(|entry| entry.image.as_ref())
            .flat_map(|image| std::iter::once(image.file.as_str()).chain(image.png.as_deref()))
            .collect();
        files
            .flatten()
            .filter(|file| {
                let name = file.file_name();
                let name = name.to_string_lossy();
                let settled = file
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() >= 60));
                (name.ends_with(".dib") || name.ends_with(".png"))
                    && settled
                    && !kept.contains(&name.as_ref())
                    && fs::remove_file(file.path()).is_ok()
            })
            .count()
    }

    /// Clamp and drop anything inconsistent, then trim. Called on load only.
    pub fn sanitize(&mut self) -> usize {
        let before = self.entries.len();
        self.capacity = self.capacity.clamp(1, 10_000);
        // An image entry carries no text, which is not the same as being empty.
        self.entries.retain(|entry| {
            entry.image.is_some()
                || (!entry.text.trim().is_empty() && entry.text.chars().count() <= MAX_TEXT_CHARS)
        });

        // Collapse duplicates, keeping the most recent occurrence. Pictures are
        // keyed by content hash, text by its text.
        let mut seen = std::collections::HashSet::new();
        let mut keep = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            let key = match &entry.image {
                Some(image) => format!("image:{}", image.hash),
                None => format!("text:{}", entry.text),
            };
            if seen.insert(key) {
                keep.push(entry);
            }
        }
        self.entries = keep;
        self.trim();
        before - self.entries.len()
    }

    pub fn load(path: &Path) -> Self {
        let image_dir = path.parent().map(|parent| parent.join("clipboard-images"));
        // Loading deletes no files: another copy of the program may be
        // the one running. What `sanitize` drops is left to `sweep_images`.
        let mut history: Self = match fs::read_to_string(path) {
            Ok(text) => {
                let mut history: Self = serde_json::from_str(&text).unwrap_or_default();
                history.sanitize();
                history
            }
            Err(_) => Self::default(),
        };
        history.image_dir = image_dir;
        history
    }

    /// Atomic replace, so a crash cannot truncate history.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec(self)?)?;
        fs::rename(&temporary, path)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn recopying_a_pinned_entry_keeps_its_pin() {
        let mut history = History::default();
        history.push("address", 1);
        history.push("other", 2);
        history.set_pinned(1, true);
        assert!(history.push("address", 3));
        assert_eq!(history.entries[0].text, "address");
        assert!(
            history.entries[0].pinned,
            "copying a pin back must not unpin it"
        );
    }

    use super::*;

    fn history_with(texts: &[&str]) -> History {
        let mut history = History::default();
        for (index, text) in texts.iter().enumerate() {
            history.push(text, index as u64);
        }
        history
    }

    #[test]
    fn newest_first_and_empty_or_repeat_is_ignored() {
        let mut history = History::default();
        assert!(history.push("one", 1));
        assert!(history.push("two", 2));
        assert!(
            !history.push("two", 3),
            "same newest entry is not duplicated"
        );
        assert!(!history.push("   ", 4), "blank is not history");
        let texts: Vec<&str> = history.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["two", "one"]);
    }

    #[test]
    fn re_copying_an_old_entry_promotes_it() {
        let mut history = history_with(&["a", "b", "c"]);
        assert!(history.push("a", 9));
        let texts: Vec<&str> = history.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["a", "c", "b"]);
    }

    #[test]
    fn capacity_evicts_the_oldest_unpinned_entry() {
        let mut history = History {
            capacity: 2,
            ..History::default()
        };
        history.push("old", 1);
        history.push("pinned", 2);
        history.entries[0].pinned = true;
        history.push("new", 3);
        history.push("newer", 4);

        let texts: Vec<&str> = history.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            texts,
            ["newer", "pinned"],
            "pinned survives, old entries go"
        );
    }

    #[test]
    fn oversized_and_empty_entries_are_rejected() {
        let mut history = History::default();
        let huge = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(!history.push(&huge, 1));
        assert!(history.push("fine", 2));

        let mut loaded = History {
            capacity: 5000,
            image_dir: None,
            entries: vec![
                Entry {
                    text: String::new(),
                    at: 0,
                    pinned: false,
                    image: None,
                },
                Entry {
                    text: "fine".into(),
                    at: 1,
                    pinned: false,
                    image: None,
                },
                Entry {
                    text: "fine".into(),
                    at: 2,
                    pinned: false,
                    image: None,
                },
            ],
        };
        let dropped = loaded.sanitize();
        assert_eq!(dropped, 2);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].at, 1);
        assert_eq!(loaded.capacity, 5000);
    }

    #[test]
    fn pinning_deleting_and_searching() {
        let mut history = history_with(&["apple", "banana", "apple pie"]);
        // newest first: apple pie, banana, apple
        assert!(history.set_pinned(1, true));
        assert!(!history.set_pinned(1, true), "already pinned");
        assert_eq!(history.entries[1].text, "banana");
        assert!(history.entries[1].pinned);

        assert_eq!(history.matching("apple"), vec![0, 2]);
        assert_eq!(history.matching("BAN"), vec![1]);
        assert_eq!(
            history.matching("  "),
            vec![1, 0, 2],
            "pinned first, then newest first"
        );

        assert!(history.remove(2));
        assert!(!history.remove(9));
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn clear_keeps_pins() {
        let mut history = history_with(&["a", "b"]); // newest first: ["b", "a"]
        history.entries[1].pinned = true; // pin "a"
        history.clear();
        assert_eq!(history.len(), 1);
        assert_eq!(history.entries[0].text, "a");
    }

    #[test]
    fn an_image_survives_a_save_and_load() {
        let directory =
            std::env::temp_dir().join(format!("zeta-image-roundtrip-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("clipboard.json");

        let mut history = History::load(&path);
        history.push_image(
            ImageMeta {
                file: "a.dib".into(),
                png: None,
                width: 4,
                height: 3,
                bytes: 64,
                hash: 42,
            },
            7,
        );
        history.save(&path).unwrap();

        let loaded = History::load(&path);
        assert_eq!(loaded.entries.len(), 1, "an image is not an empty entry");
        assert_eq!(loaded.entries[0].image.as_ref().map(|i| i.hash), Some(42));
        assert_eq!(loaded.entries[0].label(40), "[image 4x3 - 0.0 MB]");
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn images_dedupe_and_drop_their_files() {
        let directory = std::env::temp_dir().join(format!("zeta-images-{}", std::process::id()));
        let images = directory.join("clipboard-images");
        fs::create_dir_all(&images).unwrap();
        let path = directory.join("clipboard.json");

        let meta = |hash: u64| ImageMeta {
            file: format!("{hash}.dib"),
            png: Some(format!("{hash}.png")),
            width: 800,
            height: 600,
            bytes: 1_152_000,
            hash,
        };
        fs::write(images.join("7.dib"), b"dib").unwrap();
        fs::write(images.join("7.png"), b"png").unwrap();

        let mut history = History::load(&path);
        assert!(history.push_image(meta(7), 1));
        assert!(!history.push_image(meta(7), 2), "same picture twice");
        assert_eq!(history.len(), 1);
        assert_eq!(history.entries[0].label(40), "[image 800x600 - 1.2 MB]");

        history.remove(0);
        assert!(
            !images.join("7.dib").exists(),
            "payload removed with the entry"
        );
        assert!(!images.join("7.png").exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn pictures_past_the_size_cap_go_oldest_first_and_orphans_are_swept() {
        let directory =
            std::env::temp_dir().join(format!("zeta-images-cap-{}", std::process::id()));
        let images = directory.join("clipboard-images");
        fs::create_dir_all(&images).unwrap();
        let mut history = History::load(&directory.join("clipboard.json"));
        let big = |hash: u64| ImageMeta {
            file: format!("{hash}.dib"),
            png: None,
            width: 1,
            height: 1,
            bytes: MAX_IMAGE_BYTES / 2 - 1,
            hash,
        };
        for hash in 1..=3u64 {
            fs::write(images.join(format!("{hash}.dib")), b"dib").unwrap();
        }
        history.push_image(big(1), 1);
        history.set_pinned(0, true);
        history.push("text stays", 2);
        history.push_image(big(2), 3);
        assert_eq!(history.entries.len(), 3, "two pictures fit");
        history.push_image(big(3), 4);
        let left: Vec<u64> = history
            .entries
            .iter()
            .filter_map(|e| e.image.as_ref().map(|i| i.hash))
            .collect();
        assert_eq!(left, [3, 1], "the oldest unpinned picture went");
        assert!(!images.join("2.dib").exists());
        assert!(history.entries.iter().any(|e| e.text == "text stays"));

        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        for name in ["stray.dib", "notes.txt", "1.dib", "3.dib"] {
            let path = images.join(name);
            fs::write(&path, b"x").unwrap();
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        fs::write(images.join("fresh.dib"), b"x").unwrap();
        assert_eq!(history.sweep_images(), 1);
        assert!(
            images.join("fresh.dib").exists(),
            "a file just written is left"
        );
        assert!(images.join("1.dib").exists() && images.join("3.dib").exists());
        assert!(
            images.join("notes.txt").exists(),
            "only its own kinds of file"
        );
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn image_capacity_eviction_removes_files() {
        let directory =
            std::env::temp_dir().join(format!("zeta-images-evict-{}", std::process::id()));
        let images = directory.join("clipboard-images");
        fs::create_dir_all(&images).unwrap();
        let path = directory.join("clipboard.json");

        let mut history = History::load(&path);
        history.capacity = 1;
        for hash in 1..=2u64 {
            fs::write(images.join(format!("{hash}.dib")), b"dib").unwrap();
            history.push_image(
                ImageMeta {
                    file: format!("{hash}.dib"),
                    png: None,
                    width: 10,
                    height: 10,
                    bytes: 40,
                    hash,
                },
                hash,
            );
        }
        assert_eq!(history.len(), 1);
        assert!(!images.join("1.dib").exists(), "evicted payload removed");
        assert!(images.join("2.dib").exists());
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn save_then_load_round_trips() {
        let directory = std::env::temp_dir().join(format!("zeta-clipboard-{}", std::process::id()));
        let path = directory.join("clipboard.json");
        let mut history = history_with(&["alpha", "beta"]);
        history.entries[0].pinned = true;

        history.save(&path).expect("save");
        let loaded = History::load(&path);
        assert_eq!(loaded.entries, history.entries);
        assert_eq!(loaded.capacity, history.capacity);
        assert!(
            loaded.image_dir.is_some(),
            "loading sets the payload directory"
        );

        // Corrupt file means an empty history, not a crash.
        fs::write(&path, b"{not json").unwrap();
        let recovered = History::load(&path);
        assert!(
            recovered.entries.is_empty(),
            "corrupt file means an empty history"
        );

        let _ = fs::remove_dir_all(&directory);
    }
}
