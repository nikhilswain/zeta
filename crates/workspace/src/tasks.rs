// SPDX-License-Identifier: GPL-3.0-or-later
//! Tasks on a day, at a time or not, or in the Inbox with no day; done or not.

use serde::{Deserialize, Serialize};

use crate::clock::{Date, Now};
use crate::when::{self, Due};

/// Done tasks older than this many days are dropped on load.
pub const KEEP_DONE_DAYS: i64 = 30;

/// A task that mirrors a checkbox line in a note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineLink {
    pub pad: u64,
    pub key: u64,
    /// The line's tick when last synced, to tell which side changed.
    #[serde(default)]
    pub ticked: bool,
    /// The line's text when last read, so relative dates ("tmrw") keep the
    /// day they were written on.
    #[serde(default)]
    pub text: String,
}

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
    #[serde(default)]
    pub high: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Place among the untimed tasks of its day.
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub line: Option<LineLink>,
    /// No day yet: it waits in the Inbox.
    #[serde(default)]
    pub inbox: bool,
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
        // Older files kept undated tasks on every day; they belong to the
        // day they were made.
        for task in &mut self.tasks {
            if task.due.is_none() && !task.inbox {
                task.due = Some(Due {
                    unix: now.unix_at(now.split(task.created).0, 0),
                    timed: false,
                });
            }
        }
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    /// A task for today from what was typed.
    pub fn add(&mut self, text: &str, now: Now) -> Option<u64> {
        self.add_on(text, Some(now.today()), now)
    }

    /// A task from what was typed ("Call mom tom 5pm #home !"). Without a
    /// date in the text it goes on `day`, or in the Inbox for `None`.
    /// `None` for blank text.
    pub fn add_on(&mut self, text: &str, day: Option<Date>, now: Now) -> Option<u64> {
        if text.trim().is_empty() {
            return None;
        }
        let parsed = when::parse_task(text, now);
        let due = parsed.due.or_else(|| {
            day.map(|day| Due {
                unix: now.unix_at(day, 0),
                timed: false,
            })
        });
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        let order = self.tasks.iter().map(|t| t.order).max().unwrap_or(0) + 1;
        self.tasks.push(Task {
            id,
            title: parsed.title.chars().take(200).collect(),
            // A time already past is not a reminder waiting to fire.
            reminded: due.is_some_and(|d| d.timed && d.unix <= now.unix),
            due,
            done: None,
            created: now.unix,
            high: parsed.high,
            tags: parsed.tags,
            order,
            line: None,
            inbox: due.is_none(),
        });
        Some(id)
    }

    /// Change a task to what was typed; with no date in the text it keeps
    /// its day.
    pub fn edit(&mut self, id: u64, text: &str, now: Now) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let parsed = when::parse_task(text, now);
        let Some(task) = self.get_mut(id) else {
            return false;
        };
        task.title = parsed.title.chars().take(200).collect();
        task.tags = parsed.tags;
        task.high = parsed.high;
        if let Some(due) = parsed.due {
            task.due = Some(due);
            task.inbox = false;
            task.reminded = due.timed && due.unix <= now.unix;
        }
        true
    }

    /// What to show in the field when a task is edited.
    pub fn edit_text(task: &Task) -> String {
        let mut text = task.title.clone();
        for tag in &task.tags {
            text.push_str(" #");
            text.push_str(tag);
        }
        if task.high {
            text.push_str(" !");
        }
        text
    }

    /// A task dragged in a day's list and let go before `before` (or at the
    /// end): it joins that day if it was carried over from another, and
    /// takes that place among the day's untimed tasks. Timed tasks keep
    /// their place by time.
    pub fn place_before(&mut self, id: u64, before: Option<u64>, day: Date, now: Now) -> bool {
        let Some(task) = self.get(id) else {
            return false;
        };
        let mut changed = false;
        if task.due.is_none_or(|d| now.split(d.unix).0 != day) {
            changed = self.set_day(id, Some(day), now);
        }
        let untimed: Vec<u64> = self
            .day(day, now)
            .iter()
            .filter(|t| !t.due.is_some_and(|d| d.timed))
            .map(|t| t.id)
            .collect();
        if !untimed.contains(&id) {
            return changed;
        }
        let mut ids: Vec<u64> = untimed.iter().copied().filter(|&o| o != id).collect();
        let at = before
            .and_then(|b| ids.iter().position(|&o| o == b))
            .unwrap_or(ids.len());
        ids.insert(at, id);
        if ids == untimed {
            return changed;
        }
        for (place, other) in ids.iter().enumerate() {
            if let Some(task) = self.get_mut(*other) {
                task.order = place as i64;
            }
        }
        true
    }

    /// Move a task to a day, keeping its time of day; `None` puts it in the
    /// Inbox.
    pub fn set_day(&mut self, id: u64, day: Option<Date>, now: Now) -> bool {
        let order = self.tasks.iter().map(|t| t.order).max().unwrap_or(0) + 1;
        let Some(task) = self.get_mut(id) else {
            return false;
        };
        match day {
            None => {
                task.due = None;
                task.inbox = true;
                task.reminded = false;
            }
            Some(day) => {
                let due = match task.due {
                    Some(due) if due.timed => Due {
                        unix: now.unix_at(day, now.split(due.unix).1),
                        timed: true,
                    },
                    _ => Due {
                        unix: now.unix_at(day, 0),
                        timed: false,
                    },
                };
                task.due = Some(due);
                task.inbox = false;
                task.reminded = due.timed && due.unix <= now.unix;
            }
        }
        task.order = order;
        true
    }

    pub fn set_high(&mut self, id: u64, high: bool) -> bool {
        match self.get_mut(id) {
            Some(task) => {
                task.high = high;
                true
            }
            None => false,
        }
    }

    /// Put a task at `to` in the list it is shown in (its day or the Inbox).
    pub fn reorder(&mut self, id: u64, to: usize, now: Now) {
        let Some(task) = self.get(id) else {
            return;
        };
        let mut ids: Vec<u64> = match (task.inbox, task.due) {
            (true, _) => self.inbox().iter().map(|t| t.id).collect(),
            (false, Some(due)) => self
                .day(now.split(due.unix).0, now)
                .iter()
                .map(|t| t.id)
                .collect(),
            (false, None) => return,
        };
        ids.retain(|&other| other != id);
        ids.insert(to.min(ids.len()), id);
        for (place, other) in ids.iter().enumerate() {
            if let Some(task) = self.get_mut(*other) {
                task.order = place as i64;
            }
        }
    }

    /// Undone tasks with no day, in order.
    pub fn inbox(&self) -> Vec<&Task> {
        let mut list: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.done.is_none() && t.inbox)
            .collect();
        list.sort_by_key(|t| (t.order, t.id));
        list
    }

    /// Undone tasks on `date`: timed ones by time, then the rest in order.
    pub fn day(&self, date: Date, now: Now) -> Vec<&Task> {
        let mut list: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.done.is_none() && !t.inbox)
            .filter(|t| t.due.is_some_and(|d| now.split(d.unix).0 == date))
            .collect();
        sort_day(&mut list);
        list
    }

    /// Undone tasks from days before `today`, oldest first.
    pub fn leftovers(&self, today: Date, now: Now) -> Vec<&Task> {
        let mut list: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.done.is_none() && !t.inbox)
            .filter(|t| t.due.is_some_and(|d| now.split(d.unix).0 < today))
            .collect();
        list.sort_by_key(|t| (t.due.map(|d| d.unix), t.order, t.id));
        list
    }

    /// What is left to do on `date`; on today also the leftovers when they
    /// carry over.
    pub fn to_do(&self, date: Date, now: Now, carry: bool) -> Vec<&Task> {
        let mut list = if carry && date == now.today() {
            self.leftovers(date, now)
        } else {
            Vec::new()
        };
        list.extend(self.day(date, now));
        list
    }

    pub fn toggle(&mut self, id: u64, now: Now) -> bool {
        match self.get_mut(id) {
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

    /// Put back a removed task (Undo).
    pub fn restore(&mut self, task: Task) {
        if self.get(task.id).is_none() {
            self.next_id = self.next_id.max(task.id + 1);
            self.tasks.push(task);
        }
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

fn sort_day(list: &mut [&Task]) {
    list.sort_by_key(|t| {
        let timed = t.due.is_some_and(|d| d.timed);
        (
            !timed,
            if timed {
                t.due.map_or(0, |d| d.unix)
            } else {
                0
            },
            t.order,
            t.id,
        )
    });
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
            high: false,
            tags: Vec::new(),
            order: 0,
            line: None,
            inbox: false,
        });
        let today: Vec<&str> = list
            .to_do(now.today(), now, true)
            .iter()
            .map(|t| t.title.as_str())
            .collect();
        assert_eq!(today, ["Late", "Call mom", "Buy milk"]);
        let tomorrow = list.to_do(now.today().add_days(1), now, true);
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
        assert!(list.to_do(now.today(), now, true).is_empty());
        assert_eq!(list.done_on(now.today(), now).len(), 1);
        let week = list.week(now.today(), 7, now);
        assert_eq!(week.len(), 7);
        assert_eq!(week[6].1, 1);
        assert!(list.remove(id));
    }

    fn titles(list: Vec<&Task>) -> Vec<String> {
        list.iter().map(|t| t.title.clone()).collect()
    }

    #[test]
    fn added_on_day_gets_that_day() {
        let mut list = TaskList::default();
        let now = now();
        let day = now.today().add_days(2);
        let id = list.add_on("Pack #trip !", Some(day), now).unwrap();
        let task = list.get(id).unwrap();
        assert_eq!(
            task.due,
            Some(Due {
                unix: now.unix_at(day, 0),
                timed: false
            })
        );
        assert_eq!(task.tags, ["trip"]);
        assert!(task.high && !task.inbox);
        let id = list.add_on("Call tom 5pm", Some(day), now).unwrap();
        let due = list.get(id).unwrap().due.unwrap();
        assert!(due.timed, "a date typed wins over the shown day");
        assert_eq!(now.split(due.unix).0, now.today().add_days(1));
    }

    #[test]
    fn inbox_only_when_none() {
        let mut list = TaskList::default();
        let now = now();
        list.add_on("Someday", None, now);
        list.add_on("Water plants", Some(now.today()), now);
        assert_eq!(titles(list.inbox()), ["Someday"]);
        assert_eq!(titles(list.to_do(now.today(), now, true)), ["Water plants"]);
    }

    #[test]
    fn dragging_in_a_day_reorders() {
        let mut list = TaskList::default();
        let now = now();
        let today = now.today();
        let a = list.add_on("A", Some(today), now).unwrap();
        let b = list.add_on("B", Some(today), now).unwrap();
        let c = list.add_on("C", Some(today), now).unwrap();
        let timed = list.add_on("Call at 5pm", Some(today), now).unwrap();
        let old = list.add_on("Old", Some(today.add_days(-2)), now).unwrap();
        let titles = |list: &TaskList| -> Vec<String> {
            list.day(today, now)
                .iter()
                .map(|t| t.title.clone())
                .collect()
        };
        assert!(list.place_before(c, Some(a), today, now));
        assert_eq!(titles(&list), ["Call", "C", "A", "B"]);
        assert!(list.place_before(c, None, today, now), "to the end");
        assert_eq!(titles(&list), ["Call", "A", "B", "C"]);
        assert!(!list.place_before(c, None, today, now), "already there");
        assert!(
            !list.place_before(timed, Some(a), today, now),
            "timed keeps its time"
        );
        assert!(
            list.place_before(old, Some(b), today, now),
            "a leftover joins the day"
        );
        assert_eq!(titles(&list), ["Call", "A", "Old", "B", "C"]);
        assert!(!list.place_before(999, None, today, now));
    }

    #[test]
    fn move_and_reorder_bounds() {
        let mut list = TaskList::default();
        let now = now();
        let only = list.add_on("Call at 5pm", Some(now.today()), now).unwrap();
        list.reorder(only, 99, now);
        let next = now.today().add_days(3);
        assert!(list.set_day(only, Some(next), now));
        let due = list.get(only).unwrap().due.unwrap();
        assert_eq!(now.split(due.unix), (next, 17 * 3600));
        assert!(list.set_day(only, None, now));
        assert!(list.get(only).unwrap().inbox);
        assert!(list.set_day(only, Some(next), now));
        assert!(!list.get(only).unwrap().inbox);
        assert!(
            !list.get(only).unwrap().due.unwrap().timed,
            "from the Inbox it has no time"
        );
        let a = list.add_on("A", Some(next), now).unwrap();
        let b = list.add_on("B", Some(next), now).unwrap();
        list.reorder(b, 0, now);
        assert_eq!(titles(list.day(next, now)), ["B", "Call", "A"]);
        list.reorder(a, 0, now);
        assert_eq!(titles(list.day(next, now)), ["A", "B", "Call"]);
        assert!(!list.set_day(12345, None, now));
    }

    #[test]
    fn timed_first_then_order() {
        let mut list = TaskList::default();
        let now = now();
        let today = Some(now.today());
        list.add_on("Plain", today, now);
        list.add_on("Late 6pm", today, now);
        list.add_on("Early 3pm", today, now);
        assert_eq!(
            titles(list.day(now.today(), now)),
            ["Early", "Late", "Plain"]
        );
    }

    #[test]
    fn leftovers_carry() {
        let mut list = TaskList::default();
        let now = now();
        list.add_on("Old", Some(now.today().add_days(-1)), now);
        list.add_on("New", Some(now.today()), now);
        assert_eq!(titles(list.leftovers(now.today(), now)), ["Old"]);
        assert_eq!(titles(list.to_do(now.today(), now, true)), ["Old", "New"]);
        assert_eq!(titles(list.to_do(now.today(), now, false)), ["New"]);
    }

    #[test]
    fn edit_reparses() {
        let mut list = TaskList::default();
        let now = now();
        let id = list.add_on("Draft", Some(now.today()), now).unwrap();
        assert!(list.edit(id, "Draft v2 #work fri", now));
        let task = list.get(id).unwrap();
        assert_eq!(task.title, "Draft v2");
        assert_eq!(task.tags, ["work"]);
        let friday = now.split(task.due.unwrap().unix).0;
        assert_ne!(friday, now.today());
        assert!(list.edit(id, "No date now", now));
        let task = list.get(id).unwrap();
        assert_eq!(task.title, "No date now");
        assert_eq!(
            now.split(task.due.unwrap().unix).0,
            friday,
            "no date typed keeps the day"
        );
        assert!(list.set_high(id, true));
        assert!(list.get(id).unwrap().high);
    }

    #[test]
    fn old_files_load() {
        let now = now();
        let json = format!(
            r#"{{"tasks":[{{"id":3,"title":"Old","due":null,"done":null,"created":{}}}],"next_id":4}}"#,
            now.unix - 2 * DAY
        );
        let mut list: TaskList = serde_json::from_str(&json).unwrap();
        list.repair(now);
        let task = list.get(3).unwrap();
        assert_eq!(
            task.due,
            Some(Due {
                unix: now.unix_at(now.today().add_days(-2), 0),
                timed: false
            })
        );
        assert!(task.tags.is_empty() && !task.high && !task.inbox);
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
