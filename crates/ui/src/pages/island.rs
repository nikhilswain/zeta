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
    /// Index into [`MENUS`].
    pub menu: usize,
    pub quick: bool,
    /// Left, right and below, three each: 0 for nothing, else one more
    /// than an index into `island::quick::ACTIONS`.
    pub quick_slots: [usize; 9],
    /// Every section, in the island's order.
    pub sections: Vec<SectionView>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectionView {
    pub name: &'static str,
    pub icon: &'static str,
    pub shown: bool,
    /// The feature behind it is installed.
    pub installed: bool,
    /// Its colour in the list.
    pub tint: [u8; 3],
}

/// A colour per section, so the list can be scanned by eye.
const TINTS: [(&str, [u8; 3]); 9] = [
    ("workspace", [214, 158, 20]),
    ("shelf", [50, 173, 230]),
    ("clipboard", [162, 132, 94]),
    ("music", [255, 55, 95]),
    ("timer", [48, 176, 160]),
    ("mixer", [175, 82, 222]),
    ("system", [52, 199, 89]),
    ("downloads", [10, 132, 255]),
    ("agents", [217, 120, 87]),
];

/// The page's list of sections; `installed` answers for a section's key.
pub fn sections(
    order: &[String],
    hidden: &[String],
    installed: impl Fn(&str) -> bool,
) -> Vec<SectionView> {
    crate::island::quick::ordered(order)
        .into_iter()
        .filter_map(|key| {
            let action = crate::island::quick::action(key)?;
            Some(SectionView {
                name: action.1,
                icon: action.2,
                shown: !hidden.iter().any(|h| h == key),
                installed: installed(key),
                tint: TINTS
                    .iter()
                    .find(|t| t.0 == key)
                    .map_or([128, 128, 128], |t| t.1),
            })
        })
        .collect()
}

pub const MENUS: [&str; 2] = ["tabs", "grid"];

/// The slot numbers for a side's keys.
pub fn quick_slots(keys: &[String]) -> [usize; 3] {
    let mut slots = [0; 3];
    for (slot, key) in slots.iter_mut().zip(keys) {
        *slot = crate::island::quick::ACTIONS
            .iter()
            .position(|a| a.0 == key)
            .map_or(0, |i| i + 1);
    }
    slots
}

/// Put `choice` (as in [`quick_slots`]) at `at` in a side's keys.
pub fn set_quick_slot(keys: &mut Vec<String>, at: usize, choice: usize) {
    if at >= 3 {
        return;
    }
    if keys.len() <= at {
        keys.resize(at + 1, String::new());
    }
    keys[at] = choice
        .checked_sub(1)
        .and_then(|i| crate::island::quick::ACTIONS.get(i))
        .map_or(String::new(), |a| a.0.to_string());
    while keys.last().is_some_and(|k| k.is_empty()) {
        keys.pop();
    }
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
    Menu(usize),
    Quick(bool),
    /// A slot (0..9, left then right then below) and its new choice.
    QuickSlot(usize, usize),
    /// A section, by its place in the list, shown or hidden.
    SectionShown(usize, bool),
    /// A section moved from one place in the list to another.
    SectionDrop(usize, usize),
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
    fn quick_slots_keep_their_places() {
        let mut keys = vec!["explore".to_string(), "timer".to_string()];
        assert_eq!(quick_slots(&keys), [1, 7, 0]);
        // Emptying the first leaves a gap; the second stays second.
        set_quick_slot(&mut keys, 0, 0);
        assert_eq!(keys, ["", "timer"]);
        set_quick_slot(&mut keys, 2, 2);
        assert_eq!(keys, ["", "timer", "settings"]);
        set_quick_slot(&mut keys, 2, 0);
        set_quick_slot(&mut keys, 1, 0);
        assert!(keys.is_empty());
        set_quick_slot(&mut keys, 7, 1);
        assert!(keys.is_empty());
    }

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
