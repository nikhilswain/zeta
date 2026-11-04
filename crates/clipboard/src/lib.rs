// SPDX-License-Identifier: GPL-3.0-or-later
//! Clipboard history: the model and its file.
//!
//! Text first, platform-neutral on purpose. The Win32 side (reading the
//! clipboard, the listener, sensitive-format filtering) lives in `zed-win`;
//! everything a user could disagree about is here and tested without an OS.
//!
//! Rules, matching upstream where it has one:
//! * an identical newest entry is ignored, not duplicated;
//! * re-copying an older entry moves it to the front;
//! * entries longer than [`MAX_TEXT_CHARS`] are rejected (upstream caps at 1M);
//! * the list keeps [`DEFAULT_CAPACITY`] entries, evicting the oldest unpinned;
//! * loading sanitizes: empty/oversized entries dropped, duplicates collapsed.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Longest single entry we keep, in characters.
pub const MAX_TEXT_CHARS: usize = 1_000_000;

/// How many entries a fresh history keeps.
pub const DEFAULT_CAPACITY: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub text: String,
    /// Unix seconds, for ordering and display.
    pub at: u64,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    #[serde(default = "default_capacity")]
    pub capacity: usize,
    /// Newest first.
    #[serde(default)]
    pub entries: Vec<Entry>,
}

const fn default_capacity() -> usize {
    DEFAULT_CAPACITY
}

impl Default for History {
    fn default() -> Self {
        Self {
            capacity: DEFAULT_CAPACITY,
            entries: Vec::new(),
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

        // Re-copying an old entry promotes it instead of duplicating it.
        self.entries.retain(|entry| entry.text != text);
        self.entries.insert(
            0,
            Entry {
                text: text.to_string(),
                at,
                pinned: false,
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
        self.entries.retain(|entry| entry.pinned);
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

    /// Drop one entry. Returns true when the index existed.
    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.entries.len() {
            self.entries.remove(index);
            true
        } else {
            false
        }
    }

    /// Indices of the entries whose text contains `query`, newest first.
    pub fn matching(&self, query: &str) -> Vec<usize> {
        let needle = query.trim().to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| needle.is_empty() || entry.text.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect()
    }

    /// Evict the oldest unpinned entries beyond capacity.
    fn trim(&mut self) {
        while self.entries.len() > self.capacity {
            match self.entries.iter().rposition(|entry| !entry.pinned) {
                Some(index) => {
                    self.entries.remove(index);
                }
                None => break,
            }
        }
    }

    /// Clamp and drop anything inconsistent, then trim. Called on load only.
    pub fn sanitize(&mut self) -> usize {
        let before = self.entries.len();
        self.capacity = self.capacity.clamp(1, 10_000);
        self.entries.retain(|entry| {
            !entry.text.trim().is_empty() && entry.text.chars().count() <= MAX_TEXT_CHARS
        });

        // Collapse duplicates, keeping the most recent occurrence.
        let mut seen = std::collections::HashSet::new();
        let mut keep = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            if seen.insert(entry.text.clone()) {
                keep.push(entry);
            }
        }
        self.entries = keep;
        self.trim();
        before - self.entries.len()
    }

    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut history: Self = serde_json::from_str(&text).unwrap_or_default();
                history.sanitize();
                history
            }
            Err(_) => Self::default(),
        }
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
            entries: vec![
                Entry {
                    text: String::new(),
                    at: 0,
                    pinned: false,
                },
                Entry {
                    text: "fine".into(),
                    at: 1,
                    pinned: false,
                },
                Entry {
                    text: "fine".into(),
                    at: 2,
                    pinned: false,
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
        assert_eq!(history.matching("  "), vec![0, 1, 2]);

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
    fn save_then_load_round_trips() {
        let directory = std::env::temp_dir().join(format!("zed-clipboard-{}", std::process::id()));
        let path = directory.join("clipboard.json");
        let mut history = history_with(&["alpha", "beta"]);
        history.entries[0].pinned = true;

        history.save(&path).expect("save");
        assert_eq!(History::load(&path), history);

        // Corrupt file means an empty history, not a crash.
        fs::write(&path, b"{not json").unwrap();
        assert_eq!(History::load(&path), History::default());

        let _ = fs::remove_dir_all(&directory);
    }
}
