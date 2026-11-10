// SPDX-License-Identifier: GPL-3.0-or-later
//! Calendar events from an iCalendar (.ics) feed, the private address that
//! Google, Outlook and iCloud each give a calendar. Read-only: events,
//! all-day dates, time zones from the feed's own VTIMEZONE blocks, repeats
//! (daily, weekly by day, monthly by date or nth weekday, yearly), skipped
//! dates and moved occurrences.

use std::collections::{HashMap, HashSet};

use crate::clock::{DAY, Date, Now};

/// Occurrences worked out per event at most, so a runaway rule stops.
const MAX_STEPS: usize = 4000;

/// A moment as the feed wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stamp {
    /// A whole day.
    Date(Date),
    /// UTC ("Z").
    Utc(Date, i64),
    /// Wall-clock time in a named zone, or floating (the viewer's own).
    Local(Date, i64, Option<String>),
}

impl Stamp {
    fn date(&self) -> Date {
        match self {
            Stamp::Date(d) | Stamp::Utc(d, _) | Stamp::Local(d, _, _) => *d,
        }
    }

    fn with_date(&self, date: Date) -> Stamp {
        match self {
            Stamp::Date(_) => Stamp::Date(date),
            Stamp::Utc(_, s) => Stamp::Utc(date, *s),
            Stamp::Local(_, s, z) => Stamp::Local(date, *s, z.clone()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<usize>,
    until: Option<Stamp>,
    /// (nth, weekday 0 Monday): nth 0 means every such day.
    by_day: Vec<(i32, u32)>,
    by_month_day: Vec<i32>,
    by_month: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Event {
    uid: String,
    title: String,
    location: String,
    start: Stamp,
    end: Option<Stamp>,
    duration: Option<i64>,
    rule: Option<Rule>,
    except: Vec<Stamp>,
    /// This event replaces the occurrence of `uid` that started here.
    replaces: Option<Stamp>,
    cancelled: bool,
}

/// A zone's offsets: (local transition date and time, rule, offset to).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Zone {
    changes: Vec<ZoneChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ZoneChange {
    start: (Date, i64),
    /// Yearly: month and (nth, weekday).
    yearly: Option<(u32, i32, u32)>,
    offset: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calendar {
    events: Vec<Event>,
    zones: HashMap<String, Zone>,
}

/// One occurrence, in unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    pub title: String,
    pub location: String,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// Its feed's colour, 0..6; set by whoever holds the feeds.
    pub color: u8,
}

type Params = Vec<(String, String)>;

/// Lines with folds joined, split into (name, params, value).
fn lines(text: &str) -> Vec<(String, Params, String)> {
    let mut joined: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix([' ', '\t']) {
            if let Some(last) = joined.last_mut() {
                last.push_str(rest);
            }
        } else if !raw.is_empty() {
            joined.push(raw.to_string());
        }
    }
    joined
        .into_iter()
        .filter_map(|line| {
            let mut quoted = false;
            let colon = line.char_indices().find_map(|(i, c)| {
                if c == '"' {
                    quoted = !quoted;
                }
                (c == ':' && !quoted).then_some(i)
            })?;
            let (head, value) = (&line[..colon], &line[colon + 1..]);
            let mut parts = head.split(';');
            let name = parts.next()?.to_ascii_uppercase();
            let params = parts
                .filter_map(|p| {
                    let (k, v) = p.split_once('=')?;
                    Some((k.to_ascii_uppercase(), v.trim_matches('"').to_string()))
                })
                .collect();
            Some((name, params, value.to_string()))
        })
        .collect()
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn param<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// "20261109" or "20261109T170000" (with "Z" for UTC).
fn stamp(value: &str, params: &[(String, String)]) -> Option<Stamp> {
    let value = value.trim();
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let date_part = value.get(..8)?;
    if !digits(date_part) {
        return None;
    }
    let date = Date::new(
        date_part[..4].parse().ok()?,
        date_part[4..6].parse().ok()?,
        date_part[6..8].parse().ok()?,
    );
    if !date.valid() {
        return None;
    }
    if value.len() == 8 || param(params, "VALUE") == Some("DATE") {
        return Some(Stamp::Date(date));
    }
    let time = value.get(9..15)?;
    if value.as_bytes().get(8) != Some(&b'T') || !digits(time) {
        return None;
    }
    let seconds = time[..2].parse::<i64>().ok()? * 3600
        + time[2..4].parse::<i64>().ok()? * 60
        + time[4..6].parse::<i64>().ok()?;
    if value.ends_with('Z') {
        Some(Stamp::Utc(date, seconds))
    } else {
        Some(Stamp::Local(
            date,
            seconds,
            param(params, "TZID").map(str::to_string),
        ))
    }
}

/// "P1D", "PT1H30M", "P2W", "-PT15M".
fn duration(value: &str) -> Option<i64> {
    let (sign, rest) = match value.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix('P')?;
    let mut total = 0;
    let mut number = String::new();
    for c in rest.chars() {
        match c {
            '0'..='9' => number.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                total += n * match c {
                    'W' => 7 * DAY,
                    'D' => DAY,
                    'H' => 3600,
                    'M' => 60,
                    _ => 1,
                };
            }
            _ => return None,
        }
    }
    Some(sign * total)
}

fn weekday_code(code: &str) -> Option<u32> {
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|d| *d == code)
        .map(|i| i as u32)
}

/// "2SU", "-1FR", "MO".
fn by_day(item: &str) -> Option<(i32, u32)> {
    let split = item.len().checked_sub(2)?;
    let day = weekday_code(item.get(split..)?)?;
    let nth = match &item[..split] {
        "" => 0,
        n => n.trim_start_matches('+').parse().ok()?,
    };
    Some((nth, day))
}

fn rule(value: &str) -> Option<Rule> {
    let mut rule = Rule {
        freq: Freq::Daily,
        interval: 1,
        count: None,
        until: None,
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_month: Vec::new(),
    };
    let mut freq = None;
    for part in value.split(';') {
        let (key, val) = part.split_once('=')?;
        match key.to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = Some(match val {
                    "DAILY" => Freq::Daily,
                    "WEEKLY" => Freq::Weekly,
                    "MONTHLY" => Freq::Monthly,
                    "YEARLY" => Freq::Yearly,
                    // Hourly and finer are not calendar events people keep.
                    _ => return None,
                })
            }
            "INTERVAL" => rule.interval = val.parse::<i64>().ok()?.max(1),
            "COUNT" => rule.count = val.parse().ok(),
            "UNTIL" => rule.until = stamp(val, &[]),
            "BYDAY" => rule.by_day = val.split(',').filter_map(by_day).collect(),
            "BYMONTHDAY" => {
                rule.by_month_day = val.split(',').filter_map(|d| d.parse().ok()).collect()
            }
            "BYMONTH" => rule.by_month = val.split(',').filter_map(|m| m.parse().ok()).collect(),
            _ => {}
        }
    }
    rule.freq = freq?;
    Some(rule)
}

