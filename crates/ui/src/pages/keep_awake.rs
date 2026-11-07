//! Keep awake page: the dropdown choices and their setting values.

use std::time::Duration;

/// What the page shows; filled by the app from its runtime.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeepAwakeView {
    pub on: bool,
    pub status: String,
    pub failed: bool,
    pub include_display: bool,
    pub duration_minutes: Option<u32>,
    pub battery_floor: Option<u8>,
}

/// A change made on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepAwakeChange {
    On(bool),
    IncludeDisplay(bool),
    Duration(Option<u32>),
    BatteryFloor(Option<u8>),
}

/// "45 min", "1 h 20 min"; rounds up so the last minute still reads "1 min".
pub fn remaining_text(left: Duration) -> String {
    let minutes = left.as_secs().div_ceil(60).max(1);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

const DURATIONS: [Option<u32>; 5] = [None, Some(30), Some(60), Some(120), Some(240)];
const BATTERY_FLOORS: [Option<u8>; 4] = [None, Some(10), Some(20), Some(30)];

fn duration_label(minutes: Option<u32>) -> String {
    match minutes {
        None => "Until turned off".into(),
        Some(60) => "1 hour".into(),
        Some(m) if m % 60 == 0 => format!("{} hours", m / 60),
        Some(m) => format!("{m} minutes"),
    }
}

/// Labels and selected index. A value set elsewhere (`zeta --set`) that is not a
/// preset is listed last so the dropdown never misreports it.
pub fn duration_options(current: Option<u32>) -> (Vec<String>, usize) {
    choices(&DURATIONS, current, duration_label)
}

pub fn duration_at(index: usize, current: Option<u32>) -> Option<u32> {
    DURATIONS.get(index).copied().unwrap_or(current)
}

pub fn battery_floor_options(current: Option<u8>) -> (Vec<String>, usize) {
    choices(&BATTERY_FLOORS, current, |floor| match floor {
        None => "Off".into(),
        Some(percent) => format!("{percent}%"),
    })
}

pub fn battery_floor_at(index: usize, current: Option<u8>) -> Option<u8> {
    BATTERY_FLOORS.get(index).copied().unwrap_or(current)
}

fn choices<T: Copy + PartialEq>(
    presets: &[T],
    current: T,
    label: impl Fn(T) -> String,
) -> (Vec<String>, usize) {
    let mut labels: Vec<String> = presets.iter().map(|&value| label(value)).collect();
    let index = match presets.iter().position(|&value| value == current) {
        Some(index) => index,
        None => {
            labels.push(label(current));
            labels.len() - 1
        }
    };
    (labels, index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_options_map_to_minutes() {
        let (labels, index) = duration_options(None);
        assert_eq!(
            labels,
            [
                "Until turned off",
                "30 minutes",
                "1 hour",
                "2 hours",
                "4 hours"
            ]
        );
        assert_eq!(index, 0);
        let minutes: Vec<_> = (0..labels.len()).map(|i| duration_at(i, None)).collect();
        assert_eq!(minutes, [None, Some(30), Some(60), Some(120), Some(240)]);
        assert_eq!(duration_options(Some(120)).1, 3);
    }

    #[test]
    fn custom_duration_from_the_command_line_is_kept() {
        let (labels, index) = duration_options(Some(45));
        assert_eq!(labels.last().map(String::as_str), Some("45 minutes"));
        assert_eq!(index, labels.len() - 1);
        assert_eq!(duration_at(index, Some(45)), Some(45));
    }

    #[test]
    fn remaining_time_reads_naturally() {
        assert_eq!(remaining_text(Duration::from_secs(30)), "1 min");
        assert_eq!(remaining_text(Duration::from_secs(45 * 60)), "45 min");
        assert_eq!(remaining_text(Duration::from_secs(59 * 60 + 1)), "1 h");
        assert_eq!(remaining_text(Duration::from_secs(80 * 60)), "1 h 20 min");
    }

    #[test]
    fn battery_floor_off_is_none() {
        let (labels, index) = battery_floor_options(None);
        assert_eq!(labels, ["Off", "10%", "20%", "30%"]);
        assert_eq!(index, 0);
        assert_eq!(battery_floor_at(0, None), None);
        assert_eq!(battery_floor_at(2, None), Some(20));
        assert_eq!(battery_floor_options(Some(30)).1, 3);
    }
}
