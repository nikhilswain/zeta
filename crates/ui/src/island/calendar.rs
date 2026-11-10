// SPDX-License-Identifier: GPL-3.0-or-later
//! The Calendar view: a month grid with dots, a day's timed list, and a
//! year of tiny months that brighten on busy days.

use zeta_workspace::calendar::Occurrence;
use zeta_workspace::clock::{self, Date, Now};
use zeta_workspace::tasks::{Task, TaskList};

/// Feed colours by index, and green for tasks.
pub const TASK_COLOR: u8 = 6;
/// Dots shown on a month cell at most.
pub const MAX_DOTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub date: Date,
    /// In the month before or after.
    pub out: bool,
    pub today: bool,
    pub picked: bool,
    /// Colours of the day's events (and green for tasks), at most three.
    pub dots: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthView {
    /// "November 2026".
    pub title: String,
    /// Six weeks, Monday first.
    pub cells: Vec<Cell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MiniMonth {
    pub name: String,
    /// Blank cells before the 1st (Monday first).
    pub offset: u8,
    /// How busy each day is: 0 free, 1 one thing, 2 two or three, 3 more.
    pub levels: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayRow {
    /// "9:30 AM", "All day", "" for an untimed task.
    pub time: String,
    pub title: String,
    pub color: u8,
    /// Happening now.
    pub now: bool,
    /// The task it is, or `None` for an event.
    pub task: Option<u64>,
    pub done: bool,
    pub location: String,
    /// The event's start, to tell its occurrences apart.
    pub start: Option<i64>,
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        Date::new(year + 1, 1, 1)
    } else {
        Date::new(year, month + 1, 1)
    };
    (next.days() - Date::new(year, month, 1).days()) as u32
}

/// The month after (`step` 1) or before (-1).
pub fn step_month(year: i32, month: u32, step: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + step;
    (index.div_euclid(12), (index.rem_euclid(12) + 1) as u32)
}

/// The local days an event covers: from its start to the moment before it
/// ends (an all-day event ends at the next midnight).
pub fn days_of(o: &Occurrence, now: Now) -> (Date, Date) {
    let first = now.split(o.start).0;
    let last = now.split((o.end - 1).max(o.start)).0;
    (first, last)
}

/// The event is on at some point of `date`.
pub fn on_day(o: &Occurrence, date: Date, now: Now) -> bool {
    let (first, last) = days_of(o, now);
    first <= date && date <= last
}

fn task_day(task: &Task, now: Now) -> Option<Date> {
    task.due.map(|d| now.split(d.unix).0)
}

pub fn month_view(
    year: i32,
    month: u32,
    picked: Date,
    events: &[Occurrence],
    tasks: &TaskList,
    now: Now,
) -> MonthView {
    let first = Date::new(year, month, 1);
    let start = first.add_days(-i64::from(first.weekday()));
    let cells = (0..42)
        .map(|i| {
            let date = start.add_days(i);
            let mut dots: Vec<u8> = events
                .iter()
                .filter(|o| on_day(o, date, now))
                .map(|o| o.color)
                .collect();
            if tasks
                .tasks
                .iter()
                .any(|t| t.done.is_none() && !t.inbox && task_day(t, now) == Some(date))
            {
                dots.push(TASK_COLOR);
            }
            dots.truncate(MAX_DOTS);
            Cell {
                date,
                out: date.month != month,
                today: date == now.today(),
                picked: date == picked,
                dots,
            }
        })
        .collect();
    MonthView {
        title: format!("{} {year}", month_name(month)),
        cells,
    }
}

fn month_name(month: u32) -> &'static str {
    const NAMES: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    NAMES[(month.clamp(1, 12) - 1) as usize]
}

pub fn year_view(year: i32, events: &[Occurrence], tasks: &TaskList, now: Now) -> Vec<MiniMonth> {
    (1..=12)
        .map(|month| {
            let first = Date::new(year, month, 1);
            let levels = (1..=days_in_month(year, month))
                .map(|day| {
                    let date = Date::new(year, month, day);
                    let count = events.iter().filter(|o| on_day(o, date, now)).count()
                        + tasks
                            .tasks
                            .iter()
                            .filter(|t| !t.inbox && task_day(t, now) == Some(date))
                            .count();
                    match count {
                        0 => 0,
                        1 => 1,
                        2 | 3 => 2,
                        _ => 3,
                    }
                })
                .collect();
            MiniMonth {
                name: clock::MONTHS[(month - 1) as usize].to_string(),
                offset: first.weekday() as u8,
                levels,
            }
        })
        .collect()
}

