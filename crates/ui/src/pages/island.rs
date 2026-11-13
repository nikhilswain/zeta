// SPDX-License-Identifier: GPL-3.0-or-later
//! The Island page: the island itself and its shelf.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IslandView {
    pub island_installed: bool,
    pub on: bool,
    pub hide_fullscreen: bool,
    pub shelf_installed: bool,
    pub shelf_count: usize,
    pub shake: bool,
    pub lyrics_online: bool,
    /// Index into [`POSITIONS`] and [`LOOKS`].
    pub position: usize,
    pub look: usize,
    pub open_on_click: bool,
    pub follow_app: bool,
}

/// The Island page's choices, in the order its lists show them.
pub const POSITIONS: [&str; 8] = [
    "top",
    "top-left",
    "top-right",
    "left",
    "right",
    "bottom",
    "bottom-left",
    "bottom-right",
];
pub const LOOKS: [&str; 3] = ["auto", "pill", "drop"];

pub fn index_of(list: &[&str], key: &str) -> usize {
    list.iter().position(|k| *k == key).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandChange {
    On(bool),
    HideFullscreen(bool),
    Shake(bool),
    LyricsOnline(bool),
    Position(usize),
    Look(usize),
    OpenOnClick(bool),
    FollowApp(bool),
    ClearShelf,
}

pub fn shelf_status(count: usize) -> String {
    match count {
        0 => "Empty. Drop files on the island to keep them here".into(),
        1 => "1 item on the shelf".into(),
        n => format!("{n} items on the shelf"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_status_counts_items() {
        assert_eq!(
            shelf_status(0),
            "Empty. Drop files on the island to keep them here"
        );
        assert_eq!(shelf_status(1), "1 item on the shelf");
        assert_eq!(shelf_status(4), "4 items on the shelf");
    }
}
