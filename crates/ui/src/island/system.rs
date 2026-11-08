// SPDX-License-Identifier: GPL-3.0-or-later
//! The System tab: a card per measure, with its figure, a line under it and
//! the last minute drawn as a small graph. Worked out from plain numbers.

use std::collections::VecDeque;

/// Readings kept for the graphs: a minute at one a second.
pub const HISTORY: usize = 60;
/// The graph box is 100 wide and this tall, the shape it is drawn in.
pub const GRAPH_HEIGHT: f32 = 28.0;

/// A measure's last readings, oldest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History(VecDeque<f32>);

impl History {
    pub fn push(&mut self, value: f32) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0
            .push_back(if value.is_finite() { value } else { 0.0 });
    }

    pub fn values(&self) -> Vec<f32> {
        self.0.iter().copied().collect()
    }

    pub fn max(&self) -> f32 {
        self.0.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cpu,
    Gpu,
    Memory,
    Network,
    Disk,
    Battery,
}

/// One card as the tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub kind: Kind,
    pub title: String,
    pub value: String,
    pub detail: String,
    /// The bar under the figure, 0..1; None for a graph-only card.
    pub level: Option<f32>,
    /// Running high (or low, for a battery): the card turns orange.
    pub alert: bool,
    /// The graph's line and the area under it, as path commands in the
    /// graph box; a second line for upload on the network card.
    pub line: String,
    pub area: String,
    pub second_line: String,
}

/// What the cards are made from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemInput {
    pub cpu: Option<(f32, History)>,
    pub gpu: Option<(f32, History)>,
    /// Used, total, and the share's history.
    pub memory: Option<(u64, u64, History)>,
    /// Down and up per second, and their histories.
    pub network: Option<(u64, u64, History, History)>,
    /// Free and total on the system drive, the transfer rate and its history.
    pub disk: Option<(u64, u64, Option<u64>, History)>,
    pub battery: Option<BatteryInput>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatteryInput {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
    pub left_s: Option<u32>,
    pub history: History,
}

const ALERT: f32 = 0.85;

/// The cards for what is installed and can be read, in a fixed order.
pub fn cards(input: &SystemInput) -> Vec<CardView> {
    let mut cards = Vec::new();
    if let Some((share, history)) = &input.cpu {
        cards.push(share_card(
            Kind::Cpu,
            "Processor",
            *share,
            history,
            "of all cores",
        ));
    }
    if let Some((share, history)) = &input.gpu {
        cards.push(share_card(
            Kind::Gpu,
            "Graphics",
            *share,
            history,
            "busiest engine",
        ));
    }
    if let Some((used, total, history)) = &input.memory {
        let share = if *total > 0 {
            *used as f32 / *total as f32
        } else {
            0.0
        };
        let mut card = share_card(Kind::Memory, "Memory", share, history, "");
        card.detail = format!("{} of {}", memory_bytes(*used), memory_bytes(*total));
        cards.push(card);
    }
    if let Some((down, up, downs, ups)) = &input.network {
        let ceiling = ceiling(downs.max().max(ups.max()));
        let (line, area) = graph(&downs.values(), ceiling);
        cards.push(CardView {
            kind: Kind::Network,
            title: "Network".into(),
            value: format!("↓ {}", per_second(*down)),
            detail: format!("↑ {}", per_second(*up)),
            level: None,
            alert: false,
            line,
            area,
            second_line: graph(&ups.values(), ceiling).0,
        });
    }
    if let Some((free, total, rate, history)) = &input.disk {
        let used = if *total > 0 {
            1.0 - *free as f32 / *total as f32
        } else {
            0.0
        };
        let (line, area) = graph(&history.values(), ceiling(history.max()));
        cards.push(CardView {
            kind: Kind::Disk,
            title: "Disk".into(),
            value: format!("{} free", disk_bytes(*free)),
            detail: match rate {
                Some(rate) => format!("{} · {}", per_second(*rate), percent(used) + " used"),
                None => format!("{} used", percent(used)),
            },
            level: Some(used),
            // Under a tenth free.
            alert: used > 0.9,
            line,
            area,
            second_line: String::new(),
        });
    }
    if let Some(battery) = &input.battery {
        let share = f32::from(battery.percent) / 100.0;
        let (line, area) = graph(&battery.history.values(), 1.0);
        cards.push(CardView {
            kind: Kind::Battery,
            title: "Battery".into(),
            value: format!("{}%", battery.percent),
            detail: battery_detail(battery),
            level: Some(share),
            alert: !battery.plugged && battery.percent <= 20,
            line,
            area,
            second_line: String::new(),
        });
    }
    cards
}

fn share_card(kind: Kind, title: &str, share: f32, history: &History, detail: &str) -> CardView {
    let (line, area) = graph(&history.values(), 1.0);
    CardView {
        kind,
        title: title.into(),
        value: percent(share),
        detail: detail.into(),
        level: Some(share.clamp(0.0, 1.0)),
        alert: share >= ALERT,
        line,
        area,
        second_line: String::new(),
    }
}

fn battery_detail(battery: &BatteryInput) -> String {
    if battery.charging {
        "Charging".into()
    } else if battery.plugged {
        "Plugged in".into()
    } else {
        match battery.left_s {
            Some(secs) => format!("{} left", duration(secs)),
            None => "On battery".into(),
        }
    }
}

