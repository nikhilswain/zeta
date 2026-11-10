// SPDX-License-Identifier: GPL-3.0-or-later
//! What the Today tile shows, and the next calendar event's tile.

use zeta_workspace::calendar::Occurrence;
use zeta_workspace::clock::{self, DAY, Date, Now};
use zeta_workspace::notes::Notebook;
use zeta_workspace::tasks::{Task, TaskList};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRowView {
    pub time: String,
    pub title: String,
    pub live: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTileView {
    pub title: String,
    pub when: String,
    pub live: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRowView {
    pub id: u64,
    pub title: String,
    pub when: String,
    pub overdue: bool,
    pub done: bool,
    pub high: bool,
    pub tags: String,
    pub from: String,
    /// The task as it would be typed, for editing.
    pub raw: String,
    /// The colour of the note it mirrors, -1 for none.
    pub note: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TodayView {
    pub date: String,
    pub is_today: bool,
    pub left: usize,
    pub done: usize,
    pub problem: String,
    /// 0 to do, 1 done: which rows `tasks` holds.
    pub tab: u8,
    pub tasks: Vec<TaskRowView>,
    /// The day's calendar events, shown faint under the tasks.
    pub events: Vec<EventRowView>,
}

/// The window the next-event tile looks in: from now to the end of tomorrow.
pub fn calendar_window(now: Now) -> (i64, i64) {
    (now.unix, now.unix_at(now.today().add_days(2), 0))
}

/// The event on now, or the next one to start.
pub fn next_event(occurrences: &[Occurrence], now: Now) -> Option<EventTileView> {
    let o = occurrences
        .iter()
        .filter(|o| !o.all_day && o.end > now.unix)
        .min_by_key(|o| o.start)?;
    let live = o.start <= now.unix;
    let (day, seconds) = now.split(o.start);
    let when = if live {
        format!("until {}", clock::clock_text(now.split(o.end).1))
    } else if o.start - now.unix <= 3600 {
        format!("in {} min", ((o.start - now.unix) / 60).max(1))
    } else if day == now.today() {
        format!("at {}", clock::clock_text(seconds))
    } else {
        format!("Tmrw {}", clock::clock_text(seconds))
    };
    Some(EventTileView {
        title: o.title.clone(),
        when,
        live,
    })
}

/// Rows for a list of events.
pub fn event_rows(occurrences: &[Occurrence], now: Now) -> Vec<EventRowView> {
    occurrences
        .iter()
        .map(|o| EventRowView {
            time: event_time(o, now),
            title: o.title.clone(),
            live: o.start <= now.unix && now.unix < o.end,
        })
        .collect()
}

/// "9:00 – 9:30 AM"-style times, shortened: "9:00 AM", "All day",
/// "Tmrw 9:00 AM".
pub fn event_time(o: &Occurrence, now: Now) -> String {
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

/// `day`'s tasks on tab `tab`: 0 those still to do (on today with the
/// leftovers when they carry over), 1 the ones done that day.
pub fn view(
    tasks: &TaskList,
    book: &Notebook,
    day: Date,
    now: Now,
    carry: bool,
    save_failed: bool,
    tab: u8,
) -> TodayView {
    let to_do = tasks.to_do(day, now, carry);
    let done = tasks.done_on(day, now);
    let rows = if tab == 1 {
        done.iter()
            .map(|task| row(task, book, day, now, true))
            .collect()
    } else {
        to_do
            .iter()
            .map(|task| row(task, book, day, now, false))
            .collect()
    };
    TodayView {
        date: clock::date_text(day),
        is_today: day == now.today(),
        left: to_do.len(),
        done: done.len(),
        problem: if save_failed {
            "Could not save".into()
        } else {
            String::new()
        },
        tab: u8::from(tab == 1),
        tasks: rows,
        events: Vec::new(),
    }
}

/// One column of the Week: the Inbox, or a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayColumn {
    /// "Inbox", "Today", "Tomorrow", "Wed".
    pub title: String,
    /// "10 Nov"; "" for the Inbox.
    pub date: String,
    pub events: Vec<EventRowView>,
    pub tasks: Vec<TaskRowView>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekView {
    pub columns: Vec<DayColumn>,
}

/// Days the Week shows after the Inbox, starting today.
pub const WEEK_DAYS: i64 = 7;

/// The Week: the Inbox, then a column per day from today, each with the
/// day's events and its tasks still to do (today with the leftovers when
/// they carry over).
pub fn week_view(
    tasks: &TaskList,
    book: &Notebook,
    occurrences: &[Occurrence],
    now: Now,
    carry: bool,
) -> WeekView {
    let today = now.today();
    let inbox = DayColumn {
        title: "Inbox".into(),
        date: String::new(),
        events: Vec::new(),
        tasks: tasks
            .inbox()
            .iter()
            .map(|task| row(task, book, today, now, false))
            .collect(),
    };
    let days = (0..WEEK_DAYS).map(|i| {
        let day = today.add_days(i);
        let title = match i {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            _ => clock::WEEKDAYS[day.weekday() as usize].to_string(),
        };
        let list = if i == 0 {
            tasks.to_do(day, now, carry)
        } else {
            tasks.day(day, now)
        };
        DayColumn {
            title,
            date: format!("{} {}", day.day, clock::MONTHS[(day.month - 1) as usize]),
            events: occurrences
                .iter()
                .filter(|o| crate::island::calendar::on_day(o, day, now))
                .map(|o| EventRowView {
                    time: if o.all_day || now.split(o.start).0 != day {
                        "All day".into()
                    } else {
                        clock::clock_text(now.split(o.start).1)
                    },
                    title: o.title.clone(),
                    live: o.start <= now.unix && now.unix < o.end,
                })
                .collect(),
            tasks: list
                .iter()
                .map(|task| {
                    let mut shown = row(task, book, day, now, false);
                    // The column says the day; a time is enough.
                    if let Some(due) = task.due.filter(|d| d.timed && shown.from.is_empty()) {
                        shown.when = clock::clock_text(now.split(due.unix).1);
                    }
                    shown
                })
                .collect(),
        }
    });
    WeekView {
        columns: std::iter::once(inbox).chain(days).collect(),
    }
}

fn row(task: &Task, book: &Notebook, day: Date, now: Now, done: bool) -> TaskRowView {
    let (when, overdue) = match task.due {
        Some(due) if !done && due.timed => when(due.unix, true, now),
        Some(due) if !done => {
            let (_, overdue) = when(due.unix, false, now);
            (String::new(), overdue)
        }
        _ => (String::new(), false),
    };
    let from = match task.due.map(|d| now.split(d.unix).0) {
        Some(date) if !done && date < day => {
            if date.add_days(1) == day {
                "from yesterday".into()
            } else {
                format!("from {}", clock::WEEKDAYS[date.weekday() as usize])
            }
        }
        _ => String::new(),
    };
    TaskRowView {
        id: task.id,
        title: task.title.clone(),
        // A leftover says where it came from instead of its date.
        when: if from.is_empty() { when } else { String::new() },
        overdue,
        done,
        high: task.high,
        tags: task
            .tags
            .iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" "),
        from,
        raw: TaskList::edit_text(task),
        note: task
            .line
            .as_ref()
            .and_then(|link| book.get(link.pad))
            .map_or(-1, |pad| i32::from(pad.color)),
    }
}

/// What the add line understood from `text`, "Tmrw 5:00 PM · #home · ⚑",
/// and whether it has a time to ring at (shown with a bell).
pub fn hint(text: &str, now: Now) -> (String, bool) {
    if text.trim().is_empty() {
        return (String::new(), false);
    }
    let parsed = zeta_workspace::when::parse_task(text, now);
    let mut parts: Vec<String> = Vec::new();
    if let Some(due) = parsed.due {
        parts.push(when(due.unix, due.timed, now).0);
    }
    parts.extend(parsed.tags.iter().map(|t| format!("#{t}")));
    if parsed.high {
        parts.push("⚑".into());
    }
    (parts.join(" · "), parsed.due.is_some_and(|d| d.timed))
}

/// "5:00 PM" today, "Yesterday", "Tue", "3 Dec"; and whether it is late.
/// A task with no time is late only once its day has passed.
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

    fn event(title: &str, start: i64, end: i64, all_day: bool) -> Occurrence {
        Occurrence {
            title: title.into(),
            location: String::new(),
            start,
            end,
            all_day,
            color: 0,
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
    fn event_rows_read_like_a_calendar() {
        let now = now();
        let today = now.unix_at(now.today(), 0);
        let rows = event_rows(
            &[
                event("Trip", today, today + DAY, true),
                event("Stand-up", now.unix - 600, now.unix + 300, false),
                event("Review", today + 15 * 3600, today + 15 * 3600 + 1800, false),
                event("Gym", today + DAY + 7 * 3600, today + DAY + 8 * 3600, false),
            ],
            now,
        );
        assert_eq!(rows[0].time, "All day");
        assert!(rows[1].live);
        assert_eq!(rows[1].time, "Now – 10:05 AM");
        assert_eq!(rows[2].time, "3:00 – 3:30 PM");
        assert_eq!(rows[3].time, "Tmrw 7:00 AM");
    }

    #[test]
    fn the_next_event_is_on_or_coming() {
        let now = now();
        let today = now.unix_at(now.today(), 0);
        assert_eq!(next_event(&[], now), None);
        let soon = event("1:1", now.unix + 25 * 60, now.unix + 3600, false);
        let later = event("Review", today + 15 * 3600, today + 16 * 3600, false);
        let all_day = event("Trip", today, today + DAY, true);
        let next = next_event(&[later.clone(), all_day, soon], now).unwrap();
        assert_eq!(
            (next.title.as_str(), next.when.as_str()),
            ("1:1", "in 25 min")
        );
        assert_eq!(
            next_event(std::slice::from_ref(&later), now).unwrap().when,
            "at 3:00 PM"
        );
        let on = event("Stand-up", now.unix - 60, now.unix + 900, false);
        let next = next_event(&[on, later], now).unwrap();
        assert!(next.live);
        assert_eq!(next.when, "until 10:15 AM");
    }

    #[test]
    fn the_view_lists_open_tasks_then_done_ones() {
        let now = now();
        let mut tasks = TaskList::default();
        let first = tasks.add("Ship the island at 5pm", now).unwrap();
        tasks.add("Water plants #home !", now);
        tasks.add_on("Old one", Some(now.today().add_days(-1)), now);
        tasks.toggle(first, now);
        let book = Notebook::default();
        let view = view(&tasks, &book, now.today(), now, true, false, 0);
        assert_eq!((view.left, view.done), (2, 1));
        assert_eq!(view.tasks[0].title, "Old one");
        assert_eq!(view.tasks[0].from, "from yesterday");
        assert_eq!(view.tasks[0].when, "");
        assert_eq!(view.tasks[1].tags, "#home");
        assert!(view.tasks[1].high);
        assert_eq!(view.date, "Mon 9 Nov");
        assert!(view.is_today);
        let tomorrow = super::view(&tasks, &book, now.today().add_days(1), now, true, false, 0);
        assert!(!tomorrow.is_today && tomorrow.tasks.is_empty());
    }

    #[test]
    fn today_view_tabs() {
        let now = now();
        let mut tasks = TaskList::default();
        let first = tasks.add("Ship it", now).unwrap();
        tasks.add("Call mom", now);
        tasks.add("Pay rent", now);
        tasks.toggle(first, now);
        let book = Notebook::default();
        let to_do = view(&tasks, &book, now.today(), now, true, false, 0);
        assert_eq!((to_do.left, to_do.done, to_do.tab), (2, 1, 0));
        assert_eq!(to_do.tasks.len(), 2);
        assert!(to_do.tasks.iter().all(|t| !t.done));
        let done = view(&tasks, &book, now.today(), now, true, false, 1);
        assert_eq!(done.tasks.len(), 1);
        assert_eq!(done.tasks[0].title, "Ship it");
        assert_eq!(done.tasks[0].raw, "Ship it");
    }

    #[test]
    fn overdue_date_only_is_red_next_day() {
        let now = now();
        let mut tasks = TaskList::default();
        tasks.add_on("Renew passport", Some(now.today()), now);
        tasks.add_on("Return library book", Some(now.today().add_days(-1)), now);
        let book = Notebook::default();
        let view = view(&tasks, &book, now.today(), now, true, false, 0);
        let row = |title: &str| {
            view.tasks
                .iter()
                .find(|t| t.title == title)
                .unwrap()
                .clone()
        };
        assert!(!row("Renew passport").overdue, "not late on its own day");
        assert!(row("Return library book").overdue, "late the day after");
    }

    #[test]
    fn preview_chip_text() {
        let now = now();
        assert_eq!(
            hint("call mom tom 5pm #home !", now),
            ("Tmrw 5:00 PM · #home · ⚑".to_string(), true)
        );
        assert_eq!(hint("pay rent fri", now), ("Fri".to_string(), false));
        assert_eq!(hint("just words #work", now), ("#work".to_string(), false));
        assert_eq!(hint("", now), (String::new(), false));
    }

    #[test]
    fn week_columns() {
        let now = now();
        let mut tasks = TaskList::default();
        tasks.add("Prep slides at 5pm", now);
        tasks.add_on("Book tickets", Some(now.today().add_days(1)), now);
        tasks.add_on("Old leftover", Some(now.today().add_days(-1)), now);
        let inbox = tasks.add("Someday", now).unwrap();
        tasks.set_day(inbox, None, now);
        let at = |days: i64, hour: i64| now.unix_at(now.today().add_days(days), hour * 3600);
        let events = [
            event("Stand-up", at(0, 9), at(0, 9) + 900, false),
            event("Dentist", at(2, 15), at(2, 16), false),
            event("Holiday", at(3, 0), at(4, 0), true),
            event("Too far", at(9, 9), at(9, 10), false),
        ];
        let week = week_view(&tasks, &Notebook::default(), &events, now, true);
        assert_eq!(week.columns.len(), 8);
        let titles: Vec<&str> = week.columns.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Inbox", "Today", "Tomorrow", "Wed", "Thu", "Fri", "Sat", "Sun"
            ]
        );
        assert_eq!(week.columns[0].date, "");
        assert_eq!(week.columns[1].date, "9 Nov");
        let names = |i: usize| -> Vec<String> {
            week.columns[i]
                .tasks
                .iter()
                .map(|t| t.title.clone())
                .collect()
        };
        assert_eq!(names(0), ["Someday"]);
        assert_eq!(
            names(1),
            ["Old leftover", "Prep slides"],
            "leftovers carry into Today"
        );
        assert_eq!(names(2), ["Book tickets"]);
        let events_in = |i: usize| -> Vec<(String, String)> {
            week.columns[i]
                .events
                .iter()
                .map(|e| (e.time.clone(), e.title.clone()))
                .collect()
        };
        assert_eq!(
            events_in(1),
            [("9:00 AM".to_string(), "Stand-up".to_string())]
        );
        assert_eq!(
            events_in(3),
            [("3:00 PM".to_string(), "Dentist".to_string())]
        );
        assert_eq!(
            events_in(4),
            [("All day".to_string(), "Holiday".to_string())]
        );
        assert!(
            week.columns
                .iter()
                .all(|c| c.events.iter().all(|e| e.title != "Too far"))
        );
    }
}
