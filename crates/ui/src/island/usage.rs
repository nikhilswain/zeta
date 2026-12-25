// SPDX-License-Identifier: GPL-3.0-or-later
//! The Screen time section's words and bars, from the usage log.

use zeta_usage::{Log, Row, civil, weekday};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Debug, Clone, PartialEq)]
pub struct AppView {
    pub key: String,
    pub name: String,
    pub path: String,
    pub time: String,
    /// Relative to the most used app in the selected period, 0..1.
    pub share: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DayBar {
    /// "M", "T"...
    pub label: String,
    pub time: String,
    /// Against the week's longest day, 0..1.
    pub fill: f32,
    pub picked: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UsageView {
    /// "Today", "Yesterday" or "Sun 22 Nov".
    pub title: String,
    pub total: String,
    pub note: String,
    /// How much of each hour was used, 0..1.
    pub hours: [f32; 24],
    /// The seven days ending today.
    pub week: Vec<DayBar>,
    pub apps: Vec<AppView>,
}

/// "4h 12m", "38m", or "<1m" for a few seconds.
pub fn span(secs: u32) -> String {
    let (h, m) = (secs / 3600, secs / 60 % 60);
    match (h, m) {
        (0, 0) if secs > 0 => "<1m".into(),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// "Today", "Yesterday" or "Sun 22 Nov".
pub fn day_title(day: i64, today: i64) -> String {
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let (_, month, date) = civil(day);
            format!(
                "{} {date} {}",
                DAYS[weekday(day)],
                MONTHS[month as usize - 1]
            )
        }
    }
}

/// "3 PM" for hour 15.
fn hour_name(hour: usize) -> String {
    match hour {
        0 => "12 AM".into(),
        12 => "12 PM".into(),
        h if h < 12 => format!("{h} AM"),
        h => format!("{} PM", h - 12),
    }
}

/// What the section shows for `picked`, one of the seven days ending `today`.
pub fn view(log: &Log, today: i64, picked: i64) -> UsageView {
    let total = log.total(picked);
    let rows = log.rows(picked);
    let hours = log.hours(picked);
    let note = if total == 0 {
        if picked == today {
            "Time shows up as you use your apps".into()
        } else {
            "Nothing recorded".into()
        }
    } else {
        let busiest = (0..24).max_by_key(|h| (hours[*h], 24 - *h)).unwrap_or(0);
        let apps = match rows.len() {
            1 => "1 app".to_string(),
            n => format!("{n} apps"),
        };
        match log.usual(today) {
            Some(usual) if picked != today && usual.abs_diff(total) >= 60 => {
                let way = if total > usual { "more" } else { "less" };
                format!("{} {way} than your average", span(usual.abs_diff(total)))
            }
            Some(usual) if picked == today => {
                format!("{apps} \u{b7} you average {} a day", span(usual))
            }
            _ => format!("{apps} \u{b7} most at {}", hour_name(busiest)),
        }
    };
    UsageView {
        title: day_title(picked, today),
        total: span(total),
        note,
        hours: hours.map(|secs| (secs as f32 / 3600.0).min(1.0)),
        week: bars(log.week(today), Some(picked)),
        apps: app_views(rows),
    }
}

pub fn weekly(log: &Log, today: i64) -> UsageView {
    let week = log.week(today);
    let total = week.iter().map(|(_, secs)| *secs).sum::<u32>();
    let days = week.iter().filter(|(_, secs)| *secs > 0).count() as u32;
    let note = match days {
        0 => "No time recorded".into(),
        1 => "1 active day".into(),
        _ => format!("{days} active days · {} avg", span(total / days)),
    };
    UsageView {
        title: "Last 7 days".into(),
        total: span(total),
        note,
        hours: [0.0; 24],
        week: bars(week, None),
        apps: app_views(log.week_rows(today)),
    }
}

fn bars(week: [(i64, u32); 7], picked: Option<i64>) -> Vec<DayBar> {
    let longest = week.iter().map(|d| d.1).max().unwrap_or(0).max(3600);
    week.into_iter()
        .map(|(day, secs)| DayBar {
            label: DAYS[weekday(day)][..1].into(),
            time: span(secs),
            fill: secs as f32 / longest as f32,
            picked: Some(day) == picked,
        })
        .collect()
}

fn app_views(rows: Vec<Row>) -> Vec<AppView> {
    let top = rows.first().map_or(1, |row| row.secs.max(1));
    rows.into_iter()
        .map(|row| AppView {
            time: span(row.secs),
            share: row.secs as f32 / top as f32,
            key: row.key,
            name: row.name,
            path: row.path,
        })
        .collect()
}

/// A colour for an app's bar, from its icon: the average of its coloured
/// pixels, lifted so it shows on black. Grey icons get a soft white.
pub fn tint_of(rgba: &[u8]) -> [u8; 3] {
    let (mut sum, mut weight) = ([0f32; 3], 0f32);
    for p in rgba.as_chunks::<4>().0 {
        if p[3] < 128 {
            continue;
        }
        let (max, min) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
        // Colourful pixels count for more than white, black and grey ones.
        let w = f32::from(max - min) / 255.0;
        for (total, channel) in sum.iter_mut().zip(p) {
            *total += f32::from(*channel) * w;
        }
        weight += w;
    }
    if weight < 4.0 {
        return [200, 200, 205];
    }
    let mean = sum.map(|total| total / weight);
    let brightest = mean[0].max(mean[1]).max(mean[2]).max(1.0);
    let lift = (215.0 / brightest).max(1.0);
    mean.map(|channel| (channel * lift).min(255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_usage::{App, day_key};

    const TODAY: i64 = 20_781; // Tuesday 24 Nov 2026

    fn log() -> Log {
        let mut log = Log::default();
        for (back, apps) in [
            (
                0,
                vec![
                    ("code.exe", "Visual Studio Code", 7_500),
                    ("arc.exe", "Arc", 2_700),
                ],
            ),
            (1, vec![("arc.exe", "Arc", 16_200)]),
            (2, vec![("arc.exe", "Arc", 9_000)]),
        ] {
            let day = log.days.entry(day_key(TODAY - back)).or_default();
            day.hours = vec![0; 24];
            day.hours[15] = 3_000;
            day.hours[9] = 1_200;
            for (key, name, secs) in apps {
                day.apps.insert(
                    key.into(),
                    App {
                        name: name.into(),
                        secs,
                        ..App::default()
                    },
                );
            }
        }
        log
    }

    #[test]
    fn weekly_combines_apps_and_averages_only_active_days() {
        let week = weekly(&log(), TODAY);
        assert_eq!(week.total, "9h 50m");
        assert_eq!(week.note, "3 active days · 3h 16m avg");
        assert!(week.week.iter().all(|d| !d.picked));
        assert_eq!(week.apps[0].name, "Arc");
        assert_eq!(week.apps[0].time, "7h 45m");
        assert_eq!(week.apps[0].share, 1.0);
        let empty = weekly(&Log::default(), TODAY);
        assert_eq!(empty.total, "0m");
        assert!(empty.apps.is_empty());
    }

    #[test]
    fn spans_read_like_a_clock_face() {
        assert_eq!(span(0), "0m");
        assert_eq!(span(40), "<1m");
        assert_eq!(span(2_280), "38m");
        assert_eq!(span(7_200), "2h");
        assert_eq!(span(15_120), "4h 12m");
    }

    #[test]
    fn today_lists_apps_by_time() {
        let view = view(&log(), TODAY, TODAY);
        assert_eq!(view.title, "Today");
        assert_eq!(view.total, "2h 50m");
        assert_eq!(view.note, "2 apps \u{b7} you average 3h 30m a day");
        assert_eq!(view.apps[0].name, "Visual Studio Code");
        assert_eq!(view.apps[0].share, 1.0);
        assert_eq!(view.apps[1].time, "45m");
        assert!((view.hours[15] - 3_000.0 / 3_600.0).abs() < 1e-6);
        assert_eq!(view.week.len(), 7);
        assert_eq!(view.week[6].label, "T");
        assert!(view.week[6].picked);
        assert_eq!(view.week[5].fill, 1.0);
    }

    #[test]
    fn other_days_compare_with_the_average() {
        let yesterday = view(&log(), TODAY, TODAY - 1);
        assert_eq!(yesterday.title, "Yesterday");
        assert_eq!(yesterday.note, "1h more than your average");
        let sunday = view(&log(), TODAY, TODAY - 2);
        assert_eq!(sunday.title, "Sun 22 Nov");
        assert_eq!(sunday.note, "1h less than your average");
        let empty = view(&log(), TODAY, TODAY - 4);
        assert_eq!(
            (empty.total.as_str(), empty.note.as_str()),
            ("0m", "Nothing recorded")
        );
        assert!(empty.apps.is_empty());
    }

    #[test]
    fn a_first_day_says_when_it_was_busiest() {
        let mut log = log();
        log.days.remove(&day_key(TODAY - 1));
        log.days.remove(&day_key(TODAY - 2));
        assert_eq!(view(&log, TODAY, TODAY).note, "2 apps \u{b7} most at 3 PM");
        assert_eq!(
            view(&Log::default(), TODAY, TODAY).note,
            "Time shows up as you use your apps"
        );
    }

    #[test]
    fn tints_come_from_the_icons_colour() {
        let blue: Vec<u8> = [20, 60, 120, 255].repeat(64);
        let [r, g, b] = tint_of(&blue);
        assert!(b > 200 && b > g && g > r);
        let grey: Vec<u8> = [90, 90, 90, 255].repeat(64);
        assert_eq!(tint_of(&grey), [200, 200, 205]);
        assert_eq!(tint_of(&[]), [200, 200, 205]);
    }
}
