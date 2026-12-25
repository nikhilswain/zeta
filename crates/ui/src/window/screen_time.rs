// SPDX-License-Identifier: GPL-3.0-or-later
//! The Screen time page: today's apps, what counts as away, apps left out.

mod reminders;

use std::rc::Rc;

use slint::ComponentHandle;
use zeta_usage::Log;

use super::{SettingsUi, model};
use crate::island::usage;
use crate::{ScreenTime, UsageAppData};

/// The away times on offer, in minutes.
pub const IDLE_MINUTES: [u32; 5] = [1, 2, 3, 5, 10];

/// What the Screen time page asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenTimeChange {
    IdleMinutes(u32),
    CountSound(bool),
    Reminder {
        key: String,
        minutes: u32,
    },
    /// Leave out the app with this key (its row today).
    Skip(String),
    /// Count the app at this place among those left out again.
    CountAgain(usize),
    Clear,
}

/// "opened 12 times", "opened once".
fn opens(count: u32) -> String {
    match count {
        0 | 1 => "opened once".into(),
        n => format!("opened {n} times"),
    }
}

/// The list's rows for a day: (key, name, detail).
pub fn app_rows(log: &Log, today: i64) -> Vec<(String, String, String)> {
    log.rows(today)
        .into_iter()
        .take(12)
        .map(|row| {
            let detail = format!("{} \u{b7} {}", usage::span(row.secs), opens(row.opens));
            (row.key, row.name, detail)
        })
        .collect()
}

/// "chrome.exe" as "Chrome" when the log knows no better name.
pub fn skipped_name(log: &Log, key: &str) -> String {
    log.days
        .values()
        .rev()
        .find_map(|day| day.apps.get(key))
        .map(|app| app.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| key.trim_end_matches(".exe").to_string())
}

impl SettingsUi {
    /// Today's time and apps.
    pub fn set_screen_time(&self, log: &Log, today: i64) {
        let g = self.window.global::<ScreenTime>();
        let view = usage::view(log, today, today);
        g.set_total(format!("{} today", view.total).into());
        g.set_note(view.note.into());
        let week = usage::weekly(log, today);
        g.set_week_total(format!("{} in the last 7 days", week.total).into());
        let note = match week.apps.first() {
            Some(app) => format!("{} · Most used was {} ({})", week.note, app.name, app.time),
            None => week.note,
        };
        g.set_week_note(note.into());
        let rows = app_rows(log, today);
        *self.usage_keys.borrow_mut() = rows.iter().map(|row| row.0.clone()).collect();
        g.set_apps(model(
            rows.into_iter()
                .map(|(_, name, detail)| UsageAppData {
                    name: name.into(),
                    detail: detail.into(),
                })
                .collect(),
        ));
    }

    /// The switches, and the names of the apps left out.
    pub fn set_screen_time_options(
        &self,
        idle_minutes: u32,
        count_sound: bool,
        skipped: &[String],
    ) {
        let g = self.window.global::<ScreenTime>();
        let index = IDLE_MINUTES
            .iter()
            .position(|m| *m >= idle_minutes)
            .unwrap_or(IDLE_MINUTES.len() - 1);
        g.set_idle(index as i32);
        g.set_count_sound(count_sound);
        g.set_skipped(model(skipped.iter().map(Into::into).collect()));
    }

    pub fn on_screen_time(&self, f: impl Fn(ScreenTimeChange) + 'static) {
        let f = Rc::new(f);
        let g = self.window.global::<ScreenTime>();
        let h = f.clone();
        g.on_set_idle(move |index| {
            let minutes = IDLE_MINUTES[(index.max(0) as usize).min(IDLE_MINUTES.len() - 1)];
            h(ScreenTimeChange::IdleMinutes(minutes));
        });
        let h = f.clone();
        g.on_set_count_sound(move |on| h(ScreenTimeChange::CountSound(on)));
        let (h, keys) = (f.clone(), self.usage_keys.clone());
        g.on_skip(move |index| {
            let key = keys.borrow().get(index.max(0) as usize).cloned();
            if let Some(key) = key {
                h(ScreenTimeChange::Skip(key));
            }
        });
        let h = f.clone();
        g.on_count_again(move |index| h(ScreenTimeChange::CountAgain(index.max(0) as usize)));
        reminders::connect(self, f.clone());
        g.on_clear(move || f(ScreenTimeChange::Clear));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_usage::{App, day_key};

    #[test]
    fn rows_say_how_long_and_how_often() {
        let mut log = Log::default();
        let day = log.days.entry(day_key(100)).or_default();
        for (key, name, secs, opens) in [("a.exe", "Arc", 6_600, 12), ("b.exe", "", 90, 1)] {
            day.apps.insert(
                key.into(),
                App {
                    name: name.into(),
                    secs,
                    opens,
                    ..App::default()
                },
            );
        }
        let rows = app_rows(&log, 100);
        assert_eq!(rows[0].2, "1h 50m \u{b7} opened 12 times");
        assert_eq!(rows[1].2, "1m \u{b7} opened once");
        assert_eq!(skipped_name(&log, "a.exe"), "Arc");
        assert_eq!(skipped_name(&log, "b.exe"), "b");
        assert_eq!(skipped_name(&log, "game.exe"), "game");
    }
}
