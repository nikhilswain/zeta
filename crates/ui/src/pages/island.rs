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
    /// Index into [`BORDERS`] and [`BORDER_COLORS`].
    pub border: usize,
    pub border_color: usize,
    pub border_animated: bool,
}

pub const BORDERS: [&str; 3] = ["off", "line", "gradient"];
pub const BORDER_COLORS: [(&str, [u8; 3]); 6] = [
    ("white", [255, 255, 255]),
    ("blue", [76, 194, 255]),
    ("purple", [179, 136, 255]),
    ("green", [108, 203, 95]),
    ("orange", [255, 169, 77]),
    ("pink", [255, 111, 177]),
];

pub fn border_rgb(key: &str) -> [u8; 3] {
    BORDER_COLORS
        .iter()
        .find(|c| c.0 == key)
        .map_or(BORDER_COLORS[0].1, |c| c.1)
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
    Border(usize),
    BorderColor(usize),
    BorderAnimated(bool),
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
