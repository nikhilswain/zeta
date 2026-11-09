// SPDX-License-Identifier: GPL-3.0-or-later
//! Calendar dates without a time-zone database: unix seconds plus the
//! local offset the caller reads from the OS.

/// A day on the calendar.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// The moment, and how far local time is ahead of UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub unix: i64,
    pub offset: i32,
}

pub const DAY: i64 = 24 * 60 * 60;

impl Now {
    /// Seconds since 1970 on the local wall clock.
    pub fn local(self) -> i64 {
        self.unix + i64::from(self.offset)
    }

    pub fn today(self) -> Date {
        Date::from_days(self.local().div_euclid(DAY))
    }

    /// The unix time of a local date and time of day.
    pub fn unix_at(self, date: Date, seconds_of_day: i64) -> i64 {
        date.days() * DAY + seconds_of_day - i64::from(self.offset)
    }

    /// The local date and seconds into that day of a unix time.
    pub fn split(self, unix: i64) -> (Date, i64) {
        let local = unix + i64::from(self.offset);
        (
            Date::from_days(local.div_euclid(DAY)),
            local.rem_euclid(DAY),
        )
    }
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    /// Days since 1970-01-01 (Howard Hinnant's algorithm).
    pub fn days(self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Self { year, month, day }
    }

    pub fn add_days(self, days: i64) -> Self {
        Self::from_days(self.days() + days)
    }

    /// 0 Monday .. 6 Sunday.
    pub fn weekday(self) -> u32 {
        // 1970-01-01 was a Thursday.
        (self.days() + 3).rem_euclid(7) as u32
    }

    pub fn valid(self) -> bool {
        (1..=12).contains(&self.month) && self.day >= 1 && Date::from_days(self.days()) == self
    }
}

pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "5:00 PM", "9:30 AM".
pub fn clock_text(seconds_of_day: i64) -> String {
    let minutes = seconds_of_day.rem_euclid(DAY) / 60;
    let (hour, minute) = (minutes / 60, minutes % 60);
    let half = if hour < 12 { "AM" } else { "PM" };
    let hour12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{hour12}:{minute:02} {half}")
}

/// "Mon 9 Nov".
pub fn date_text(date: Date) -> String {
    format!(
        "{} {} {}",
        WEEKDAYS[date.weekday() as usize],
        date.day,
        MONTHS[(date.month - 1) as usize]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip_and_weekdays() {
        let date = Date::new(2026, 11, 9);
        assert_eq!(Date::from_days(date.days()), date);
        assert_eq!(date.weekday(), 0, "9 Nov 2026 is a Monday");
        assert_eq!(Date::new(1970, 1, 1).days(), 0);
        assert_eq!(Date::new(2024, 2, 28).add_days(1), Date::new(2024, 2, 29));
        assert!(!Date::new(2026, 2, 30).valid());
        assert_eq!(date_text(date), "Mon 9 Nov");
    }

    #[test]
    fn local_time_uses_the_offset() {
        // 2026-11-09 18:30 UTC, in India (+5:30) is the 10th at 00:00.
        let now = Now {
            unix: Date::new(2026, 11, 9).days() * DAY + 18 * 3600 + 1800,
            offset: 19_800,
        };
        assert_eq!(now.today(), Date::new(2026, 11, 10));
        assert_eq!(now.split(now.unix), (Date::new(2026, 11, 10), 0));
        assert_eq!(now.unix_at(Date::new(2026, 11, 10), 0), now.unix);
        assert_eq!(clock_text(17 * 3600), "5:00 PM");
        assert_eq!(clock_text(0), "12:00 AM");
    }
}
