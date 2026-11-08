// SPDX-License-Identifier: GPL-3.0-or-later
//! The island's shelf: files parked for dragging into another app.
//!
//! Items reference files where they are; the shelf never copies, moves or
//! deletes them. Items whose file is gone are pruned.

pub mod keep;
pub mod picture;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MAX_ITEMS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub path: PathBuf,
    /// Unix seconds.
    pub added: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    /// Newest first.
    pub items: Vec<Item>,
    next_id: u64,
}

impl Shelf {
    /// Add files at the front; a file already on the shelf moves to the front.
    /// Returns how many items were added or moved.
    pub fn add_paths(&mut self, paths: &[PathBuf], now: u64) -> usize {
        let mut fresh = Vec::with_capacity(paths.len());
        for path in paths {
            if fresh.iter().any(|item: &Item| same_file(&item.path, path)) {
                continue;
            }
            self.items.retain(|item| !same_file(&item.path, path));
            self.next_id += 1;
            fresh.push(Item {
                id: self.next_id,
                path: path.clone(),
                added: now,
            });
        }
        let added = fresh.len();
        fresh.append(&mut self.items);
        fresh.truncate(MAX_ITEMS);
        self.items = fresh;
        added
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Drop items whose file no longer exists; returns how many went.
    pub fn prune(&mut self, exists: impl Fn(&Path) -> bool) -> usize {
        let before = self.items.len();
        self.items.retain(|item| exists(&item.path));
        before - self.items.len()
    }

    /// A missing or unreadable file is an empty shelf; a corrupt one is left
    /// on disk untouched until the next change overwrites it.
    pub fn load(path: &Path) -> Self {
        let mut shelf: Self = fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        shelf.items.truncate(MAX_ITEMS);
        let top = shelf.items.iter().map(|item| item.id).max().unwrap_or(0);
        shelf.next_id = shelf.next_id.max(top);
        shelf
    }

    /// Atomic replace, so a crash cannot truncate the shelf.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec(self)?)?;
        fs::rename(&temporary, path)
    }
}

/// The file was deleted or moved. Any other error (an unplugged drive, an
/// offline share, no access) keeps the item: the file may come back.
pub fn is_gone(path: &Path) -> bool {
    matches!(fs::metadata(path), Err(err) if err.kind() == io::ErrorKind::NotFound)
}

/// Windows paths compare without case.
fn same_file(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    } else {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> PathBuf {
        PathBuf::from(format!(r"D:\Work\{name}"))
    }

    fn names(shelf: &Shelf) -> Vec<String> {
        shelf
            .items
            .iter()
            .map(|i| i.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn new_files_go_to_the_front_in_drop_order() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.add_paths(&[p("a.png")], 1), 1);
        assert_eq!(shelf.add_paths(&[p("b.pdf"), p("c.txt")], 2), 2);
        assert_eq!(names(&shelf), ["b.pdf", "c.txt", "a.png"]);
        let ids: Vec<u64> = shelf.items.iter().map(|i| i.id).collect();
        assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2]);
    }

    #[test]
    fn dropping_a_file_again_moves_it_instead_of_doubling() {
        let mut shelf = Shelf::default();
        shelf.add_paths(&[p("a.png"), p("b.pdf")], 1);
        shelf.add_paths(&[p("B.PDF")], 2);
        assert_eq!(names(&shelf), ["B.PDF", "a.png"]);
        assert_eq!(shelf.items[0].added, 2);
    }

    #[test]
    fn the_shelf_keeps_the_newest_two_hundred() {
        let mut shelf = Shelf::default();
        let many: Vec<PathBuf> = (0..205).map(|i| p(&format!("{i}.txt"))).collect();
        shelf.add_paths(&many[..5], 1);
        shelf.add_paths(&many[5..], 2);
        assert_eq!(shelf.items.len(), MAX_ITEMS);
        assert!(!names(&shelf).contains(&"0.txt".to_string()));
        assert_eq!(names(&shelf)[0], "5.txt");
    }

    #[test]
    fn only_a_missing_file_is_gone() {
        let dir = std::env::temp_dir();
        assert!(!is_gone(&dir));
        assert!(is_gone(
            &dir.join(format!("zeta-no-such-{}", std::process::id()))
        ));
        // A path that cannot be read for another reason (bad name) is kept.
        assert!(!is_gone(Path::new("bad|name?*")));
    }

    #[test]
    fn remove_clear_and_prune() {
        let mut shelf = Shelf::default();
        shelf.add_paths(&[p("a"), p("gone"), p("c")], 1);
        let id = shelf.items[2].id;
        assert!(shelf.remove(id));
        assert!(!shelf.remove(id));
        assert_eq!(shelf.prune(|path| !path.ends_with("gone")), 1);
        assert_eq!(names(&shelf), ["a"]);
        shelf.clear();
        assert!(shelf.items.is_empty());
    }

    #[test]
    fn saved_shelves_load_back_and_keep_counting_ids() {
        let dir = std::env::temp_dir().join(format!("zeta-shelf-{}", std::process::id()));
        let file = dir.join("shelf.json");
        let mut shelf = Shelf::default();
        shelf.add_paths(&[p("a"), p("b")], 7);
        shelf.save(&file).unwrap();
        let mut back = Shelf::load(&file);
        assert_eq!(back, shelf);
        back.add_paths(&[p("c")], 8);
        assert!(back.items[0].id > shelf.items[0].id.max(shelf.items[1].id));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_corrupt_file_loads_empty_and_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("zeta-shelf-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shelf.json");
        fs::write(&file, "{not json").unwrap();
        assert!(Shelf::load(&file).items.is_empty());
        assert!(Shelf::load(&dir.join("missing.json")).items.is_empty());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{not json");
        fs::remove_dir_all(&dir).unwrap();
    }
}
