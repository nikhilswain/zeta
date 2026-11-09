// SPDX-License-Identifier: GPL-3.0-or-later
//! What the island's Today tab shows, from the Workspace's notes and tasks.

use zeta_workspace::calendar::Occurrence;
use zeta_workspace::clock::{self, DAY, Now};
use zeta_workspace::notes::{self, Notebook};
use zeta_workspace::tasks::{Task, TaskList};

/// Characters of the note shown on its card.
const NOTE_SHOWN: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    Tasks,
    Notes,
    Focus,
    Calendar,
}

/// Every card, in the order offered.
pub const ALL_CARDS: [CardKind; 4] = [
    CardKind::Tasks,
    CardKind::Calendar,
    CardKind::Notes,
    CardKind::Focus,
];

/// Columns across the island: a wide card takes two.
pub const COLUMNS: u32 = 4;

/// A card as the user arranged it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardChoice {
    pub kind: CardKind,
    pub on: bool,
    pub wide: bool,
}

/// The arrangement before the user changes it: the calendar takes the
/// timer's place once a feed is added.
pub fn default_choices(has_calendar: bool) -> Vec<CardChoice> {
    ALL_CARDS
        .iter()
        .map(|&kind| CardChoice {
            kind,
            on: match kind {
                CardKind::Calendar => has_calendar,
                CardKind::Focus => !has_calendar,
                _ => true,
            },
            wide: kind == CardKind::Tasks,
        })
        .collect()
}

/// Saved choices made whole: unknown kinds dropped, repeats dropped, and
/// cards added since appended (off).
pub fn complete(mut choices: Vec<CardChoice>) -> Vec<CardChoice> {
    let mut seen = Vec::new();
    choices.retain(|c| {
        let fresh = !seen.contains(&c.kind);
        seen.push(c.kind);
        fresh
    });
    for kind in ALL_CARDS {
        if !choices.iter().any(|c| c.kind == kind) {
            choices.push(CardChoice {
                kind,
                on: false,
                wide: false,
            });
        }
    }
    choices
}

/// The cards shown: those switched on, in order, while they fit across;
/// and for each choice whether it was left out for lack of room.
pub fn layout(choices: &[CardChoice]) -> (Vec<CardSlot>, Vec<bool>) {
    let mut used = 0;
    let mut slots = Vec::new();
    let left_out = choices
        .iter()
        .map(|c| {
            if !c.on {
                return false;
            }
            let width = if c.wide { 2 } else { 1 };
            if used + width > COLUMNS {
                return true;
            }
            used += width;
            slots.push(CardSlot {
                kind: c.kind,
                wide: c.wide,
            });
            false
        })
        .collect();
    (slots, left_out)
}

