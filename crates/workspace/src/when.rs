// SPDX-License-Identifier: GPL-3.0-or-later
//! "Call mom tomorrow at 5pm": a task's title and when it is due, from the
//! words typed. Understood: today, tonight, tomorrow, weekday names, "12 nov"
//! or "nov 12", "in 20 min / 2 hours / 3 days", and times like 5pm, 5:30 pm,
//! 17:30, noon and midnight. Words that set the time leave the title.

use serde::{Deserialize, Serialize};

use crate::clock::{DAY, Date, Now};

/// When a task is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Due {
    pub unix: i64,
    /// A time of day was given; otherwise the whole day (unix is its start).
    pub timed: bool,
}

/// A typed task: its title, when it is due, its #tags and whether a `!`
/// marked it important.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub title: String,
    pub due: Option<Due>,
    pub tags: Vec<String>,
    pub high: bool,
}

/// [`parse`], also taking out `#tags` and a lone or trailing `!`.
pub fn parse_task(text: &str, now: Now) -> Parsed {
    let mut tags = Vec::new();
    let mut high = false;
    let mut kept = Vec::new();
    for word in text.split_whitespace() {
        if let Some(tag) = word.strip_prefix('#')
            && !tag.is_empty()
            && tag
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            let tag = tag.to_lowercase();
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        } else if word == "!" {
            high = true;
        } else if let Some(body) = word.strip_suffix('!')
            && !body.is_empty()
            && !body.ends_with('!')
        {
            high = true;
            kept.push(body);
        } else {
            kept.push(word);
        }
    }
    let rest = kept.join(" ");
    let (title, due) = if rest.is_empty() {
        (text.trim().to_string(), None)
    } else {
        parse(&rest, now)
    };
    Parsed {
        title,
        due,
        tags,
        high,
    }
}

/// The title with the time words taken out, and the due time they set.
pub fn parse(text: &str, now: Now) -> (String, Option<Due>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let lower: Vec<String> = words
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| c == ',' || c == '.')
                .to_lowercase()
        })
        .collect();
    let mut used = vec![false; words.len()];
    let today = now.today();
    let mut day: Option<Date> = None;
    let mut time: Option<i64> = None;
    let mut relative: Option<i64> = None;

    let mut i = 0;
    while i < lower.len() {
        let word = lower[i].as_str();
        let next = lower.get(i + 1).map(String::as_str);
        if day.is_none() {
            let found = match word {
                "today" => Some(today),
                "tonight" => {
                    time.get_or_insert(20 * 3600);
                    Some(today)
                }
                "tomorrow" | "tom" | "tmr" | "tmrw" => Some(today.add_days(1)),
                _ => weekday(word).map(|wd| {
                    let ahead = (i64::from(wd) - i64::from(today.weekday())).rem_euclid(7);
                    today.add_days(if ahead == 0 { 7 } else { ahead })
                }),
            };
            if let Some(found) = found {
                day = Some(found);
                used[i] = true;
                i += 1;
                continue;
            }
            // "12 nov" and "nov 12".
            if let Some(next) = next {
                let pair = match (
                    word.parse::<u32>(),
                    month(next),
                    month(word),
                    next.parse::<u32>(),
                ) {
                    (Ok(d), Some(m), _, _) | (_, _, Some(m), Ok(d)) => Some((d, m)),
                    _ => None,
                };
                // The next such day from today: 29 Feb waits for a leap year.
                let next_date = pair.and_then(|(d, m)| {
                    (today.year..=today.year + 8)
                        .map(|y| Date::new(y, m, d))
                        .find(|date| date.valid() && *date >= today)
                });
                if let Some(date) = next_date {
                    {
                        day = Some(date);
                        used[i] = true;
                        used[i + 1] = true;
                        i += 2;
                        continue;
                    }
                }
            }
        }
        if relative.is_none()
            && word == "in"
            && let (Some(n), Some(unit)) = (
                next.and_then(|n| n.parse::<i64>().ok()),
                lower.get(i + 2).and_then(|u| unit(u)),
            )
        {
            relative = n.checked_mul(unit);
            used[i..i + 3].iter_mut().for_each(|u| *u = true);
            i += 3;
            continue;
        }
        if time.is_none() {
            // "5 pm", "5:30 pm".
            if let Some(next) = next
                && (next == "am" || next == "pm")
                && let Some(at) = clock(&format!("{word}{next}"))
            {
                time = Some(at);
                used[i] = true;
                used[i + 1] = true;
                i += 2;
                continue;
            }
            if let Some(at) = clock(word) {
                time = Some(at);
                used[i] = true;
                i += 1;
                continue;
            }
        }
        i += 1;
    }
    // "at", "on" and "by" belong to the time words after them.
    for i in 0..words.len() {
        if !used[i]
            && matches!(lower[i].as_str(), "at" | "on" | "by")
            && used.get(i + 1).copied().unwrap_or(false)
        {
            used[i] = true;
        }
    }
    let title = words
        .iter()
        .zip(&used)
        .filter(|(_, used)| !**used)
        .map(|(word, _)| *word)
        .collect::<Vec<_>>()
        .join(" ");

    let due = if let Some(seconds) = relative {
        now.unix
            .checked_add(seconds)
            .map(|unix| Due { unix, timed: true })
    } else {
        match (day, time) {
            (Some(day), Some(time)) => Some(Due {
                unix: now.unix_at(day, time),
                timed: true,
            }),
            (Some(day), None) => Some(Due {
                unix: now.unix_at(day, 0),
                timed: false,
            }),
            (None, Some(time)) => {
                // A time already past today means tomorrow.
                let at = now.unix_at(today, time);
                Some(Due {
                    unix: if at <= now.unix { at + DAY } else { at },
                    timed: true,
                })
            }
            (None, None) => None,
        }
    };
    let title = if title.is_empty() {
        text.trim().to_string()
    } else {
        title
    };
    (title, due)
}

