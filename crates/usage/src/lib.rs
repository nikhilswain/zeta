// SPDX-License-Identifier: GPL-3.0-or-later
//! Screen time: which app was in front for how long, kept per local day.
//!
//! The host samples the front app every few seconds and feeds each sample
//! to a [`Tracker`]; the time between two samples goes to the app in front
//! at the second one. Nothing here touches an OS API.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Samples further apart than this are a pause (sleep, a stalled thread),
/// and the time between them is nobody's.
pub const MAX_GAP: i64 = 15;

/// Days of history kept.
pub const KEEP_DAYS: i64 = 90;

/// One app on one day.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// "Google Chrome".
    pub name: String,
    /// Where the program was last seen, for its icon.
    pub path: String,
    pub secs: u32,
    /// Times it was switched to.
    #[serde(default)]
    pub opens: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    /// By the program's file name, lower-cased ("chrome.exe"): an app that
    /// updates into a new folder stays one app.
    pub apps: BTreeMap<String, App>,
    /// Seconds in each hour of the day; 24 of them.
    #[serde(default)]
    pub hours: Vec<u32>,
}

impl Day {
    pub fn total(&self) -> u32 {
        self.apps.values().map(|app| app.secs).sum()
    }
}

/// Every day on record, by "2026-11-24".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log {
    pub days: BTreeMap<String, Day>,
}

/// What the host saw at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Sample<'a> {
    /// Seconds since 1970, UTC.
    pub now: i64,
    /// Local time's lead over UTC, in seconds.
    pub offset: i32,
    /// The program in front: its full path and its name. Nothing while the
    /// PC is locked or no window is in front.
    pub app: Option<(&'a str, &'a str)>,
    /// Somebody is there: recent input, or the front app is playing sound.
    pub present: bool,
}

/// Turns samples into time on the log.
#[derive(Debug, Default)]
pub struct Tracker {
    last: Option<i64>,
    front: Option<String>,
}

pub struct Progress<'a> {
    pub key: &'a str,
    pub app: &'a App,
    previous: u32,
}

impl Progress<'_> {
    pub fn crossed(&self, minutes: u32) -> bool {
        let threshold = minutes.saturating_mul(60);
        self.previous < threshold && self.app.secs >= threshold
    }
}

impl Tracker {
    pub fn feed<'a>(
        &'a mut self,
        log: &'a mut Log,
        sample: Sample,
        skip: &[String],
    ) -> Option<Progress<'a>> {
        let elapsed = self.last.map(|last| sample.now - last);
        self.last = Some(sample.now);
        let counted = sample
            .app
            .filter(|_| sample.present)
            .map(|(path, name)| (key_of(path), path, name))
            .filter(|(key, ..)| !key.is_empty() && !skip.contains(key));
        let Some((key, path, name)) = counted else {
            self.front = None;
            return None;
        };
        let switched = self.front.as_deref() != Some(key.as_str());
        let secs = match elapsed {
            Some(gap) if (1..=MAX_GAP).contains(&gap) => gap as u32,
            _ => 0,
        };
        if secs == 0 && !switched {
            return None;
        }
        let local = sample.now + i64::from(sample.offset);
        let day = log
            .days
            .entry(day_key(local.div_euclid(86_400)))
            .or_default();
        if day.hours.len() != 24 {
            day.hours.resize(24, 0);
        }
        day.hours[(local.rem_euclid(86_400) / 3600) as usize] += secs;
        let app = day.apps.entry(key.clone()).or_default();
        let previous = app.secs;
        app.secs += secs;
        if switched {
            app.opens += 1;
            self.front = Some(key);
        }
        if app.path != path {
            app.path = path.into();
        }
        if app.name != name {
            app.name = name.into();
        }
        Some(Progress {
            key: self.front.as_deref()?,
            app,
            previous,
        })
    }
}

/// "chrome.exe" from wherever it lives.
pub fn key_of(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
}

/// Days since 1970 for a moment in local time.
pub fn day_number(now: i64, offset: i32) -> i64 {
    (now + i64::from(offset)).div_euclid(86_400)
}

/// "2026-11-24" for a day number.
pub fn day_key(days: i64) -> String {
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 0 for Monday up to 6 for Sunday.
pub fn weekday(days: i64) -> usize {
    (days + 3).rem_euclid(7) as usize
}

/// Year, month and day of a day number.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// One app's totals for a day or week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    pub name: String,
    pub path: String,
    pub secs: u32,
    pub opens: u32,
}

