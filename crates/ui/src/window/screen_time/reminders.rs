// SPDX-License-Identifier: GPL-3.0-or-later
use std::{collections::BTreeMap, rc::Rc};

use slint::{ComponentHandle, Model, SharedString};
use zeta_usage::Log;

use super::{ScreenTimeChange, SettingsUi, model, skipped_name, usage::span};
use crate::{ScreenTime, UsageReminder};

const MINUTES: [u32; 10] = [0, 5, 15, 30, 45, 60, 90, 120, 180, 240];

pub(super) fn connect(ui: &SettingsUi, f: Rc<dyn Fn(ScreenTimeChange)>) {
    let g = ui.window.global::<ScreenTime>();
    let add = f.clone();
    g.on_add_reminder(move |key| {
        if !key.is_empty() {
            add(ScreenTimeChange::Reminder {
                key: key.to_string(),
                minutes: 60,
            });
        }
    });
    g.on_set_reminder(move |key, choice| {
        if let Some(&minutes) = MINUTES.get(choice as usize) {
            f(ScreenTimeChange::Reminder {
                key: key.to_string(),
                minutes,
            });
        }
    });
}

fn detail(used: u32, minutes: u32, skipped: bool) -> String {
    if skipped {
        return "Paused while this app is left out".into();
    }
    let limit = minutes.saturating_mul(60);
    if used >= limit {
        format!("{} today · Daily limit reached", span(used))
    } else {
        let left = limit - used;
        let remaining = if left < 60 {
            left
        } else {
            limit - (used / 60) * 60
        };
        format!("{} today · {} left", span(used), span(remaining))
    }
}

impl SettingsUi {
    pub fn set_screen_time_reminders(
        &self,
        log: &Log,
        today: i64,
        reminders: &BTreeMap<String, u32>,
        skip: &[String],
        island_on: bool,
    ) {
        let g = self.window.global::<ScreenTime>();
        g.set_island_on(island_on);
        if g.get_intervals().row_count() == 0 {
            g.set_intervals(model(
                MINUTES
                    .into_iter()
                    .map(|minutes| {
                        if minutes == 0 {
                            "Off".into()
                        } else {
                            format!("After {}", span(60 * minutes)).into()
                        }
                    })
                    .collect(),
            ));
        }
        let mut apps = log.week_rows(today);
        apps.retain(|row| !reminders.contains_key(&row.key) && !skip.contains(&row.key));
        apps.sort_by_cached_key(|row| (row.name.to_lowercase(), row.key.clone()));
        let mut names = vec![SharedString::from("Choose an app")];
        let mut keys = vec![SharedString::default()];
        for app in apps {
            names.push(app.name.into());
            keys.push(app.key.into());
        }
        if g.get_app_names().iter().ne(names.iter().cloned())
            || g.get_app_keys().iter().ne(keys.iter().cloned())
        {
            g.set_app_names(model(names));
            g.set_app_keys(model(keys));
        }
        let day = log.day(today);
        let rows: Vec<_> = reminders
            .iter()
            .map(|(key, &minutes)| {
                let used = day.and_then(|d| d.apps.get(key)).map_or(0, |app| app.secs);
                UsageReminder {
                    key: key.as_str().into(),
                    name: skipped_name(log, key).into(),
                    detail: detail(used, minutes, skip.contains(key)).into(),
                    choice: MINUTES
                        .iter()
                        .position(|m| *m == minutes)
                        .map_or(-1, |i| i as i32),
                }
            })
            .collect();
        if g.get_reminders().iter().ne(rows.iter().cloned()) {
            g.set_reminders(model(rows));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reminder_tracks_the_executable_even_if_the_rows_move() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = SettingsUi::new().unwrap();
        let mut log = Log::default();
        let day = log.days.entry(zeta_usage::day_key(10)).or_default();
        for (key, name) in [("z.exe", "Zulu"), ("a.exe", "Arc")] {
            day.apps.insert(
                key.into(),
                zeta_usage::App {
                    name: name.into(),
                    secs: 120,
                    ..Default::default()
                },
            );
        }
        let changes = Rc::new(std::cell::RefCell::new(Vec::new()));
        let events = changes.clone();
        ui.on_screen_time(move |event| events.borrow_mut().push(event));
        ui.set_screen_time_reminders(&log, 10, &BTreeMap::new(), &[], true);
        let g = ui.window.global::<ScreenTime>();
        assert_eq!(g.get_app_names().row_data(1).unwrap(), "Arc");
        g.invoke_add_reminder(g.get_app_keys().row_data(1).unwrap());
        let limits = BTreeMap::from([("a.exe".into(), 60)]);
        ui.set_screen_time_reminders(&log, 10, &limits, &[], true);
        assert_eq!(g.get_app_keys().row_data(1).unwrap(), "z.exe");
        let row = g.get_reminders().row_data(0).unwrap();
        g.invoke_set_reminder(row.key.clone(), 3);
        g.invoke_set_reminder(row.key, 0);
        assert_eq!(
            *changes.borrow(),
            [60, 30, 0].map(|minutes| ScreenTimeChange::Reminder {
                key: "a.exe".into(),
                minutes
            })
        );
    }

    #[test]
    fn daily_progress_distinguishes_paused_and_reached() {
        assert_eq!(detail(1800, 60, false), "30m today · 30m left");
        assert_eq!(detail(3200, 60, false), "53m today · 7m left");
        assert_eq!(detail(3599, 60, false), "59m today · <1m left");
        assert_eq!(detail(3600, 60, false), "1h today · Daily limit reached");
        assert_eq!(detail(3601, 60, true), "Paused while this app is left out");
    }
}
