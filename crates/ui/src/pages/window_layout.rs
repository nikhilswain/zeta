//! Window layout page: gap choices, margin and the shortcut table.

use super::choices;

/// Gap choices in pixels, shared with the old panel.
pub const GAP_PRESETS: [f64; 6] = [0.0, 8.0, 16.0, 32.0, 64.0, 128.0];
pub const MARGIN_MAX: i32 = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutRow {
    pub action: String,
    pub keys: Vec<String>,
    /// Another app registered the same keys first.
    pub unavailable: bool,
}

/// What the page shows; filled by the app from its runtime.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowLayoutView {
    pub window_gap: f64,
    pub screen_gap: f64,
    pub margin_percent: f64,
    pub cycles_thirds: bool,
    pub shortcuts: Vec<ShortcutRow>,
}

/// A change made on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowLayoutChange {
    WindowGap(f64),
    ScreenGap(f64),
    MarginPercent(f64),
    CyclesThirds(bool),
}

pub fn gap_options(current: f64) -> (Vec<String>, usize) {
    choices(&GAP_PRESETS, current, |gap| {
        if gap == 0.0 {
            "None".into()
        } else {
            format!("{gap} px")
        }
    })
}

pub fn gap_at(index: usize, current: f64) -> f64 {
    GAP_PRESETS.get(index).copied().unwrap_or(current)
}

pub fn margin_value(value: i32) -> f64 {
    f64::from(value.clamp(0, MARGIN_MAX))
}

/// `bindings` are (hotkey id, action id, keys like "Ctrl+Alt+Left").
pub fn shortcut_rows(bindings: &[(u32, &str, &str)], unavailable: &[u32]) -> Vec<ShortcutRow> {
    bindings
        .iter()
        .map(|&(id, action, keys)| ShortcutRow {
            action: action_label(action),
            keys: keys.split('+').map(str::to_owned).collect(),
            unavailable: unavailable.contains(&id),
        })
        .collect()
}

/// "topLeftSixth" -> "Top left sixth".
pub fn action_label(id: &str) -> String {
    let mut out = String::new();
    for c in id.chars() {
        if out.is_empty() {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gap_presets_match_panel() {
        assert_eq!(GAP_PRESETS, [0.0, 8.0, 16.0, 32.0, 64.0, 128.0]);
        let (labels, index) = gap_options(16.0);
        assert_eq!(
            labels,
            ["None", "8 px", "16 px", "32 px", "64 px", "128 px"]
        );
        assert_eq!(index, 2);
        assert_eq!(gap_at(5, 16.0), 128.0);
    }

    #[test]
    fn custom_gap_is_listed() {
        let (labels, index) = gap_options(12.0);
        assert_eq!(labels[index], "12 px");
        assert_eq!(gap_at(index, 12.0), 12.0);
    }

    #[test]
    fn margin_stays_in_range() {
        assert_eq!(margin_value(30), 25.0);
        assert_eq!(margin_value(-3), 0.0);
        assert_eq!(margin_value(10), 10.0);
    }

    #[test]
    fn shortcut_table_marks_conflicts() {
        let rows = shortcut_rows(
            &[
                (1, "leftHalf", "Ctrl+Alt+Left"),
                (12, "restore", "Ctrl+Alt+R"),
            ],
            &[12],
        );
        assert_eq!(rows[0].action, "Left half");
        assert_eq!(rows[0].keys, ["Ctrl", "Alt", "Left"]);
        assert!(!rows[0].unavailable);
        assert_eq!(rows[1].action, "Restore");
        assert!(rows[1].unavailable);
    }

    #[test]
    fn action_ids_read_as_words() {
        assert_eq!(action_label("topLeftSixth"), "Top left sixth");
        assert_eq!(action_label("fullScreen"), "Full screen");
    }
}
