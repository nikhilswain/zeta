// SPDX-License-Identifier: GPL-3.0-or-later
//! Explore (a grid of the island's sections) and the round buttons that
//! can be pinned around the open island, after Vorssaint's quick access.

/// What a tile or a pinned button does: (key, name, icon, kind). The kind
/// is the tab's index, -1 for Explore, -2 for Settings, or one of the
/// switches below.
pub const ACTIONS: [(&str, &str, &str, i32); 17] = [
    ("explore", "Explore", "\u{E8A9}", -1),
    ("settings", "Settings", "\u{E713}", -2),
    ("workspace", "Workspace", "\u{E8A1}", 7),
    ("shelf", "Shelf", "\u{E7B8}", 0),
    ("clipboard", "Clipboard", "\u{E77F}", 1),
    ("music", "Music", "\u{E8D6}", 2),
    ("timer", "Timer", "\u{E916}", 3),
    ("mixer", "Mixer", "\u{E9E9}", 4),
    ("system", "System", "\u{E7F4}", 5),
    ("downloads", "Downloads", "\u{E896}", 6),
    ("agents", "Agents", "\u{E99A}", 8),
    ("screentime", "Screen time", "\u{E823}", 10),
    ("pin", "Pin open", "\u{E718}", PIN),
    ("awake", "Keep awake", "\u{E708}", AWAKE),
    ("mic", "Mute mic", "\u{E720}", MIC),
    ("record", "Record", "\u{E714}", RECORD),
    ("screenshot", "Screenshot", "\u{E722}", SNAP),
];

/// Keep the island open; keep the PC awake; mute the microphone; start or
/// stop a screen recording; take a screenshot.
pub const PIN: i32 = -3;
pub const AWAKE: i32 = -4;
pub const MIC: i32 = -5;
pub const RECORD: i32 = -6;
pub const SNAP: i32 = -7;

/// How wide the open island may be made.
pub const WIDTHS: (f32, f32) = (520.0, 660.0);

/// The island's sections, in their usual order.
pub const SECTIONS: [&str; 10] = [
    "workspace",
    "shelf",
    "clipboard",
    "music",
    "timer",
    "mixer",
    "system",
    "downloads",
    "agents",
    "screentime",
];

/// A colour per section, the same in Settings and in the island.
const TINTS: [(&str, [u8; 3]); 10] = [
    ("workspace", [214, 158, 20]),
    ("shelf", [50, 173, 230]),
    ("clipboard", [162, 132, 94]),
    ("music", [255, 55, 95]),
    ("timer", [48, 176, 160]),
    ("mixer", [175, 82, 222]),
    ("system", [52, 199, 89]),
    ("downloads", [10, 132, 255]),
    ("agents", [217, 120, 87]),
    ("screentime", [125, 122, 255]),
];

pub fn tint(key: &str) -> [u8; 3] {
    TINTS
        .iter()
        .find(|t| t.0 == key)
        .map_or([128, 128, 128], |t| t.1)
}

/// Every section: those in `order` first, then the rest as usual.
pub fn ordered(order: &[String]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for key in order.iter().map(String::as_str).chain(SECTIONS) {
        if let Some(known) = SECTIONS.iter().find(|s| **s == key)
            && !out.contains(known)
        {
            out.push(known);
        }
    }
    out
}

/// The tabs the island offers, in order, without the hidden ones.
pub fn shown(order: &[String], hidden: &[String]) -> Vec<i32> {
    ordered(order)
        .into_iter()
        .filter(|key| !hidden.iter().any(|h| h == key))
        .filter_map(|key| action(key).map(|a| a.3))
        .collect()
}

/// Move the section at `from` (as [`ordered`] lists them) to `to`.
pub fn move_section(order: &mut Vec<String>, from: usize, to: usize) {
    let mut all = ordered(order);
    if from < all.len() && to < all.len() {
        let key = all.remove(from);
        all.insert(to, key);
    }
    *order = all.into_iter().map(Into::into).collect();
}

/// Move the section behind one tab to where another's is: a tile dragged
/// onto another in Explore.
pub fn move_tab(order: &mut Vec<String>, from: i32, to: i32) {
    let all = ordered(order);
    let place = |tab: i32| {
        all.iter()
            .position(|key| action(key).is_some_and(|a| a.3 == tab))
    };
    if let (Some(from), Some(to)) = (place(from), place(to)) {
        move_section(order, from, to);
    }
}

/// Where the row at `at` ends up when the one at `from` moves to `to`.
pub fn follow(at: usize, from: usize, to: usize) -> usize {
    if at == from {
        to
    } else if from < at && at <= to {
        at - 1
    } else if to <= at && at < from {
        at + 1
    } else {
        at
    }
}

/// Hide or show a section. The last one on show stays.
pub fn set_hidden(hidden: &mut Vec<String>, key: &str, hide: bool) {
    hidden.retain(|h| h != key && SECTIONS.contains(&h.as_str()));
    if hide && SECTIONS.contains(&key) && hidden.len() + 1 < SECTIONS.len() {
        hidden.push(key.into());
    }
}