fn weekday(word: &str) -> Option<u32> {
    const NAMES: [[&str; 3]; 7] = [
        ["mon", "monday", ""],
        ["tue", "tuesday", "tues"],
        ["wed", "wednesday", ""],
        ["thu", "thursday", "thurs"],
        ["fri", "friday", ""],
        ["sat", "saturday", ""],
        ["sun", "sunday", ""],
    ];
    NAMES
        .iter()
        .position(|names| names.iter().any(|n| !n.is_empty() && *n == word))
        .map(|i| i as u32)
}

fn month(word: &str) -> Option<u32> {
    const NAMES: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    if word.len() < 3 {
        return None;
    }
    NAMES
        .iter()
        .position(|m| word.starts_with(m) && (word.len() == 3 || word == full_month(m)))
        .map(|i| i as u32 + 1)
}

fn full_month(short: &str) -> &'static str {
    match short {
        "jan" => "january",
        "feb" => "february",
        "mar" => "march",
        "apr" => "april",
        "may" => "may",
        "jun" => "june",
        "jul" => "july",
        "aug" => "august",
        "sep" => "september",
        "oct" => "october",
        "nov" => "november",
        _ => "december",
    }
}

fn unit(word: &str) -> Option<i64> {
    match word {
        "min" | "mins" | "minute" | "minutes" | "m" => Some(60),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3600),
        "day" | "days" | "d" => Some(DAY),
        _ => None,
    }
}