impl Log {
    pub fn day(&self, days: i64) -> Option<&Day> {
        self.days.get(&day_key(days))
    }

    pub fn total(&self, days: i64) -> u32 {
        self.day(days).map_or(0, Day::total)
    }

    pub fn rows(&self, day: i64) -> Vec<Row> {
        self.ranked(day, day)
    }

    pub fn week_rows(&self, today: i64) -> Vec<Row> {
        self.ranked(today - 6, today)
    }

    fn ranked(&self, first: i64, last: i64) -> Vec<Row> {
        let mut apps = BTreeMap::new();
        // Use the newest name and icon path even if an update changed them.
        for day in (first..=last).rev().filter_map(|d| self.day(d)) {
            for (key, app) in &day.apps {
                if app.secs == 0 {
                    continue;
                }
                let row = apps.entry(key).or_insert_with(|| Row {
                    key: key.clone(),
                    name: app.name.clone(),
                    path: app.path.clone(),
                    secs: 0,
                    opens: 0,
                });
                row.secs += app.secs;
                row.opens += app.opens;
            }
        }
        let mut rows: Vec<Row> = apps.into_values().collect();
        rows.sort_by(|a, b| b.secs.cmp(&a.secs).then_with(|| a.name.cmp(&b.name)));
        rows
    }

    /// Seconds in each hour of a day.
    pub fn hours(&self, days: i64) -> [u32; 24] {
        let mut out = [0; 24];
        if let Some(day) = self.day(days) {
            for (slot, secs) in out.iter_mut().zip(&day.hours) {
                *slot = *secs;
            }
        }
        out
    }

    /// The seven days ending with `today`: (day number, seconds).
    pub fn week(&self, today: i64) -> [(i64, u32); 7] {
        std::array::from_fn(|i| {
            let days = today - 6 + i as i64;
            (days, self.total(days))
        })
    }

    /// The mean of the days with any time, among the six before `today`.
    pub fn usual(&self, today: i64) -> Option<u32> {
        let used: Vec<u32> = (1..=6)
            .map(|back| self.total(today - back))
            .filter(|secs| *secs > 0)
            .collect();
        (!used.is_empty()).then(|| used.iter().sum::<u32>() / used.len() as u32)
    }

    /// Drop days older than [`KEEP_DAYS`]; true when any went.
    pub fn prune(&mut self, today: i64) -> bool {
        let oldest = day_key(today - KEEP_DAYS);
        let before = self.days.len();
        self.days.retain(|key, _| *key >= oldest);
        self.days.len() != before
    }