/// A kind no button has: an empty slot keeps its place.
pub const EMPTY: i32 = -9;
pub const PER_SIDE: usize = 3;

pub const DIAMETER: f32 = 44.0;
pub const GAP: f32 = 12.0;
/// From one button's centre to the next.
pub const STEP: f32 = 54.0;
const INSET: f32 = 8.0;
const EDGE: f32 = 4.0;

pub fn section_key(tab: i32) -> Option<&'static str> {
    ACTIONS.iter().find(|a| tab >= 0 && a.3 == tab).map(|a| a.0)
}

pub fn action(key: &str) -> Option<&'static (&'static str, &'static str, &'static str, i32)> {
    ACTIONS.iter().find(|a| a.0 == key)
}

/// Explore's tiles are five to a row.
pub const COLUMNS: usize = 5;

/// The open panel's height with this many Explore tiles.
pub fn explore_height(tiles: usize) -> f32 {
    46.0 + tiles.max(1).div_ceil(COLUMNS) as f32 * 86.0 + 6.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Box {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where each group of buttons goes around `pill` in a window of `window`:
/// (centre x, centre y) for the left, right and bottom groups. A group
/// whose side has no room (the island sits in a corner or at the bottom)
/// moves to the far side: a second column, or a row above. Nothing when
/// that has no room either. The island's own drawing follows the same rule.
pub fn spots(pill: Box, window: (f32, f32), counts: [usize; 3]) -> [Vec<(f32, f32)>; 3] {
    let reach = GAP + DIAMETER + EDGE;
    let column = |cx: f32, n: usize| -> Vec<(f32, f32)> {
        (0..n)
            .map(|i| (cx, pill.y + INSET + DIAMETER / 2.0 + i as f32 * STEP))
            .collect()
    };
    // `nth`: 0 for the column next to the island, 1 for the one beyond.
    let room_left = |nth: f32| pill.x >= reach + nth * STEP;
    let room_right = |nth: f32| pill.x + pill.w + reach + nth * STEP <= window.0;
    let left_x = |nth: f32| pill.x - GAP - DIAMETER / 2.0 - nth * STEP;
    let right_x = |nth: f32| pill.x + pill.w + GAP + DIAMETER / 2.0 + nth * STEP;
    let beyond = |others: usize| if others > 0 { 1.0 } else { 0.0 };
    let left = if room_left(0.0) {
        column(left_x(0.0), counts[0])
    } else if room_right(beyond(counts[1])) {
        column(right_x(beyond(counts[1])), counts[0])
    } else {
        Vec::new()
    };
    let right = if room_right(0.0) {
        column(right_x(0.0), counts[1])
    } else if room_left(beyond(counts[0])) {
        column(left_x(beyond(counts[0])), counts[1])
    } else {
        Vec::new()
    };
    let row_y = if pill.y + pill.h + reach <= window.1 {
        Some(pill.y + pill.h + GAP + DIAMETER / 2.0)
    } else if pill.y >= reach {
        Some(pill.y - GAP - DIAMETER / 2.0)
    } else {
        None
    };
    let n = counts[2];
    let below = row_y.map_or_else(Vec::new, |y| {
        (0..n)
            .map(|i| {
                (
                    pill.x + pill.w / 2.0 + (i as f32 - (n as f32 - 1.0) / 2.0) * STEP,
                    y,
                )
            })
            .collect()
    });
    [left, right, below]
}

/// Is the pointer on a button, or in the gap between one and the island?
/// The gap counts so that crossing it does not close a hovered island.
pub fn hit(pill: Box, window: (f32, f32), counts: [usize; 3], x: f32, y: f32) -> bool {
    let r = DIAMETER / 2.0 + 3.0;
    spots(pill, window, counts).iter().any(|group| {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            return false;
        };
        let (mut x0, mut y0, mut x1, mut y1) = (first.0 - r, first.1 - r, last.0 + r, last.1 + r);
        // Stretch the group's box to the island's edge on whichever side
        // of the island it sits.
        if first.0 < pill.x {
            x1 = pill.x;
        } else if first.0 > pill.x + pill.w {
            x0 = pill.x + pill.w;
        } else if first.1 > pill.y + pill.h {
            y0 = pill.y + pill.h;
        } else {
            y1 = pill.y;
        }
        x >= x0 && x <= x1 && y >= y0 && y <= y1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f32, f32) = (780.0, 380.0);
    const PILL: Box = Box {
        x: 130.0,
        y: 8.0,
        w: 520.0,
        h: 200.0,
    };

    #[test]
    fn buttons_sit_beside_and_below_the_island() {
        let [left, right, below] = spots(PILL, WINDOW, [2, 1, 3]);
        assert_eq!(left, [(96.0, 38.0), (96.0, 92.0)]);
        assert_eq!(right, [(684.0, 38.0)]);
        assert_eq!(below, [(336.0, 242.0), (390.0, 242.0), (444.0, 242.0)]);
    }

    #[test]
    fn a_side_with_no_room_has_no_buttons() {
        // The Workspace is nearly as wide and as tall as the window.
        let wide = Box {
            x: 30.0,
            y: 8.0,
            w: 720.0,
            h: 340.0,
        };
        let [left, right, below] = spots(wide, WINDOW, [3, 3, 3]);
        assert!(left.is_empty() && right.is_empty() && below.is_empty());
        assert!(!hit(wide, WINDOW, [3, 3, 3], 10.0, 40.0));
    }

    #[test]
    fn in_a_corner_buttons_move_to_the_side_with_room() {
        // Top left: nothing fits on the left.
        let corner = Box {
            x: 8.0,
            y: 8.0,
            w: 520.0,
            h: 200.0,
        };
        let [left, right, _] = spots(corner, WINDOW, [2, 1, 0]);
        assert_eq!(right, [(562.0, 38.0)]);
        assert_eq!(left, [(616.0, 38.0), (616.0, 92.0)], "a second column");
        assert!(
            hit(corner, WINDOW, [2, 1, 0], 590.0, 60.0),
            "between the two"
        );
        let [alone, none, _] = spots(corner, WINDOW, [2, 0, 0]);
        assert_eq!(alone[0], (562.0, 38.0), "the first column when it is free");
        assert!(none.is_empty());
        // At the bottom: the row goes above.
        let low = Box {
            x: 130.0,
            y: 172.0,
            w: 520.0,
            h: 200.0,
        };
        let [_, _, row] = spots(low, WINDOW, [0, 0, 1]);
        assert_eq!(row, [(390.0, 138.0)]);
        assert!(hit(low, WINDOW, [0, 0, 1], 390.0, 165.0), "gap above");
        assert!(!hit(low, WINDOW, [0, 0, 1], 390.0, 100.0));
    }

    #[test]
    fn the_gap_to_the_island_counts_as_the_button() {
        let counts = [2, 1, 1];
        assert!(hit(PILL, WINDOW, counts, 96.0, 38.0));
        assert!(hit(PILL, WINDOW, counts, 125.0, 60.0), "gap on the left");
        assert!(hit(PILL, WINDOW, counts, 655.0, 38.0), "gap on the right");
        assert!(hit(PILL, WINDOW, counts, 390.0, 214.0), "gap below");
        assert!(
            !hit(PILL, WINDOW, counts, 96.0, 180.0),
            "under the last one"
        );
        assert!(!hit(PILL, WINDOW, counts, 684.0, 120.0));
        assert!(!hit(PILL, WINDOW, [0, 0, 0], 96.0, 38.0));
    }

    #[test]
    fn sections_follow_the_owners_order_and_leave_out_hidden_ones() {
        assert_eq!(shown(&[], &[]), [7, 0, 1, 2, 3, 4, 5, 6, 8, 10]);
        let mut order = vec!["music".to_string(), "nope".into(), "music".into()];
        assert_eq!(ordered(&order)[..3], ["music", "workspace", "shelf"]);
        move_section(&mut order, 0, 1);
        assert_eq!(order[..3], ["workspace", "music", "shelf"]);
        move_section(&mut order, 9, 10);
        assert_eq!(order[..3], ["workspace", "music", "shelf"]);
        move_section(&mut order, 2, 0);
        assert_eq!(order[..3], ["shelf", "workspace", "music"]);
        assert_eq!(order.len(), 10);
        // Timer's tile dropped on Shelf's, though hidden ones sit between.
        let mut by_tab = Vec::new();
        move_tab(&mut by_tab, 3, 0);
        assert_eq!(by_tab[..3], ["workspace", "timer", "shelf"]);
        move_tab(&mut by_tab, 3, 42);
        assert_eq!(by_tab[..3], ["workspace", "timer", "shelf"]);
        assert_eq!(tint("music"), [255, 55, 95]);
        // The chosen row stays chosen wherever the move leaves it.
        assert_eq!([0, 1, 2, 3].map(|at| follow(at, 2, 0)), [1, 2, 0, 3]);
        assert_eq!([0, 1, 2, 3].map(|at| follow(at, 0, 2)), [2, 0, 1, 3]);

        let mut hidden = Vec::new();
        set_hidden(&mut hidden, "shelf", true);
        set_hidden(&mut hidden, "shelf", true);
        set_hidden(&mut hidden, "nope", true);
        assert_eq!(hidden, ["shelf"]);
        assert_eq!(shown(&order, &hidden), [7, 2, 1, 3, 4, 5, 6, 8, 10]);
        for key in SECTIONS {
            set_hidden(&mut hidden, key, true);
        }
        assert_eq!(hidden.len(), SECTIONS.len() - 1, "one stays");
        set_hidden(&mut hidden, "shelf", false);
        assert!(!hidden.contains(&"shelf".to_string()));
    }

    #[test]
    fn explore_grows_a_row_at_a_time() {
        assert_eq!(explore_height(4), explore_height(5));
        assert_eq!(explore_height(6), explore_height(5) + 86.0);
        assert_eq!(action("timer").map(|a| a.3), Some(3));
        assert!(action("nope").is_none());
    }
}
