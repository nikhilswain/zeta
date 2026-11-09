// SPDX-License-Identifier: GPL-3.0-or-later
//! Tasks with an optional due time, done or not.

use serde::{Deserialize, Serialize};

use crate::clock::{Date, Now};
use crate::when::{self, Due};

/// Done tasks older than this many days are dropped on load.
pub const KEEP_DONE_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub due: Option<Due>,
    /// Unix seconds it was ticked off.
    pub done: Option<i64>,
    pub created: i64,
    /// Its due time came and the user was told.
    #[serde(default)]
    pub reminded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskList {
    pub tasks: Vec<Task>,
    next_id: u64,
}

impl TaskList {
    pub fn repair(&mut self, now: Now) {
        let max = self.tasks.iter().map(|t| t.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max + 1);
        let limit = KEEP_DONE_DAYS * crate::clock::DAY;
        self.tasks
            .retain(|t| t.done.is_none_or(|done| now.unix - done < limit));
    }

    /// A task from what was typed ("Call mom tomorrow 5pm"); `None` for
    /// blank text.
    pub fn add(&mut self, text: &str, now: Now) -> Option<u64> {
        if text.trim().is_empty() {
            return None;
        }
        let (title, due) = when::parse(text, now);
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(Task {
            id,
            title: title.chars().take(200).collect(),
            // A time already past is not a reminder waiting to fire.
            reminded: due.is_some_and(|d| d.timed && d.unix <= now.unix),
            due,
            done: None,
            created: now.unix,
        });
        Some(id)
    }

    pub fn toggle(&mut self, id: u64, now: Now) -> bool {
        match self.tasks.iter_mut().find(|t| t.id == id) {
            Some(task) => {
                task.done = match task.done {
                    Some(_) => None,
                    None => Some(now.unix),
                };
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        self.tasks.len() != before
    }

    /// What is left to do on `date`: due that day; on today also anything
    /// overdue and anything with no date. Soonest first, undated last.
    pub fn to_do(&self, date: Date, now: Now) -> Vec<&Task> {
        let today = now.today();
        let mut list: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.done.is_none())
            .filter(|t| match t.due {
                Some(due) => {
                    let day = now.split(due.unix).0;
                    day == date || (date == today && day < today)
                }
                None => date == today,
            })
            .collect();
        list.sort_by_key(|t| (t.due.is_none(), t.due.map(|d| d.unix), t.id));
        list
    }

    /// Ticked off on `date`, latest first.
    pub fn done_on(&self, date: Date, now: Now) -> Vec<&Task> {
        let mut list: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.done.is_some_and(|done| now.split(done).0 == date))
            .collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.done));
        list
    }

    /// Timed tasks whose time has come, not yet told; they are marked told.
    pub fn take_due(&mut self, now: Now) -> Vec<Task> {
        let mut due = Vec::new();
        for task in &mut self.tasks {
            if task.done.is_none()
                && !task.reminded
                && task.due.is_some_and(|d| d.timed && d.unix <= now.unix)
            {
                task.reminded = true;
                due.push(task.clone());
            }
        }
        due
    }

    /// Done and planned on each of the `days` days ending on `last`: the
    /// Insights chart.
    pub fn week(&self, last: Date, days: i64, now: Now) -> Vec<(Date, usize, usize)> {
        (0..days)
            .rev()
            .map(|back| {
                let date = last.add_days(-back);
                let done = self
                    .tasks
                    .iter()
                    .filter(|t| t.done.is_some_and(|d| now.split(d).0 == date))
                    .count();
                let planned = self
                    .tasks
                    .iter()
                    .filter(|t| t.due.is_some_and(|d| now.split(d.unix).0 == date))
                    .count();
                (date, done, planned.max(done))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::DAY;

    fn now() -> Now {
        Now {
            unix: Date::new(2026, 11, 9).days() * DAY + 10 * 3600,
            offset: 0,
        }
    }

    #[test]
    fn today_lists_overdue_undated_and_due_today() {
        let mut list = TaskList::default();
        let now = now();
        list.add("Call mom at 5pm", now);
        list.add("Buy milk", now);
        list.add("Report tomorrow", now);
        list.tasks.push(Task {
            id: 99,
            title: "Late".into(),
            due: Some(Due {
                unix: now.unix - 2 * DAY,
                timed: false,
            }),
            done: None,
            created: 0,
            reminded: true,
        });
        let today: Vec<&str> = list
            .to_do(now.today(), now)
            .iter()
            .map(|t| t.title.as_str())
            .collect();
        assert_eq!(today, ["Late", "Call mom", "Buy milk"]);
        let tomorrow = list.to_do(now.today().add_days(1), now);
        assert_eq!(tomorrow.len(), 1);
        assert_eq!(tomorrow[0].title, "Report");
    }

    #[test]
    fn done_tasks_move_and_reminders_fire_once() {
        let mut list = TaskList::default();
        let mut now = now();
        let id = list.add("Stretch in 10 min", now).unwrap();
        assert!(list.take_due(now).is_empty());
        now.unix += 600;
        assert_eq!(list.take_due(now).len(), 1);
        assert!(list.take_due(now).is_empty());
        assert!(list.toggle(id, now));
        assert!(list.to_do(now.today(), now).is_empty());
        assert_eq!(list.done_on(now.today(), now).len(), 1);
        let week = list.week(now.today(), 7, now);
        assert_eq!(week.len(), 7);
        assert_eq!(week[6].1, 1);
        assert!(list.remove(id));
    }

    #[test]
    fn old_done_tasks_are_dropped() {
        let mut list = TaskList::default();
        let now = now();
        let id = list.add("Old", now).unwrap();
        list.toggle(
            id,
            Now {
                unix: now.unix - 40 * DAY,
                ..now
            },
        );
        list.repair(now);
        assert!(list.tasks.is_empty());
    }
}