/// Seconds into the day for "5pm", "5:30pm", "17:30", "noon", "midnight".
fn clock(word: &str) -> Option<i64> {
    match word {
        "noon" => return Some(12 * 3600),
        "midnight" => return Some(0),
        _ => {}
    }
    let (body, half) = if let Some(body) = word.strip_suffix("am") {
        (body, Some(false))
    } else if let Some(body) = word.strip_suffix("pm") {
        (body, Some(true))
    } else {
        (word, None)
    };
    let (hour, minute) = match body.split_once(':') {
        Some((h, m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        // A bare number is a time only with am/pm: "3 apples" is not 3:00.
        None if half.is_some() => (body.parse::<i64>().ok()?, 0),
        None => return None,
    };
    if !(0..60).contains(&minute) {
        return None;
    }
    let hour = match half {
        Some(pm) if (1..=12).contains(&hour) => hour % 12 + if pm { 12 } else { 0 },
        Some(_) => return None,
        None if (0..24).contains(&hour) => hour,
        None => return None,
    };
    Some(hour * 3600 + minute * 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 9 Nov 2026, 10:00 local, UTC+5:30.
    fn now() -> Now {
        let offset = 19_800;
        let local = Date::new(2026, 11, 9).days() * DAY + 10 * 3600;
        Now {
            unix: local - i64::from(offset),
            offset,
        }
    }

    fn at(date: Date, hour: i64, minute: i64) -> Due {
        Due {
            unix: now().unix_at(date, hour * 3600 + minute * 60),
            timed: true,
        }
    }

    #[test]
    fn day_and_time_words_set_the_due_time() {
        let (title, due) = parse("Call mom tomorrow at 5pm", now());
        assert_eq!(title, "Call mom");
        assert_eq!(due, Some(at(Date::new(2026, 11, 10), 17, 0)));

        let (title, due) = parse("Pay bill fri 6:30 pm", now());
        assert_eq!(title, "Pay bill");
        assert_eq!(due, Some(at(Date::new(2026, 11, 13), 18, 30)));

        let (_, due) = parse("Standup mon 9:15am", now());
        assert_eq!(due, Some(at(Date::new(2026, 11, 16), 9, 15)), "next Monday");

        let (title, due) = parse("Dentist on 3 dec", now());
        assert_eq!(title, "Dentist");
        assert_eq!(
            due,
            Some(Due {
                unix: now().unix_at(Date::new(2026, 12, 3), 0),
                timed: false
            })
        );
    }

    #[test]
    fn feb_29_waits_for_a_leap_year() {
        let at = |y: i32, m: u32, d: u32| Now {
            unix: Date::new(y, m, d).days() * crate::clock::DAY + 9 * 3600,
            offset: 0,
        };
        let day_of = |text: &str, now: Now| parse(text, now).1.map(|due| now.split(due.unix).0);
        assert_eq!(
            day_of("29 feb", at(2028, 3, 5)),
            Some(Date::new(2032, 2, 29))
        );
        assert_eq!(
            day_of("feb 29", at(2027, 1, 10)),
            Some(Date::new(2028, 2, 29))
        );
        assert_eq!(
            day_of("12 nov", at(2026, 11, 20)),
            Some(Date::new(2027, 11, 12))
        );
        assert!(
            parse("in 9999999999999999 days", at(2026, 1, 1))
                .1
                .is_none()
        );
    }

    #[test]
    fn times_alone_and_relative_times() {
        let (_, due) = parse("Lunch at noon", now());
        assert_eq!(due, Some(at(Date::new(2026, 11, 9), 12, 0)));
        let (_, due) = parse("Wake 7am", now());
        assert_eq!(
            due,
            Some(at(Date::new(2026, 11, 10), 7, 0)),
            "7am has passed"
        );
        let (title, due) = parse("Stretch in 20 min", now());
        assert_eq!(title, "Stretch");
        assert_eq!(due.unwrap().unix, now().unix + 1200);
        let (_, due) = parse("Movie tonight", now());
        assert_eq!(due, Some(at(Date::new(2026, 11, 9), 20, 0)));
    }

    #[test]
    fn plain_words_are_left_alone() {
        let (title, due) = parse("Buy 3 apples at the market", now());
        assert_eq!(title, "Buy 3 apples at the market");
        assert_eq!(due, None);
        let (title, due) = parse("Read chapter 12:30", now());
        assert_eq!(title, "Read chapter");
        assert!(due.is_some());
        assert_eq!(parse("tomorrow", now()).0, "tomorrow");
    }

    #[test]
    fn tom_is_tomorrow() {
        let (title, due) = parse("call tom 5pm", now());
        assert_eq!(title, "call");
        assert_eq!(due, Some(at(Date::new(2026, 11, 10), 17, 0)));
    }

    #[test]
    fn tags_and_bang() {
        let task = parse_task("pay bill #home !", now());
        assert_eq!(task.title, "pay bill");
        assert_eq!(task.tags, ["home"]);
        assert!(task.high);
        assert_eq!(task.due, None);
        let task = parse_task("ship it! #work #q4 fri", now());
        assert_eq!(task.title, "ship it");
        assert_eq!(task.tags, ["work", "q4"]);
        assert!(task.high);
        assert!(task.due.is_some());
        let task = parse_task("C# notes", now());
        assert_eq!(task.title, "C# notes");
        assert!(task.tags.is_empty() && !task.high);
    }
}