impl CardKind {
    pub fn key(self) -> &'static str {
        match self {
            CardKind::Tasks => "tasks",
            CardKind::Notes => "notes",
            CardKind::Focus => "focus",
            CardKind::Calendar => "calendar",
        }
    }

    pub fn from_key(key: &str) -> Option<CardKind> {
        ALL_CARDS.iter().copied().find(|k| k.key() == key)
    }

    pub fn title(self) -> &'static str {
        match self {
            CardKind::Tasks => "Tasks",
            CardKind::Notes => "Notes",
            CardKind::Focus => "Focus timer",
            CardKind::Calendar => "Calendar",
        }
    }

    pub fn index(self) -> i32 {
        match self {
            CardKind::Tasks => 0,
            CardKind::Notes => 1,
            CardKind::Focus => 2,
            CardKind::Calendar => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardSlot {
    pub kind: CardKind,
    pub wide: bool,
}

/// Events shown on the calendar card at most.
const EVENTS_SHOWN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRowView {
    pub time: String,
    pub title: String,
    pub live: bool,
}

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
    pub calendar_note: String,
    pub calendar_empty: String,
    pub events: Vec<EventRowView>,
}

/// The window the calendar card covers: from now to the end of tomorrow.
pub fn calendar_window(now: Now) -> (i64, i64) {
    (now.unix, now.unix_at(now.today().add_days(2), 0))
}

/// Fill the calendar card from the occurrences in [`calendar_window`];
/// `problem` is why a feed failed.
pub fn add_events(
    view: &mut TodayView,
    occurrences: &[Occurrence],
    now: Now,
    problem: Option<&str>,
) {
    let today = now.today();
    let today_count = occurrences
        .iter()
        .filter(|o| now.split(o.start).0 <= today)
        .count();
    view.events = occurrences
        .iter()
        .take(EVENTS_SHOWN)
        .map(|o| EventRowView {
            time: event_time(o, now),
            title: o.title.clone(),
            live: o.start <= now.unix && now.unix < o.end,
        })
        .collect();
    view.calendar_note = match problem {
        Some(_) => "Offline".into(),
        None if today_count == 0 => String::new(),
        None => format!("{today_count} today"),
    };
    view.calendar_empty = match problem {
        Some(problem) => problem.to_string(),
        None => "Nothing else today or tomorrow".into(),
    };
}

/// "9:00 – 9:30 AM"-style times, shortened: "9:00 AM", "All day",
/// "Tmrw 9:00 AM".
fn event_time(o: &Occurrence, now: Now) -> String {
    let today = now.today();
    let (day, seconds) = now.split(o.start);
    let tomorrow = day > today;
    if o.all_day {
        return if tomorrow {
            "Tomorrow, all day"
        } else {
            "All day"
        }
        .into();
    }
    let start = clock::clock_text(seconds);
    let short = o.end > o.start && o.end - o.start < DAY;
    let end = clock::clock_text(now.split(o.end).1);
    if short && o.start <= now.unix && now.unix < o.end {
        return format!("Now – {end}");
    }
    if tomorrow {
        return format!("Tmrw {start}");
    }
    if short {
        // "4:00 – 4:30 PM": the half of the day once when both share it.
        match (start.rsplit_once(' '), end.rsplit_once(' ')) {
            (Some((from, a)), Some((_, b))) if a == b => format!("{from} – {end}"),
            _ => format!("{start} – {end}"),
        }
    } else {
        start
    }
}

/// Today's tasks still to do, then the ones done today; the selected note.
pub fn view(tasks: &TaskList, book: &Notebook, now: Now, save_failed: bool) -> TodayView {
    let today = now.today();
    let to_do = tasks.to_do(today, now, true);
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
        note_name: pad.map(|p| p.name.clone()).unwrap_or_default(),
        note_text: pad
            .map(|p| p.text.chars().take(NOTE_SHOWN).collect())
            .unwrap_or_default(),
        note_words: pad.map_or(0, |p| notes::words(&p.text)),
        problem: if save_failed {
            "Could not save".into()
        } else {
            String::new()
        },
        tasks: rows,
        ..TodayView::default()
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
    fn cards_fill_four_columns_in_order() {
        let choices = default_choices(false);
        let (slots, out) = layout(&choices);
        let kinds: Vec<CardKind> = slots.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [CardKind::Tasks, CardKind::Notes, CardKind::Focus]);
        assert!(out.iter().all(|o| !o));
        let (slots, _) = layout(&default_choices(true));
        assert_eq!(slots[1].kind, CardKind::Calendar);

        let mut all_on = default_choices(true);
        all_on.iter_mut().for_each(|c| c.on = true);
        let (slots, out) = layout(&all_on);
        assert_eq!(slots.len(), 3, "a wide card and two more fill it");
        assert_eq!(out, [false, false, false, true]);

        let saved = vec![
            CardChoice {
                kind: CardKind::Focus,
                on: true,
                wide: true,
            },
            CardChoice {
                kind: CardKind::Focus,
                on: false,
                wide: false,
            },
        ];
        let whole = complete(saved);
        assert_eq!(whole.len(), 4);
        assert_eq!(whole[0].kind, CardKind::Focus);
        assert!(whole[1..].iter().all(|c| !c.on));
        assert_eq!(CardKind::from_key("calendar"), Some(CardKind::Calendar));
    }

    #[test]
    fn the_calendar_card_shows_what_is_on_and_next() {
        let now = now();
        let event = |title: &str, start: i64, end: i64, all_day: bool| Occurrence {
            title: title.into(),
            location: String::new(),
            start,
            end,
            all_day,
        };
        let today = now.unix_at(now.today(), 0);
        let occurrences = [
            event("Trip", today, today + DAY, true),
            event("Stand-up", now.unix - 600, now.unix + 300, false),
            event("Review", today + 15 * 3600, today + 15 * 3600 + 1800, false),
            event("Gym", today + DAY + 7 * 3600, today + DAY + 8 * 3600, false),
        ];
        let mut view = TodayView::default();
        add_events(&mut view, &occurrences, now, None);
        assert_eq!(view.calendar_note, "3 today");
        assert_eq!(view.events[0].time, "All day");
        assert!(view.events[1].live);
        assert_eq!(view.events[1].time, "Now – 10:05 AM");
        assert_eq!(view.events[2].time, "3:00 – 3:30 PM");
        assert_eq!(view.events[3].time, "Tmrw 7:00 AM");
        add_events(&mut view, &[], now, Some("timed out"));
        assert_eq!(
            (view.calendar_note.as_str(), view.calendar_empty.as_str()),
            ("Offline", "timed out")
        );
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