/// A day's events and tasks in time order: all-day first, then by start,
/// then the untimed tasks.
pub fn day_view(date: Date, events: &[Occurrence], tasks: &TaskList, now: Now) -> Vec<DayRow> {
    let mut timed: Vec<(i64, DayRow)> = Vec::new();
    for o in events.iter().filter(|o| on_day(o, date, now)) {
        let (first, last) = days_of(o, now);
        let (at, time) = if o.all_day || (first < date && date < last) {
            (i64::MIN, "All day".to_string())
        } else if first < date {
            // Began on an earlier day and ends today.
            (
                i64::MIN + 1,
                format!("Until {}", clock::clock_text(now.split(o.end).1)),
            )
        } else {
            (o.start, clock::clock_text(now.split(o.start).1))
        };
        timed.push((
            at,
            DayRow {
                time,
                title: o.title.clone(),
                color: o.color,
                now: !o.all_day && o.start <= now.unix && now.unix < o.end,
                task: None,
                done: false,
                location: o.location.clone(),
                start: Some(o.start),
            },
        ));
    }
    for task in tasks
        .tasks
        .iter()
        .filter(|t| task_day(t, now) == Some(date))
    {
        let Some(due) = task.due else { continue };
        let (at, time) = if due.timed {
            (due.unix, clock::clock_text(now.split(due.unix).1))
        } else {
            (i64::MAX, String::new())
        };
        timed.push((
            at,
            DayRow {
                time,
                title: task.title.clone(),
                color: TASK_COLOR,
                now: false,
                task: Some(task.id),
                done: task.done.is_some(),
                location: String::new(),
                start: None,
            },
        ));
    }
    timed.sort_by_key(|(at, _)| *at);
    timed.into_iter().map(|(_, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeta_workspace::clock::DAY;

    fn now() -> Now {
        Now {
            unix: Date::new(2026, 11, 10).days() * DAY + 14 * 3600,
            offset: 0,
        }
    }

    fn event(title: &str, start: i64, minutes: i64, color: u8) -> Occurrence {
        Occurrence {
            title: title.into(),
            location: String::new(),
            start,
            end: start + minutes * 60,
            all_day: false,
            color,
        }
    }

    #[test]
    fn month_grid_starts_monday() {
        let now = now();
        let at = |d: u32, h: i64| now.unix_at(Date::new(2026, 11, d), h * 3600);
        let events = [event("A", at(10, 9), 30, 1), event("B", at(10, 11), 30, 2)];
        let mut tasks = TaskList::default();
        tasks.add_on("Pay rent", Some(Date::new(2026, 11, 10)), now);
        let month = month_view(2026, 11, Date::new(2026, 11, 10), &events, &tasks, now);
        assert_eq!(month.title, "November 2026");
        assert_eq!(month.cells.len(), 42);
        assert_eq!(month.cells[0].date, Date::new(2026, 10, 26));
        assert!(month.cells[0].out);
        let today = &month.cells[15];
        assert_eq!(today.date, Date::new(2026, 11, 10));
        assert!(today.today && today.picked && !today.out);
        assert_eq!(today.dots, [1, 2, TASK_COLOR]);
        assert_eq!(step_month(2026, 12, 1), (2027, 1));
        assert_eq!(step_month(2026, 1, -1), (2025, 12));
    }

    #[test]
    fn year_counts_per_day() {
        let now = now();
        let at = |m: u32, d: u32| now.unix_at(Date::new(2028, m, d), 9 * 3600);
        let mut events = vec![event("one", at(2, 1), 30, 0)];
        events.extend((0..3).map(|_| event("three", at(2, 2), 30, 0)));
        events.extend((0..5).map(|_| event("five", at(2, 3), 30, 0)));
        let year = year_view(2028, &events, &TaskList::default(), now);
        assert_eq!(year.len(), 12);
        let feb = &year[1];
        assert_eq!(feb.name, "Feb");
        assert_eq!(feb.levels.len(), 29);
        assert_eq!(&feb.levels[..4], &[1, 2, 3, 0]);
        assert_eq!(feb.offset, Date::new(2028, 2, 1).weekday() as u8);
    }

    #[test]
    fn events_show_on_every_day_they_cover() {
        let now = now();
        let day = |d: u32| Date::new(2026, 11, d);
        let trip = Occurrence {
            title: "Trip".into(),
            location: String::new(),
            start: now.unix_at(day(10), 0),
            end: now.unix_at(day(13), 0),
            all_day: true,
            color: 2,
        };
        let night = event("Night shift", now.unix_at(day(9), 22 * 3600), 8 * 60, 1);
        let events = [trip, night];
        let month = month_view(2026, 11, day(10), &events, &TaskList::default(), now);
        let dots = |d: u32| month.cells[(d + 5) as usize].dots.clone();
        assert_eq!(dots(9), [1]);
        assert_eq!(dots(10), [2, 1]);
        assert_eq!(dots(12), [2]);
        assert!(dots(13).is_empty(), "an all-day event ends at midnight");
        let rows = day_view(day(10), &events, &TaskList::default(), now);
        let shown: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.title.as_str(), r.time.as_str()))
            .collect();
        assert_eq!(
            shown,
            [("Trip", "All day"), ("Night shift", "Until 6:00 AM")]
        );
        assert_eq!(rows[1].start, Some(events[1].start));
    }

    #[test]
    fn day_view_marks_now() {
        let now = now();
        let at = |h: i64, m: i64| now.unix_at(now.today(), h * 3600 + m * 60);
        let events = [
            event("Lunch", at(13, 0), 30, 1),
            event("Review", at(13, 45), 30, 2),
        ];
        let mut tasks = TaskList::default();
        tasks.add("Ship it at 4pm", now);
        tasks.add("Water plants", now);
        let rows = day_view(now.today(), &events, &tasks, now);
        let titles: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Lunch", "Review", "Ship it", "Water plants"]);
        assert!(!rows[0].now && rows[1].now);
        assert_eq!(rows[2].time, "4:00 PM");
        assert_eq!(rows[3].time, "");
        assert!(rows[2].task.is_some() && rows[0].task.is_none());
    }
}
