// SPDX-License-Identifier: GPL-3.0-or-later
//! What the resting pill says by itself: the morning glance at the day
//! ahead, and the evening offer to move what's left to tomorrow.

use zeta_workspace::calendar::Occurrence;
use zeta_workspace::clock::{self, Date, Now};
use zeta_workspace::tasks::{Task, TaskList};

/// The evening prompt comes at or after this local hour.
pub const EVENING_HOUR: i64 = 18;
/// The day's glance waits for input at or after this local hour.
pub const MORNING_HOUR: i64 = 4;
/// Input this recent counts as the user being here.
pub const ACTIVE_MS: u64 = 3_000;

fn hour(now: Now) -> i64 {
    now.split(now.unix).1 / 3600
}

/// Open tasks due today or left from before (not the Inbox).
pub fn left_today(tasks: &TaskList, now: Now) -> impl Iterator<Item = &Task> {
    let today = now.today();
    tasks.tasks.iter().filter(move |t| {
        t.done.is_none() && !t.inbox && t.due.is_some_and(|d| now.split(d.unix).0 <= today)
    })
}

/// "3 tasks · 1st 9:30 AM" (the first meeting), or `None` with nothing
/// ahead. Short enough for the resting pill.
pub fn glance_text(tasks: &TaskList, events: &[Occurrence], now: Now) -> Option<String> {
    let count = left_today(tasks, now).count();
    let today = now.today();
    let first = events
        .iter()
        .filter(|o| !o.all_day && o.start >= now.unix && now.split(o.start).0 == today)
        .min_by_key(|o| o.start);
    let tasks_text = match count {
        0 => None,
        1 => Some("1 task".to_string()),
        n => Some(format!("{n} tasks")),
    };
    let meeting =
        first.map(|o| format!("first meeting {}", clock::clock_text(now.split(o.start).1)));
    match (tasks_text, meeting) {
        (None, None) => None,
        (Some(t), None) => Some(t),
        (None, Some(m)) => Some(capitalise(&m)),
        (Some(t), Some(_)) => Some(format!(
            "{t} · 1st {}",
            clock::clock_text(now.split(first.map_or(0, |o| o.start)).1)
        )),
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The evening prompt: once a day, from 6 PM, while tasks are left.
pub fn should_prompt(last: Option<Date>, now: Now, left: usize) -> bool {
    left > 0 && hour(now) >= EVENING_HOUR && last != Some(now.today())
}

/// The morning glance: once a day, on input from 4 AM.
pub fn should_glance(last: Option<Date>, now: Now, idle_ms: u64) -> bool {
    idle_ms <= ACTIVE_MS && hour(now) >= MORNING_HOUR && last != Some(now.today())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_workspace::clock::DAY;

    fn at(hour: i64, minute: i64) -> Now {
        Now {
            unix: Date::new(2026, 11, 10).days() * DAY + hour * 3600 + minute * 60,
            offset: 0,
        }
    }

    #[test]
    fn glance_text_counts() {
        let now = at(8, 0);
        let mut tasks = TaskList::default();
        assert_eq!(glance_text(&tasks, &[], now), None);
        tasks.add("Pay rent", now);
        tasks.add_on("Call mom", Some(now.today().add_days(-1)), now);
        tasks.add_on("Pack", Some(now.today().add_days(1)), now);
        let meeting = |h: i64, m: i64, all_day: bool| Occurrence {
            title: "Standup".into(),
            location: String::new(),
            start: now.unix_at(now.today(), h * 3600 + m * 60),
            end: now.unix_at(now.today(), h * 3600 + m * 60 + 900),
            all_day,
            color: 0,
        };
        let events = [
            meeting(0, 0, true),
            meeting(14, 0, false),
            meeting(9, 30, false),
            meeting(7, 0, false),
        ];
        assert_eq!(
            glance_text(&tasks, &events, now).as_deref(),
            Some("2 tasks · 1st 9:30 AM")
        );
        let empty = TaskList::default();
        assert_eq!(
            glance_text(&empty, &events, now).as_deref(),
            Some("First meeting 9:30 AM")
        );
    }

    #[test]
    fn evening_prompt_once_per_day() {
        let evening = at(18, 5);
        assert!(should_prompt(None, evening, 2));
        assert!(!should_prompt(None, evening, 0), "nothing left");
        assert!(!should_prompt(None, at(17, 59), 2), "too early");
        assert!(
            !should_prompt(Some(evening.today()), evening, 2),
            "already asked"
        );
        assert!(should_prompt(
            Some(evening.today().add_days(-1)),
            evening,
            2
        ));
        assert!(should_glance(None, at(7, 0), 200));
        assert!(!should_glance(None, at(3, 0), 200), "before 4 AM");
        assert!(!should_glance(None, at(7, 0), 60_000), "away");
        assert!(
            !should_glance(Some(at(7, 0).today()), at(9, 0), 0),
            "once a day"
        );
    }
}
