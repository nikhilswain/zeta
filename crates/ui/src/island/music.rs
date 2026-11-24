// SPDX-License-Identifier: GPL-3.0-or-later
//! The Music and Clipboard tabs: what they show, worked out from plain data.

/// The open panel's tabs, in header order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Shelf,
    Clipboard,
    Music,
    Timer,
    Mixer,
    System,
    Downloads,
    Workspace,
    Agents,
    ScreenTime,
    /// The grid of every section; not a tab in the header.
    Explore,
}

impl Tab {
    pub fn index(self) -> i32 {
        match self {
            Tab::Shelf => 0,
            Tab::Clipboard => 1,
            Tab::Music => 2,
            Tab::Timer => 3,
            Tab::Mixer => 4,
            Tab::System => 5,
            Tab::Downloads => 6,
            Tab::Workspace => 7,
            Tab::Agents => 8,
            Tab::Explore => 9,
            Tab::ScreenTime => 10,
        }
    }

    pub fn from_index(index: i32) -> Tab {
        match index {
            1 => Tab::Clipboard,
            2 => Tab::Music,
            3 => Tab::Timer,
            4 => Tab::Mixer,
            5 => Tab::System,
            6 => Tab::Downloads,
            7 => Tab::Workspace,
            8 => Tab::Agents,
            9 => Tab::Explore,
            10 => Tab::ScreenTime,
            _ => Tab::Shelf,
        }
    }
}

/// Logical height of the open panel for a tab.
pub fn panel_height(tab: Tab, shelf: usize, clips: usize) -> f32 {
    const ROWS_SHOWN: usize = 4;
    match tab {
        Tab::Shelf => super::open_height(shelf),
        Tab::Clipboard if clips == 0 => 140.0,
        Tab::Clipboard => 80.0 + clips.min(ROWS_SHOWN) as f32 * 44.0 + 8.0,
        Tab::Music => 196.0,
        Tab::Timer => 186.0,
        Tab::Mixer => 218.0,
        Tab::System => 224.0,
        Tab::Downloads => downloads_height(ROWS_SHOWN),
        Tab::Workspace => WORKSPACE_SIZE.1,
        Tab::Agents => AGENTS_HEIGHT,
        Tab::ScreenTime => SCREEN_TIME_HEIGHT,
        Tab::Explore => super::quick::explore_height(10),
    }
}

/// The Downloads tab with this many rows, up to four shown at once.
pub fn downloads_height(rows: usize) -> f32 {
    if rows == 0 {
        104.0
    } else {
        46.0 + rows.min(4) as f32 * 40.0 + 10.0
    }
}

/// Logical width and height of the open panel for a tab: the Workspace is
/// wide, the rest share the usual width.
pub fn panel_size(tab: Tab, shelf: usize, links: usize) -> (f32, f32) {
    match tab {
        Tab::Workspace => WORKSPACE_SIZE,
        tab => (super::goo::OPEN_WIDTH, panel_height(tab, shelf, links)),
    }
}

/// The Agents tab: a card per agent and a line under them.
pub const AGENTS_HEIGHT: f32 = 222.0;

/// The Screen time tab: the day's total and bars beside five apps.
pub const SCREEN_TIME_HEIGHT: f32 = 244.0;

/// The Workspace tab: a bento grid of two rows under its header.
pub const WORKSPACE_SIZE: (f32, f32) = (720.0, 340.0);

/// The Music tab: short with nothing playing, tallest with lyrics open.
pub fn music_height(playing: bool, lyrics: bool) -> f32 {
    match (playing, lyrics) {
        (false, _) => 104.0,
        (true, false) => panel_height(Tab::Music, 0, 0),
        (true, true) => LYRICS_HEIGHT,
    }
}

/// The Music tab with lyrics under the player.
pub const LYRICS_HEIGHT: f32 = 250.0;

/// The Timer tab while a timer runs: no mode chips or ruler, so shorter.
pub const TIMER_RUNNING_HEIGHT: f32 = 154.0;

/// "3:07", or "1:02:09" past an hour.
pub fn clock(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Where playback is now, from a sample taken `since_ms` ago.
pub fn position_now(position_ms: u64, duration_ms: u64, playing: bool, since_ms: u64) -> u64 {
    let now = if playing {
        position_ms.saturating_add(since_ms)
    } else {
        position_ms
    };
    if duration_ms > 0 {
        now.min(duration_ms)
    } else {
        now
    }
}

/// 0..1 through the track, or -1 when its length is unknown.
pub fn progress(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return -1.0;
    }
    (position_ms as f32 / duration_ms as f32).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{goo, open_height};

    #[test]
    fn each_tab_opens_to_its_own_height() {
        assert_eq!(panel_height(Tab::Shelf, 0, 9), open_height(0));
        assert_eq!(panel_height(Tab::Shelf, 3, 0), open_height(3));
        assert_eq!(panel_height(Tab::Clipboard, 0, 0), 140.0);
        assert_eq!(panel_height(Tab::Clipboard, 0, 1), 80.0 + 44.0 + 8.0);
        assert_eq!(
            panel_height(Tab::Clipboard, 0, 4),
            panel_height(Tab::Clipboard, 0, 40)
        );
        assert!(panel_height(Tab::Clipboard, 0, 40) <= 270.0);
        assert_eq!(panel_height(Tab::Music, 0, 0), 196.0);
        assert_eq!(panel_height(Tab::Timer, 0, 0), 186.0);
        for tab in [
            Tab::Shelf,
            Tab::Clipboard,
            Tab::Music,
            Tab::Timer,
            Tab::Downloads,
            Tab::Workspace,
            Tab::Agents,
            Tab::ScreenTime,
        ] {
            assert_eq!(Tab::from_index(tab.index()), tab);
        }
        assert_eq!(Tab::from_index(9), Tab::Explore);
        assert_eq!(Tab::from_index(11), Tab::Shelf);
        assert!(panel_height(Tab::Workspace, 0, 0) <= goo::HEIGHT - goo::TOP - 4.0);
    }

    #[test]
    fn workspace_tab_is_large() {
        assert_eq!(panel_size(Tab::Workspace, 0, 0), (720.0, 340.0));
        let (w, h) = panel_size(Tab::Workspace, 0, 0);
        assert!(w <= goo::WIDTH - 56.0 && h <= goo::HEIGHT - goo::TOP - 4.0);
    }

    #[test]
    fn others_keep_width() {
        for tab in [Tab::Shelf, Tab::Music, Tab::Timer, Tab::System] {
            let (w, h) = panel_size(tab, 1, 0);
            assert_eq!(w, goo::OPEN_WIDTH);
            assert_eq!(h, panel_height(tab, 1, 0));
        }
    }

    #[test]
    fn clocks_read_like_a_player() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(7_900), "0:07");
        assert_eq!(clock(187_000), "3:07");
        assert_eq!(clock(3_729_000), "1:02:09");
    }

    #[test]
    fn position_runs_on_while_playing_and_stops_at_the_end() {
        assert_eq!(position_now(10_000, 60_000, true, 2_500), 12_500);
        assert_eq!(position_now(10_000, 60_000, false, 2_500), 10_000);
        assert_eq!(position_now(59_000, 60_000, true, 5_000), 60_000);
        assert_eq!(
            position_now(10_000, 0, true, 5_000),
            15_000,
            "unknown length"
        );
    }

    #[test]
    fn progress_is_a_fraction_or_unknown() {
        assert_eq!(progress(30_000, 60_000), 0.5);
        assert_eq!(progress(90_000, 60_000), 1.0);
        assert_eq!(progress(1_000, 0), -1.0);
    }
}