/// "+0530", "-0800".
fn offset(value: &str) -> Option<i32> {
    let value = value.trim();
    let sign = match value.get(..1)? {
        "+" => 1,
        "-" => -1,
        _ => return None,
    };
    let hours: i32 = value.get(1..3)?.parse().ok()?;
    let minutes: i32 = value.get(3..5)?.parse().ok()?;
    Some(sign * (hours * 3600 + minutes * 60))
}

/// Read a feed. Parts that cannot be understood are skipped.
pub fn parse(text: &str) -> Calendar {
    let mut calendar = Calendar::default();
    let mut event: Option<Event> = None;
    let mut zone: Option<(String, Zone)> = None;
    let mut change: Option<ZoneChange> = None;
    let mut depth_alarm = 0;
    for (name, params, value) in lines(text) {
        match (name.as_str(), value.trim()) {
            ("BEGIN", "VEVENT") => {
                event = Some(Event {
                    uid: String::new(),
                    title: String::new(),
                    location: String::new(),
                    start: Stamp::Date(Date::new(1970, 1, 1)),
                    end: None,
                    duration: None,
                    rule: None,
                    except: Vec::new(),
                    replaces: None,
                    cancelled: false,
                });
                continue;
            }
            ("BEGIN", "VALARM") => {
                depth_alarm += 1;
                continue;
            }
            ("END", "VALARM") => {
                depth_alarm -= 1;
                continue;
            }
            ("END", "VEVENT") => {
                if let Some(event) = event.take()
                    && event.start != Stamp::Date(Date::new(1970, 1, 1))
                {
                    calendar.events.push(event);
                }
                continue;
            }
            ("BEGIN", "VTIMEZONE") => {
                zone = Some((String::new(), Zone::default()));
                continue;
            }
            ("END", "VTIMEZONE") => {
                if let Some((id, zone)) = zone.take()
                    && !id.is_empty()
                {
                    calendar.zones.insert(id, zone);
                }
                continue;
            }
            ("BEGIN", "STANDARD" | "DAYLIGHT") => {
                change = Some(ZoneChange {
                    start: (Date::new(1970, 1, 1), 0),
                    yearly: None,
                    offset: 0,
                });
                continue;
            }
            ("END", "STANDARD" | "DAYLIGHT") => {
                if let (Some(c), Some((_, zone))) = (change.take(), zone.as_mut()) {
                    zone.changes.push(c);
                }
                continue;
            }
            _ => {}
        }
        if depth_alarm > 0 {
            continue;
        }
        if let Some(c) = change.as_mut() {
            match name.as_str() {
                "DTSTART" => {
                    if let Some(Stamp::Local(d, s, _) | Stamp::Utc(d, s)) = stamp(&value, &[]) {
                        c.start = (d, s);
                    }
                }
                "TZOFFSETTO" => c.offset = offset(&value).unwrap_or(0),
                "RRULE" => {
                    if let Some(r) = rule(&value)
                        && r.freq == Freq::Yearly
                        && let (Some(month), Some((nth, day))) =
                            (r.by_month.first(), r.by_day.first())
                    {
                        c.yearly = Some((*month, *nth, *day));
                    }
                }
                _ => {}
            }
            continue;
        }
        if let Some((id, _)) = zone.as_mut() {
            if name == "TZID" {
                *id = value.trim().to_string();
            }
            continue;
        }
        let Some(e) = event.as_mut() else { continue };
        match name.as_str() {
            "UID" => e.uid = value.trim().to_string(),
            "SUMMARY" => e.title = unescape(value.trim()),
            "LOCATION" => e.location = unescape(value.trim()),
            "DTSTART" => {
                if let Some(s) = stamp(&value, &params) {
                    e.start = s;
                }
            }
            "DTEND" => e.end = stamp(&value, &params),
            "DURATION" => e.duration = duration(value.trim()),
            "RRULE" => e.rule = rule(value.trim()),
            "EXDATE" => e
                .except
                .extend(value.split(',').filter_map(|v| stamp(v, &params))),
            "RECURRENCE-ID" => e.replaces = stamp(&value, &params),
            "STATUS" => e.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    calendar
}

/// The nth (from 1, or from -1 backwards) `weekday` of a month.
fn nth_weekday(year: i32, month: u32, nth: i32, weekday: u32) -> Option<Date> {
    if nth > 0 {
        let first = Date::new(year, month, 1);
        let ahead = (i64::from(weekday) - i64::from(first.weekday())).rem_euclid(7);
        let date = first.add_days(ahead + 7 * i64::from(nth - 1));
        (date.month == month).then_some(date)
    } else if nth < 0 {
        let next = if month == 12 {
            Date::new(year + 1, 1, 1)
        } else {
            Date::new(year, month + 1, 1)
        };
        let last = next.add_days(-1);
        let back = (i64::from(last.weekday()) - i64::from(weekday)).rem_euclid(7);
        let date = last.add_days(-back - 7 * i64::from(-nth - 1));
        (date.month == month).then_some(date)
    } else {
        None
    }
}

impl Zone {
    /// Seconds ahead of UTC at a wall-clock time in this zone.
    fn offset_at(&self, date: Date, seconds: i64) -> Option<i32> {
        let at = (date, seconds);
        let mut best: Option<((Date, i64), i32)> = None;
        for change in &self.changes {
            let mut consider = |when: (Date, i64)| {
                if when <= at && best.is_none_or(|(b, _)| when > b) {
                    best = Some((when, change.offset));
                }
            };
            match change.yearly {
                Some((month, nth, weekday)) => {
                    for year in [date.year - 1, date.year] {
                        if let Some(day) = nth_weekday(year, month, nth, weekday)
                            && (day, change.start.1) >= change.start
                        {
                            consider((day, change.start.1));
                        }
                    }
                }
                None => consider(change.start),
            }
        }
        best.map(|(_, offset)| offset)
            .or_else(|| self.changes.first().map(|c| c.offset))
    }
}

impl Calendar {
    fn unix(&self, stamp: &Stamp, local_offset: i32) -> i64 {
        match stamp {
            Stamp::Date(d) => d.days() * DAY - i64::from(local_offset),
            Stamp::Utc(d, s) => d.days() * DAY + s,
            Stamp::Local(d, s, zone) => {
                let offset = zone
                    .as_deref()
                    .and_then(|id| self.zones.get(id))
                    .and_then(|z| z.offset_at(*d, *s))
                    .unwrap_or(local_offset);
                d.days() * DAY + s - i64::from(offset)
            }
        }
    }

    /// Occurrences overlapping `from..to` (unix seconds), soonest first.
    pub fn between(&self, from: i64, to: i64, now: Now) -> Vec<Occurrence> {
        let offset = now.offset;
        // Moved occurrences, by event and original start.
        let moved: HashSet<(&str, i64)> = self
            .events
            .iter()
            .filter_map(|e| Some((e.uid.as_str(), self.unix(e.replaces.as_ref()?, offset))))
            .collect();
        let mut out = Vec::new();
        for event in &self.events {
            if event.cancelled && event.replaces.is_none() {
                continue;
            }
            let first = self.unix(&event.start, offset);
            let length = match (&event.end, event.duration) {
                (Some(end), _) => (self.unix(end, offset) - first).max(0),
                (None, Some(d)) => d.max(0),
                (None, None) if matches!(event.start, Stamp::Date(_)) => DAY,
                (None, None) => 0,
            };
            let skipped: HashSet<i64> = event.except.iter().map(|s| self.unix(s, offset)).collect();
            let mut push = |start: i64| {
                if start < to && start + length.max(1) > from {
                    out.push(Occurrence {
                        title: if event.title.is_empty() {
                            "Busy".into()
                        } else {
                            event.title.clone()
                        },
                        location: event.location.clone(),
                        start,
                        end: start + length,
                        all_day: matches!(event.start, Stamp::Date(_)),
                        color: 0,
                    });
                }
            };
            match (&event.rule, &event.replaces) {
                (_, Some(_)) => {
                    if !event.cancelled {
                        push(first);
                    }
                }
                (None, None) => push(first),
                (Some(rule), None) => {
                    let last_date = Date::from_days((to + i64::from(offset)).div_euclid(DAY) + 1);
                    for date in dates(rule, event.start.date(), last_date) {
                        let stamp = event.start.with_date(date);
                        let start = self.unix(&stamp, offset);
                        if let Some(until) = &rule.until {
                            let past = match until {
                                Stamp::Date(d) => date > *d,
                                other => start > self.unix(other, offset),
                            };
                            if past {
                                break;
                            }
                        }
                        if !skipped.contains(&start)
                            && !moved.contains(&(event.uid.as_str(), start))
                        {
                            push(start);
                        }
                    }
                }
            }
        }
        out.sort_by_key(|o| (o.start, !o.all_day));
        out
    }
}

/// The dates a rule gives from `first` (included) up to `last`, honouring
/// COUNT.
fn dates(rule: &Rule, first: Date, last: Date) -> Vec<Date> {
    let mut out = Vec::new();
    let mut steps = 0;
    let limit = rule.count.unwrap_or(usize::MAX);
    let mut period = 0i64;
    'periods: loop {
        let mut batch: Vec<Date> = match rule.freq {
            Freq::Daily => vec![first.add_days(period * rule.interval)],
            Freq::Weekly => {
                let monday = first.add_days(-i64::from(first.weekday()));
                let week = monday.add_days(7 * period * rule.interval);
                if rule.by_day.is_empty() {
                    vec![week.add_days(i64::from(first.weekday()))]
                } else {
                    rule.by_day
                        .iter()
                        .map(|(_, d)| week.add_days(i64::from(*d)))
                        .collect()
                }
            }
            Freq::Monthly => {
                let months = i64::from(first.month - 1) + period * rule.interval;
                let year = first.year + months.div_euclid(12) as i32;
                let month = months.rem_euclid(12) as u32 + 1;
                month_dates(rule, year, month, first.day)
            }
            Freq::Yearly => {
                let year = first.year + (period * rule.interval) as i32;
                let months: Vec<u32> = if rule.by_month.is_empty() {
                    vec![first.month]
                } else {
                    rule.by_month.clone()
                };
                months
                    .into_iter()
                    .flat_map(|month| {
                        if rule.by_day.is_empty() && rule.by_month_day.is_empty() {
                            let d = Date::new(year, month, first.day);
                            if d.valid() { vec![d] } else { vec![] }
                        } else {
                            month_dates(rule, year, month, first.day)
                        }
                    })
                    .collect()
            }
        };
        batch.sort();
        batch.dedup();
        for date in batch {
            if date < first {
                continue;
            }
            if date > last || out.len() >= limit {
                break 'periods;
            }
            out.push(date);
        }
        period += 1;
        steps += 1;
        if steps > MAX_STEPS {
            break;
        }
    }
    out
}

fn month_dates(rule: &Rule, year: i32, month: u32, default_day: u32) -> Vec<Date> {
    let mut out = Vec::new();
    for day in &rule.by_month_day {
        let date = if *day > 0 {
            Date::new(year, month, *day as u32)
        } else {
            let next = if month == 12 {
                Date::new(year + 1, 1, 1)
            } else {
                Date::new(year, month + 1, 1)
            };
            next.add_days(i64::from(*day))
        };
        if date.valid() && date.month == month {
            out.push(date);
        }
    }
    for (nth, weekday) in &rule.by_day {
        if *nth == 0 {
            // Every such weekday of the month.
            let mut date = nth_weekday(year, month, 1, *weekday);
            while let Some(d) = date {
                out.push(d);
                let next = d.add_days(7);
                date = (next.month == month).then_some(next);
            }
        } else if let Some(d) = nth_weekday(year, month, *nth, *weekday) {
            out.push(d);
        }
    }
    if rule.by_month_day.is_empty() && rule.by_day.is_empty() {
        let d = Date::new(year, month, default_day);
        if d.valid() {
            out.push(d);
        }
    }
    out
}

/// A `webcal://` address as the https one it stands for.
pub fn feed_url(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text
        .strip_prefix("webcal://")
        .or_else(|| text.strip_prefix("webcals://"))
        .or_else(|| text.strip_prefix("https://"))?;
    (!rest.is_empty() && !rest.contains(char::is_whitespace)).then(|| format!("https://{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Now {
        Now {
            unix: Date::new(2026, 11, 9).days() * DAY + 10 * 3600,
            offset: 19_800,
        }
    }

    fn day(d: u32) -> i64 {
        Date::new(2026, 11, d).days() * DAY
    }

    const FEED: &str = "BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VTIMEZONE\r
TZID:America/New_York\r
BEGIN:DAYLIGHT\r
TZOFFSETFROM:-0500\r
TZOFFSETTO:-0400\r
DTSTART:19700308T020000\r
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r
END:DAYLIGHT\r
BEGIN:STANDARD\r
TZOFFSETFROM:-0400\r
TZOFFSETTO:-0500\r
DTSTART:19701101T020000\r
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r
END:STANDARD\r
END:VTIMEZONE\r
BEGIN:VEVENT\r
UID:standup\r
SUMMARY:Stand-up\r
DTSTART;TZID=America/New_York:20261102T090000\r
DTEND;TZID=America/New_York:20261102T091500\r
RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR\r
EXDATE;TZID=America/New_York:20261111T090000\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:standup\r
RECURRENCE-ID;TZID=America/New_York:20261113T090000\r
SUMMARY:Stand-up (moved)\r
DTSTART;TZID=America/New_York:20261113T100000\r
DTEND;TZID=America/New_York:20261113T101500\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:trip\r
SUMMARY:Trip to Goa\\, with friends\r
LOCATION:Goa\r
DTSTART;VALUE=DATE:20261110\r
DTEND;VALUE=DATE:20261112\r
BEGIN:VALARM\r
SUMMARY:not the title\r
END:VALARM\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:review\r
SUMMARY:Design review with a very long title that is fol\r
 ded over two lines\r
DTSTART:20261109T113000Z\r
DURATION:PT1H\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:gone\r
SUMMARY:Cancelled\r
STATUS:CANCELLED\r
DTSTART:20261109T120000Z\r
END:VEVENT\r
END:VCALENDAR\r
";

    #[test]
    fn a_feed_gives_its_occurrences_in_order() {
        let calendar = parse(FEED);
        let week = calendar.between(day(9), day(17), now());
        let titles: Vec<&str> = week.iter().map(|o| o.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Design review with a very long title that is folded over two lines",
                "Stand-up",
                "Trip to Goa, with friends",
                "Stand-up (moved)",
                "Stand-up",
            ]
        );
        // 9:00 in New York in November (EST, -5) is 14:00 UTC.
        assert_eq!(week[1].start, day(9) + 14 * 3600);
        assert_eq!(week[1].end - week[1].start, 15 * 60);
        assert_eq!(week[0].end - week[0].start, 3600);
        let trip = &week[2];
        assert!(trip.all_day);
        assert_eq!(trip.location, "Goa");
        assert_eq!(trip.end - trip.start, 2 * DAY);
        assert_eq!(week[3].start, day(13) + 15 * 3600, "moved to 10:00 EST");
        assert_eq!(week[4].start, day(16) + 14 * 3600);
    }

    #[test]
    fn zones_follow_daylight_saving() {
        let calendar = parse(FEED);
        let zone = &calendar.zones["America/New_York"];
        assert_eq!(
            zone.offset_at(Date::new(2026, 7, 1), 12 * 3600),
            Some(-4 * 3600)
        );
        assert_eq!(
            zone.offset_at(Date::new(2026, 12, 1), 12 * 3600),
            Some(-5 * 3600)
        );
        assert_eq!(nth_weekday(2026, 3, 2, 6), Some(Date::new(2026, 3, 8)));
        assert_eq!(nth_weekday(2026, 10, -1, 6), Some(Date::new(2026, 10, 25)));
    }

    #[test]
    fn rules_count_until_and_monthly_days() {
        let rule = |text: &str| super::rule(text).unwrap();
        let first = Date::new(2026, 1, 31);
        let far = Date::new(2027, 12, 31);
        let monthly = dates(&rule("FREQ=MONTHLY;COUNT=3"), first, far);
        assert_eq!(
            monthly,
            [first, Date::new(2026, 3, 31), Date::new(2026, 5, 31)],
            "months without a 31st are skipped"
        );
        let last_friday = dates(&rule("FREQ=MONTHLY;BYDAY=-1FR;COUNT=2"), first, far);
        assert_eq!(
            last_friday,
            [Date::new(2026, 2, 27), Date::new(2026, 3, 27)]
        );
        let daily = dates(&rule("FREQ=DAILY;INTERVAL=2"), first, Date::new(2026, 2, 5));
        assert_eq!(daily.len(), 3);
        assert_eq!(
            dates(&rule("FREQ=YEARLY"), Date::new(2024, 2, 29), far),
            [Date::new(2024, 2, 29)],
            "29 Feb comes back only in leap years"
        );
        assert!(super::rule("FREQ=HOURLY").is_none());
    }

    #[test]
    fn webcal_addresses_become_https() {
        assert_eq!(
            feed_url(" webcal://p01-calendars.icloud.com/x.ics "),
            Some("https://p01-calendars.icloud.com/x.ics".into())
        );
        assert_eq!(feed_url("http://example.com/a.ics"), None);
        assert_eq!(feed_url("https://"), None);
    }
}
