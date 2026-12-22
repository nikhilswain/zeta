//! Scrolling page: which sections show, the sideways key, excluded apps.

use zeta_core::Feature;

use super::choices;

/// One block of the page, shown only while its feature is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollSection {
    Reverse,
    Sideways,
    Smooth,
    Linear,
}

/// What the page shows; filled by the app from its runtime.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScrollView {
    pub on: bool,
    pub status: String,
    pub failed: bool,
    pub sections: Vec<ScrollSection>,
    pub invert_vertical: bool,
    pub invert_horizontal: bool,
    pub modifier: String,
    pub smooth: bool,
    pub frames: u32,
    pub linear: bool,
    pub excluded: Vec<String>,
    /// `Some(reversed)` when a precision touchpad is present.
    pub touchpad_reversed: Option<bool>,
    /// Scrolling without a wheel; the numbers index [`DRAG_TRIGGERS`],
    /// [`DRAG_GESTURES`] and the speeds slow, normal, fast.
    pub drag_on: bool,
    pub drag_failed: bool,
    pub drag_trigger: usize,
    pub drag_gesture: usize,
    pub drag_speed: usize,
    pub drag_reverse: bool,
}

pub const DRAG_TRIGGERS: [&str; 4] = ["right", "middle", "back", "keys"];
pub const DRAG_GESTURES: [&str; 2] = ["swipe", "circle"];

/// A change made on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScrollChange {
    On(bool),
    InvertVertical(bool),
    InvertHorizontal(bool),
    Modifier(String),
    Smooth(bool),
    Frames(u32),
    Linear(bool),
    /// Typed name or picked path of a program to leave alone.
    Exclude(String),
    Unexclude(String),
    BrowseForApp,
    FlipTouchpad,
    DragOn(bool),
    DragTrigger(usize),
    DragGesture(usize),
    DragSpeed(usize),
    DragReverse(bool),
    OpenTouchpadSettings,
}

pub const FRAMES_MIN: i32 = 4;
pub const FRAMES_MAX: i32 = 16;
const MODIFIERS: [&str; 4] = ["", "shift", "ctrl", "alt"];

pub fn scroll_sections(installed: &[Feature]) -> Vec<ScrollSection> {
    [
        (Feature::ScrollInverter, ScrollSection::Reverse),
        (Feature::ScrollHorizontal, ScrollSection::Sideways),
        (Feature::SmoothScroll, ScrollSection::Smooth),
        (Feature::LinearScroll, ScrollSection::Linear),
    ]
    .into_iter()
    .filter(|(feature, _)| installed.contains(feature))
    .map(|(_, section)| section)
    .collect()
}

/// The stored key, with the CLI's `off` read as none.
fn normalized(modifier: &str) -> String {
    match modifier.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => String::new(),
        other => other.to_string(),
    }
}

pub fn modifier_options(current: &str) -> (Vec<String>, usize) {
    let current = normalized(current);
    choices(&MODIFIERS, current.as_str(), |key| match key {
        "" => "None".into(),
        key => {
            let mut chars = key.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    })
}

pub fn modifier_at(index: usize, current: &str) -> String {
    MODIFIERS
        .get(index)
        .map(|key| (*key).to_string())
        .unwrap_or_else(|| normalized(current))
}

pub fn frames_value(value: i32) -> u32 {
    value.clamp(FRAMES_MIN, FRAMES_MAX) as u32
}

/// The stored comma list, trimmed, without case-insensitive duplicates.
pub fn parse_excluded(stored: &str) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for name in stored
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        if !list.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
            list.push(name.to_string());
        }
    }
    list
}

pub fn join_excluded(list: &[String]) -> String {
    list.join(",")
}

/// Adds a program by name or full path; false when it is not an `.exe` or is listed.
pub fn add_excluded(list: &mut Vec<String>, entry: &str) -> bool {
    let name = entry.trim().rsplit(['\\', '/']).next().unwrap_or("").trim();
    let is_program = name.len() > 4 && name.to_ascii_lowercase().ends_with(".exe");
    if !is_program || name.contains(',') || list.iter().any(|seen| seen.eq_ignore_ascii_case(name))
    {
        return false;
    }
    list.push(name.to_string());
    true
}

/// The master switch and its line: On only while the hook really runs, and a
/// refused hook says why instead of the usual summary.
pub fn master_state(enabled: bool, failure: Option<&str>, summary: &str) -> (bool, String, bool) {
    match failure {
        Some(reason) => (
            false,
            format!("Couldn't change the mouse wheel: {reason}"),
            true,
        ),
        None => (enabled, summary.to_string(), false),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_refused_hook_reads_off_with_its_reason() {
        let (on, status, failed) = master_state(true, Some("hook refused"), "Mouse wheel reversed");
        assert!(!on, "the switch must not claim the hook is running");
        assert!(failed);
        assert_eq!(status, "Couldn't change the mouse wheel: hook refused");
        let (on, status, failed) = master_state(true, None, "Mouse wheel reversed");
        assert!(on && !failed);
        assert_eq!(status, "Mouse wheel reversed");
    }

    use super::*;

    #[test]
    fn sections_follow_installed() {
        assert_eq!(
            scroll_sections(&[
                Feature::SmoothScroll,
                Feature::KeepAwake,
                Feature::ScrollInverter
            ]),
            [ScrollSection::Reverse, ScrollSection::Smooth]
        );
        assert!(scroll_sections(&[Feature::KeepAwake]).is_empty());
    }

    #[test]
    fn modifier_none_disables_horizontal() {
        let (labels, index) = modifier_options("");
        assert_eq!(labels, ["None", "Shift", "Ctrl", "Alt"]);
        assert_eq!(index, 0);
        assert_eq!(modifier_options("off").1, 0, "the CLI's off is None too");
        assert_eq!(modifier_at(0, "shift"), "");
        assert_eq!(modifier_at(2, ""), "ctrl");
        let (labels, index) = modifier_options("win");
        assert_eq!(labels[index], "Win");
        assert_eq!(modifier_at(index, "win"), "win");
    }

    #[test]
    fn excluded_list_round_trips() {
        let list = parse_excluded(" Game.exe, editor.EXE ,,game.exe");
        assert_eq!(
            list,
            ["Game.exe", "editor.EXE"],
            "trimmed, duplicates dropped"
        );
        assert_eq!(join_excluded(&list), "Game.exe,editor.EXE");
        assert_eq!(parse_excluded(&join_excluded(&list)), list);
    }

    #[test]
    fn adding_an_app_keeps_only_its_file_name() {
        let mut list = vec!["game.exe".to_string()];
        assert!(add_excluded(&mut list, r"D:\Apps\Tool\Tool.exe"));
        assert!(!add_excluded(&mut list, "GAME.EXE"), "already listed");
        assert!(!add_excluded(&mut list, "   "));
        assert!(!add_excluded(&mut list, "readme.txt"), "programs only");
        assert_eq!(list, ["game.exe", "Tool.exe"]);
    }

    #[test]
    fn frames_stay_in_the_page_range() {
        assert_eq!(frames_value(2), 4);
        assert_eq!(frames_value(10), 10);
        assert_eq!(frames_value(40), 16);
    }
}
