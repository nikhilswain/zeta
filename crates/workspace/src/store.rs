// SPDX-License-Identifier: GPL-3.0-or-later
//! The Workspace's files in the data root: `notes.json` and `tasks.json`,
//! written beside and renamed over so a crash never leaves half a file.

use std::io;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::clock::Now;
use crate::notes::Notebook;
use crate::tasks::TaskList;

pub const NOTES: &str = "notes.json";
pub const TASKS: &str = "tasks.json";
/// The single pad from before there were several.
pub const OLD_SCRATCHPAD: &str = "scratchpad.txt";

/// The notebook; the old single scratchpad becomes its first pad.
pub fn load_notes(dir: &Path) -> Notebook {
    let path = dir.join(NOTES);
    if path.exists() {
        let mut book: Notebook = read(&path).unwrap_or_default();
        book.repair();
        return book;
    }
    let old = dir.join(OLD_SCRATCHPAD);
    match std::fs::read_to_string(&old) {
        Ok(text) => {
            let changed = std::fs::metadata(&old)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            Notebook::with_text(&text, changed)
        }
        Err(_) => Notebook::default(),
    }
}

pub fn load_tasks(dir: &Path, now: Now) -> TaskList {
    let mut list: TaskList = read(&dir.join(TASKS)).unwrap_or_default();
    list.repair(now);
    list
}

pub fn save_notes(dir: &Path, book: &Notebook) -> io::Result<()> {
    write(&dir.join(NOTES), book)
}

pub fn save_tasks(dir: &Path, list: &TaskList) -> io::Result<()> {
    write(&dir.join(TASKS), list)
}

/// A file that will not parse is copied to `*.json.broken` first, so the
/// next save cannot be the end of it.
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(&text) {
        Ok(value) => Some(value),
        Err(_) => {
            let _ = std::fs::copy(path, path.with_extension("json.broken"));
            None
        }
    }
}

fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_scratchpad_becomes_the_first_pad_and_files_round_trip() {
        let dir = std::env::temp_dir().join(format!("zeta-workspace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(OLD_SCRATCHPAD), "call the bank").unwrap();
        let mut book = load_notes(&dir);
        assert_eq!(book.selected().unwrap().text, "call the bank");
        book.add();
        save_notes(&dir, &book).unwrap();
        assert_eq!(load_notes(&dir), book);

        let now = Now {
            unix: 1_800_000_000,
            offset: 0,
        };
        let mut tasks = load_tasks(&dir, now);
        tasks.add("Ship it", now);
        save_tasks(&dir, &tasks).unwrap();
        assert_eq!(load_tasks(&dir, now), tasks);

        std::fs::write(dir.join(TASKS), "{ not json").unwrap();
        assert!(load_tasks(&dir, now).tasks.is_empty());
        let kept = std::fs::read_to_string(dir.join(TASKS).with_extension("json.broken")).unwrap();
        assert_eq!(kept, "{ not json", "a file that won't parse is kept aside");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
