//! UTC calendar time of the 2000–2099 century, with Unix conversions.
//!
//! - [`DateTime`]: a valid date and time to the second, built from fields or
//!   from Unix seconds (the trusted USB UTC of ADR-0018 is a `u32`).
//!
//! The range is that of the PCF85063A real-time clock, whose year register
//! holds 0 to 99 ([`crate::Pcf85063a`]).

/// Unix time of 2000-01-01 00:00:00 UTC.
const UNIX_2000: u32 = 946_684_800;
const SECONDS_PER_DAY: u32 = 86_400;
/// 2000-01-01 was a Saturday (weekday 6, counting from Sunday).
const WEEKDAY_2000: u32 = 6;
const FIRST_YEAR: u16 = 2000;
const LAST_YEAR: u16 = 2099;

/// UTC calendar time between 2000-01-01 and 2099-12-31, to the second.
///
/// Built only through [`Self::new`] or [`Self::from_unix`], so it is
/// always a real date. Ordering is chronological.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
}

impl DateTime {
    /// Builds a time, or `None` outside the calendar or years 2000–2099.
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Option<Self> {
        let valid = (FIRST_YEAR..=LAST_YEAR).contains(&year)
            && (1..=12).contains(&month)
            && day >= 1
            && day <= days_in_month(year, month)
            && hour < 24
            && minute < 60
            && second < 60;
        valid.then_some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }

    /// Converts Unix seconds, or `None` outside years 2000–2099.
    pub fn from_unix(unix: u32) -> Option<Self> {
        let since_2000 = unix.checked_sub(UNIX_2000)?;
        let mut days = since_2000 / SECONDS_PER_DAY;
        let in_day = since_2000 % SECONDS_PER_DAY;
        let mut year = FIRST_YEAR;
        while days >= u32::from(days_in_year(year)) {
            days -= u32::from(days_in_year(year));
            year += 1;
            // A u32 reaches 2106: stop at the end of the range.
            if year > LAST_YEAR {
                return None;
            }
        }
        let mut month = 1;
        while days >= u32::from(days_in_month(year, month)) {
            days -= u32::from(days_in_month(year, month));
            month += 1;
        }
        Self::new(
            year,
            month,
            u8::try_from(days + 1).ok()?,
            u8::try_from(in_day / 3600).ok()?,
            u8::try_from(in_day / 60 % 60).ok()?,
            u8::try_from(in_day % 60).ok()?,
        )
    }

    /// Unix seconds of this time.
    pub fn unix(self) -> u32 {
        UNIX_2000 + self.days_since_2000() * SECONDS_PER_DAY + self.seconds_in_day()
    }

    /// Day of the week, 0 for Sunday to 6 for Saturday.
    pub fn weekday(self) -> u8 {
        let weekday = (self.days_since_2000() + WEEKDAY_2000) % 7;
        // Below 7.
        weekday as u8
    }

    /// Year, 2000 to 2099.
    pub fn year(self) -> u16 {
        self.year
    }

    /// Year within the century, 0 to 99.
    pub fn year_of_century(self) -> u8 {
        // The constructors bound the year to 2000-2099.
        (self.year - FIRST_YEAR) as u8
    }

    /// Month, 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// Day of the month, from 1.
    pub fn day(self) -> u8 {
        self.day
    }

    /// Hour, 0 to 23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// Minute, 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// Second, 0 to 59.
    pub fn second(self) -> u8 {
        self.second
    }

    fn days_since_2000(self) -> u32 {
        let years: u32 = (FIRST_YEAR..self.year)
            .map(|y| u32::from(days_in_year(y)))
            .sum();
        let months: u32 = (1..self.month)
            .map(|m| u32::from(days_in_month(self.year, m)))
            .sum();
        years + months + u32::from(self.day) - 1
    }

    fn seconds_in_day(self) -> u32 {
        u32::from(self.hour) * 3600 + u32::from(self.minute) * 60 + u32::from(self.second)
    }
}

fn is_leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn days_in_year(year: u16) -> u16 {
    if is_leap(year) { 366 } else { 365 }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