pub fn percent(share: f32) -> String {
    format!("{}%", (share.clamp(0.0, 1.0) * 100.0).round() as u32)
}

/// "3 h 05 min", "42 min".
pub fn duration(secs: u32) -> String {
    let minutes = secs / 60;
    if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// Memory in powers of 1024, one decimal under ten: "4.1 GB", "16 GB".
pub fn memory_bytes(bytes: u64) -> String {
    scaled(bytes as f64, 1024.0, &["B", "KB", "MB", "GB", "TB"])
}

/// Disk space in powers of 1000, as drives are sold: "412 GB".
pub fn disk_bytes(bytes: u64) -> String {
    scaled(bytes as f64, 1000.0, &["B", "KB", "MB", "GB", "TB"])
}

/// "1.2 MB/s", "320 KB/s", "0 B/s".
pub fn per_second(bytes: u64) -> String {
    scaled(bytes as f64, 1024.0, &["B/s", "KB/s", "MB/s", "GB/s"])
}

fn scaled(mut value: f64, step: f64, units: &[&str]) -> String {
    let mut unit = 0;
    // Move up a unit before what would show as "1024 KB".
    while value.round() >= step && unit + 1 < units.len() {
        value /= step;
        unit += 1;
    }
    if unit > 0 && value < 9.95 {
        format!("{value:.1} {}", units[unit])
    } else {
        format!("{} {}", value.round() as u64, units[unit])
    }
}

/// A round top for a graph of rates: 1, 2 or 5 times a power of 1024,
/// never below 1 KB/s so a quiet line stays near the floor.
pub fn ceiling(max: f32) -> f32 {
    let max = max.max(1024.0);
    let mut power = 1.0f32;
    loop {
        for step in [1.0, 2.0, 5.0] {
            if max <= step * power {
                return step * power;
            }
        }
        power *= 1024.0;
        if !power.is_finite() {
            return max;
        }
    }
}

/// The line through `values` (oldest at the left, the newest at the right
/// edge) and the area under it, in the graph box with 0 at the bottom.
pub fn graph(values: &[f32], ceiling: f32) -> (String, String) {
    if values.len() < 2 || ceiling <= 0.0 {
        return (String::new(), String::new());
    }
    let step = 100.0 / (HISTORY - 1) as f32;
    let start = 100.0 - step * (values.len() - 1) as f32;
    let mut line = String::new();
    for (i, value) in values.iter().enumerate() {
        let x = start + step * i as f32;
        let y = GRAPH_HEIGHT * (1.0 - (value / ceiling).clamp(0.0, 1.0));
        line.push_str(&format!("{}{x:.1} {y:.1} ", if i == 0 { "M" } else { "L" }));
    }
    let area = format!("{line}L100 {GRAPH_HEIGHT} L{start:.1} {GRAPH_HEIGHT} Z");
    (line.trim_end().to_string(), area)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_like_task_manager() {
        assert_eq!(percent(0.234), "23%");
        assert_eq!(memory_bytes(4_402_341_478), "4.1 GB");
        assert_eq!(memory_bytes(17_179_869_184), "16 GB");
        assert_eq!(disk_bytes(412_000_000_000), "412 GB");
        assert_eq!(per_second(1_258_291), "1.2 MB/s");
        assert_eq!(per_second(40 * 1024), "40 KB/s");
        assert_eq!(per_second(0), "0 B/s");
        assert_eq!(per_second(1_048_150), "1.0 MB/s");
        assert_eq!(disk_bytes(999_600_000_000), "1.0 TB");
        assert_eq!(duration(3 * 3600 + 5 * 60), "3 h 05 min");
        assert_eq!(duration(42 * 60), "42 min");
    }

    #[test]
    fn rate_graphs_get_a_round_top() {
        assert_eq!(ceiling(0.0), 1024.0);
        assert_eq!(ceiling(1500.0), 2048.0);
        assert_eq!(ceiling(3.0 * 1024.0 * 1024.0), 5.0 * 1024.0 * 1024.0);
    }

    #[test]
    fn the_newest_reading_sits_at_the_right_edge() {
        let (line, area) = graph(&[0.0, 0.5, 1.0], 1.0);
        assert!(line.starts_with("M96.6 28.0"), "{line}");
        assert!(line.ends_with("L100.0 0.0"), "{line}");
        assert!(area.ends_with("Z"));
        assert_eq!(graph(&[0.5], 1.0), (String::new(), String::new()));
    }

    #[test]
    fn history_keeps_the_last_minute() {
        let mut history = History::default();
        for i in 0..70 {
            history.push(i as f32);
        }
        assert_eq!(history.values().len(), HISTORY);
        assert_eq!(history.values()[0], 10.0);
        assert_eq!(history.max(), 69.0);
    }

    #[test]
    fn cards_follow_what_is_installed() {
        let mut history = History::default();
        history.push(0.2);
        history.push(0.9);
        let input = SystemInput {
            cpu: Some((0.9, history.clone())),
            memory: Some((8 << 30, 16 << 30, history)),
            ..SystemInput::default()
        };
        let cards = cards(&input);
        assert_eq!(cards.len(), 2);
        assert!(cards[0].alert, "90% is running high");
        assert_eq!(cards[1].value, "50%");
        assert_eq!(cards[1].detail, "8.0 GB of 16 GB");
    }
}
