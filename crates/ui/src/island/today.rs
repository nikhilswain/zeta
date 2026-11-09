// SPDX-License-Identifier: GPL-3.0-or-later
//! What the island's Today tab shows, from the Workspace's notes and tasks.

use zeta_workspace::clock::{self, Now};
use zeta_workspace::notes::{self, Notebook};
use zeta_workspace::tasks::{Task, TaskList};

/// Characters of the note shown on its card.
const NOTE_SHOWN: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    Tasks,
    Notes,
    Focus,
}

impl CardKind {
    pub fn index(self) -> i32 {
        match self {
            CardKind::Tasks => 0,
            CardKind::Notes => 1,
            CardKind::Focus => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardSlot {
    pub kind: CardKind,
    pub wide: bool,
}

/// The cards before the user arranges them.
pub const DEFAULT_CARDS: [CardSlot; 3] = [
    CardSlot {
        kind: CardKind::Tasks,
        wide: true,
    },
    CardSlot {
        kind: CardKind::Notes,
        wide: false,
    },
    CardSlot {
        kind: CardKind::Focus,
        wide: false,
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRowView {
    pub id: u64,
    pub title: String,
    pub when: String,
    pub overdue: bool,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TodayView {
    pub date: String,
    pub left: usize,
    pub done: usize,
    pub note_name: String,
    pub note_text: String,
    pub note_words: usize,
    pub problem: String,
    pub tasks: Vec<TaskRowView>,
}

/// Today's tasks still to do, then the ones done today; the selected note.
pub fn view(tasks: &TaskList, book: &Notebook, now: Now, save_failed: bool) -> TodayView {
    let today = now.today();
    let to_do = tasks.to_do(today, now);
    let done = tasks.done_on(today, now);
    let rows = to_do
        .iter()
        .map(|task| row(task, now, false))
        .chain(done.iter().map(|task| row(task, now, true)))
        .collect();
    let pad = book.selected();
    TodayView {
        date: clock::date_text(today),
        left: to_do.len(),
        done: done.len(),
        note_name: pad.name.clone(),
        note_text: pad.text.chars().take(NOTE_SHOWN).collect(),
        note_words: notes::words(&pad.text),
        problem: if save_failed {
            "Could not save".into()
        } else {
            String::new()
        },
        tasks: rows,
    }
}

fn row(task: &Task, now: Now, done: bool) -> TaskRowView {
    let (when, overdue) = match task.due {
        Some(due) if !done => when(due.unix, due.timed, now),
        _ => (String::new(), false),
    };
    TaskRowView {
        id: task.id,
        title: task.title.clone(),
        when,
        overdue,
        done,
    }
}

/// "5:00 PM" today, "Yesterday", "Tue", "3 Dec"; and whether it is late.
pub fn when(unix: i64, timed: bool, now: Now) -> (String, bool) {
    let today = now.today();
    let (date, seconds) = now.split(unix);
    let overdue = if timed { unix < now.unix } else { date < today };
    let days = date.days() - today.days();
    let text = match days {
        0 if timed => clock::clock_text(seconds),
        0 => "Today".into(),
        -1 => "Yesterday".into(),
        1 if timed => format!("Tmrw {}", clock::clock_text(seconds)),
        1 => "Tomorrow".into(),
        2..=6 => clock::WEEKDAYS[date.weekday() as usize].into(),
        _ => format!("{} {}", date.day, clock::MONTHS[(date.month - 1) as usize]),
    };
    (text, overdue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_workspace::clock::{DAY, Date};

    fn now() -> Now {
        Now {
            unix: Date::new(2026, 11, 9).days() * DAY + 10 * 3600,
            offset: 0,
        }
    }

    #[test]
    fn due_times_read_naturally() {
        let now = now();
        let at = |days: i64, hour: i64| now.unix_at(now.today().add_days(days), hour * 3600);
        assert_eq!(when(at(0, 17), true, now), ("5:00 PM".into(), false));
        assert_eq!(when(at(0, 9), true, now), ("9:00 AM".into(), true));
        assert_eq!(when(at(0, 0), false, now), ("Today".into(), false));
        assert_eq!(when(at(-1, 0), false, now), ("Yesterday".into(), true));
        assert_eq!(when(at(1, 0), false, now), ("Tomorrow".into(), false));
        assert_eq!(when(at(3, 0), false, now), ("Thu".into(), false));
        assert_eq!(when(at(24, 0), false, now), ("3 Dec".into(), false));
    }

    #[test]
    fn the_view_lists_open_tasks_then_done_ones() {
        let now = now();
        let mut tasks = TaskList::default();
        let first = tasks.add("Ship the island at 5pm", now).unwrap();
        tasks.add("Water plants", now);
        tasks.toggle(first, now);
        let mut book = Notebook::default();
        book.set_text(1, "one two three", now.unix);
        let view = view(&tasks, &book, now, false);
        assert_eq!((view.left, view.done), (1, 1));
        assert_eq!(view.tasks[0].title, "Water plants");
        assert!(view.tasks[1].done);
        assert_eq!(view.tasks[1].when, "", "done tasks drop their time");
        assert_eq!(view.note_words, 3);
        assert_eq!(view.date, "Mon 9 Nov");
    }
}
