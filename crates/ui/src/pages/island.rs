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
    pub gestures: bool,
    pub show_recording: bool,
    pub show_jobs: bool,
    pub show_controls: bool,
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
    /// The owner's name for each slot's button; empty for the usual one.
    pub quick_labels: [String; 9],
    /// How wide the open island is.
    pub width: u32,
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
                tint: crate::island::quick::tint(key),
            })
        })
        .collect()
}

pub const MENUS: [&str; 2] = ["tabs", "grid"];

/// The slot numbers for a side's buttons: 0 for none, else one more than
/// an index into `island::quick::ACTIONS`. Buttons sit together from the
/// first slot.
pub fn quick_slots(keys: &[String]) -> [usize; 3] {
    let mut slots = [0; 3];
    let known = keys.iter().filter_map(|key| {
        crate::island::quick::ACTIONS
            .iter()
            .position(|a| a.0 == key)
    });
    for (slot, i) in slots.iter_mut().zip(known) {
        *slot = i + 1;
    }
    slots
}

/// Left, right and below: only known buttons, three a side at most.
fn tidy(sides: &mut [Vec<String>; 3]) {
    for side in sides {
        side.retain(|key| crate::island::quick::action(key).is_some());
        side.truncate(crate::island::quick::PER_SIDE);
    }
}

/// Change what the button in `slot` (0..9, left then right then below)
/// opens; choice 0 takes it away.
pub fn quick_set(sides: &mut [Vec<String>; 3], slot: usize, choice: usize) {
    tidy(sides);
    let Some(side) = sides.get_mut(slot / 3) else {
        return;
    };
    let at = slot % 3;
    if at >= side.len() {
        return;
    }
    match choice
        .checked_sub(1)
        .and_then(|i| crate::island::quick::ACTIONS.get(i))
    {
        Some(a) => side[at] = a.0.into(),
        None => {
            side.remove(at);
        }
    }
}

/// Move the button in `slot` to place `at` on `side`. A full side takes
/// no more.
pub fn quick_move(sides: &mut [Vec<String>; 3], slot: usize, side: usize, at: usize) {
    tidy(sides);
    let (from, i) = (slot / 3, slot % 3);
    if from > 2 || side > 2 || i >= sides[from].len() {
        return;
    }
    if side != from && sides[side].len() >= crate::island::quick::PER_SIDE {
        return;
    }
    let key = sides[from].remove(i);
    let at = at.min(sides[side].len());
    sides[side].insert(at, key);
}

/// Add a button to `side`: the first thing no button opens yet.
pub fn quick_add(sides: &mut [Vec<String>; 3], side: usize) {
    tidy(sides);
    if side > 2 || sides[side].len() >= crate::island::quick::PER_SIDE {
        return;
    }
    let key = crate::island::quick::ACTIONS
        .iter()
        .map(|a| a.0)
        .find(|key| !sides.iter().flatten().any(|used| used == key))
        .unwrap_or("explore");
    sides[side].push(key.into());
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IslandChange {
    On(bool),
    HideFullscreen(bool),
    Shake(bool),
    LyricsOnline(bool),
    Position(usize),
    Look(usize),
    OpenOnClick(bool),
    Gestures(bool),
    ShowRecording(bool),
    ShowJobs(bool),
    ShowControls(bool),
    FollowApp(bool),
    Border(usize),
    BorderColor(usize),
    BorderAnimated(bool),
    Menu(usize),
    Quick(bool),
    /// A slot (0..9, left then right then below) and its new choice.
    QuickSlot(usize, usize),
    /// A slot's button, moved to a side (0..3) and a place on it.
    QuickMove(usize, usize, usize),
    /// A new button on a side.
    QuickAdd(usize),
    /// A slot's button and the owner's name for it; empty for the usual one.
    QuickName(usize, String),
    /// How wide the open island is.
    Width(u32),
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
    fn buttons_move_between_sides_and_stay_together() {
        let s = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let mut sides = [s(&["explore", "", "timer"]), s(&["settings"]), s(&[])];
        assert_eq!(quick_slots(&sides[0]), [1, 7, 0]);
        // Timer, second on the left once the gap is gone, goes below.
        quick_move(&mut sides, 1, 2, 5);
        assert_eq!(sides, [s(&["explore"]), s(&["settings"]), s(&["timer"])]);
        quick_add(&mut sides, 2);
        quick_add(&mut sides, 2);
        assert_eq!(sides[2], s(&["timer", "workspace", "shelf"]));
        // A full side takes no more, by adding or by moving.
        quick_add(&mut sides, 2);
        quick_move(&mut sides, 0, 2, 0);
        assert_eq!(sides[0], s(&["explore"]));
        assert_eq!(sides[2].len(), 3);
        // Within a side, to the front.
        quick_move(&mut sides, 8, 2, 0);
        assert_eq!(sides[2], s(&["shelf", "timer", "workspace"]));
        quick_set(&mut sides, 6, 6);
        assert_eq!(sides[2][0], "music");
        quick_set(&mut sides, 7, 0);
        assert_eq!(sides[2], s(&["music", "workspace"]));
        quick_set(&mut sides, 2, 1);
        quick_move(&mut sides, 5, 0, 0);
        assert_eq!(sides[0], s(&["explore"]));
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