    /// Take one app out of every day.
    pub fn forget(&mut self, key: &str) {
        for day in self.days.values_mut() {
            day.apps.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_795_521_600; // 2026-11-24 12:00:00 UTC

    fn at(now: i64, path: &'static str, present: bool) -> Sample<'static> {
        Sample {
            now,
            offset: 0,
            app: Some((path, "App")),
            present,
        }
    }

    #[test]
    fn week_groups_by_executable_and_uses_the_last_seven_local_dates() {
        let mut log = Log::default();
        let today = 20_000;
        for (back, name, secs) in [
            (7, "Outside", 100),
            (6, "Old", 90),
            (0, "New", 120),
            (-1, "Future", 500),
        ] {
            log.days
                .entry(day_key(today - back))
                .or_default()
                .apps
                .insert(
                    "app.exe".into(),
                    App {
                        name: name.into(),
                        path: format!("{name}/app.exe"),
                        secs,
                        opens: 1,
                    },
                );
        }
        assert_eq!(
            log.week_rows(today),
            [Row {
                key: "app.exe".into(),
                name: "New".into(),
                path: "New/app.exe".into(),
                secs: 210,
                opens: 2
            }]
        );
        log.forget("app.exe");
        assert!(log.week_rows(today).is_empty());
    }

    #[test]
    fn a_reminder_fires_only_when_counted_time_crosses_the_daily_threshold() {
        let mut log = Log::default();
        let app = |now| at(now, r"C:\a\Code.exe", true);
        for day in [NOON, NOON + 86_400] {
            let mut tracker = Tracker::default();
            for secs in (0..=63).step_by(3) {
                let update = tracker.feed(&mut log, app(day + secs), &[]).unwrap();
                assert_eq!(update.key, "code.exe");
                assert_eq!(update.crossed(1), secs == 60);
                assert!(!update.crossed(0));
            }
            tracker = Tracker::default();
            assert!(
                !tracker
                    .feed(&mut log, app(day + 65), &[])
                    .unwrap()
                    .crossed(1)
            );
            assert!(
                !tracker
                    .feed(&mut log, app(day + 67), &[])
                    .unwrap()
                    .crossed(1)
            );
        }
    }

    #[test]
    fn dates_come_out_right() {
        let days = day_number(NOON, 0);
        assert_eq!(day_key(days), "2026-11-24");
        assert_eq!(weekday(days), 1, "a Tuesday");
        assert_eq!(day_key(0), "1970-01-01");
        assert_eq!(weekday(0), 3, "a Thursday");
        assert_eq!(day_key(day_number(NOON, 43_200)), "2026-11-25");
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn time_goes_to_the_app_in_front() {
        let (mut log, mut tracker) = (Log::default(), Tracker::default());
        tracker.feed(&mut log, at(NOON, r"C:\a\Code.exe", true), &[]);
        tracker.feed(&mut log, at(NOON + 2, r"C:\a\Code.exe", true), &[]);
        tracker.feed(&mut log, at(NOON + 4, r"C:\b\chrome.exe", true), &[]);
        tracker.feed(&mut log, at(NOON + 6, r"C:\a\Code.exe", true), &[]);
        let today = day_number(NOON, 0);
        let rows = log.rows(today);
        assert_eq!(rows[0].key, "code.exe");
        assert_eq!((rows[0].secs, rows[0].opens), (4, 2));
        assert_eq!((rows[1].secs, rows[1].opens), (2, 1));
        assert_eq!(log.total(today), 6);
        assert_eq!(log.hours(today)[12], 6);
    }

    #[test]
    fn away_asleep_and_skipped_time_is_not_counted() {
        let (mut log, mut tracker) = (Log::default(), Tracker::default());
        let skip = ["game.exe".to_string()];
        tracker.feed(&mut log, at(NOON, r"C:\a\Code.exe", true), &skip);
        // Away: nothing until a sample finds somebody there again.
        assert!(
            tracker
                .feed(&mut log, at(NOON + 2, r"C:\a\Code.exe", false), &skip)
                .is_none()
        );
        tracker.feed(&mut log, at(NOON + 4, r"C:\a\Code.exe", true), &skip);
        // Asleep for an hour.
        tracker.feed(&mut log, at(NOON + 3604, r"C:\a\Code.exe", true), &skip);
        assert!(
            tracker
                .feed(&mut log, at(NOON + 3606, r"D:\Game.exe", true), &skip)
                .is_none()
        );
        let today = day_number(NOON, 0);
        assert_eq!(log.total(today), 2);
        assert_eq!(log.rows(today).len(), 1);
        assert_eq!(log.rows(today)[0].opens, 2);
    }

    #[test]
    fn locked_counts_nothing() {
        let (mut log, mut tracker) = (Log::default(), Tracker::default());
        let locked = Sample {
            now: NOON,
            offset: 0,
            app: None,
            present: true,
        };
        assert!(tracker.feed(&mut log, locked, &[]).is_none());
        assert!(log.days.is_empty());
    }

    #[test]
    fn weeks_averages_and_old_days() {
        let mut log = Log::default();
        let today = day_number(NOON, 0);
        for (back, secs) in [(0, 100), (1, 300), (3, 500), (120, 900)] {
            let day = log.days.entry(day_key(today - back)).or_default();
            day.apps.insert(
                "a.exe".into(),
                App {
                    secs,
                    ..App::default()
                },
            );
        }
        let week = log.week(today);
        assert_eq!(week[6], (today, 100));
        assert_eq!(week[5].1, 300);
        assert_eq!(week[4].1, 0);
        assert_eq!(log.usual(today), Some(400));
        assert!(log.prune(today));
        assert_eq!(log.days.len(), 3);
        log.forget("a.exe");
        assert_eq!(log.total(today), 0);
        assert_eq!(Log::default().usual(today), None);
    }

    #[test]
    fn the_file_reads_back() {
        let (mut log, mut tracker) = (Log::default(), Tracker::default());
        tracker.feed(&mut log, at(NOON, r"C:\a\Code.exe", true), &[]);
        tracker.feed(&mut log, at(NOON + 5, r"C:\a\Code.exe", true), &[]);
        let text = serde_json::to_string(&log).expect("json");
        assert_eq!(serde_json::from_str::<Log>(&text).expect("log"), log);
    }
}
