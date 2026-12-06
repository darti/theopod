//! Local wall time: seconds since 1970-01-01 00:00 local, and weekdays.

/// Minutes in a day.
pub const MINUTES_PER_DAY: u16 = 24 * 60;
const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_DAY: i64 = 86_400;
/// 1970-01-01 was a Thursday: index 3 with Monday at 0.
const EPOCH_WEEKDAY: i64 = 3;

/// Day of the week, Monday first (ISO 8601).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Weekday {
    /// Monday, index 0.
    Monday,
    /// Tuesday, index 1.
    Tuesday,
    /// Wednesday, index 2.
    Wednesday,
    /// Thursday, index 3.
    Thursday,
    /// Friday, index 4.
    Friday,
    /// Saturday, index 5.
    Saturday,
    /// Sunday, index 6.
    Sunday,
}

impl Weekday {
    /// Every day, Monday first.
    pub const ALL: [Weekday; 7] = [
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
        Weekday::Sunday,
    ];

    /// Returns the index, 0 for Monday to 6 for Sunday.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Maps an index (0 Monday to 6 Sunday) to a day.
    #[must_use]
    pub fn from_index(index: usize) -> Option<Weekday> {
        Self::ALL.get(index).copied()
    }
}

/// A local wall time, in seconds since 1970-01-01 00:00 local.
///
/// Local means after the time zone and DST offset: day boundaries and
/// minutes are the ones a clock on the wall shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTime(i64);

impl LocalTime {
    /// Wraps seconds since 1970-01-01 00:00 local.
    #[must_use]
    pub const fn from_seconds(seconds: i64) -> Self {
        Self(seconds)
    }

    /// Builds the start of `minute` on `day` (days since 1970-01-01).
    ///
    /// A minute from 1440 on spills into the next days; the result
    /// saturates at the ends of the range.
    #[must_use]
    pub const fn at(day: i64, minute: u16) -> Self {
        Self(
            day.saturating_mul(SECONDS_PER_DAY)
                .saturating_add(minute as i64 * SECONDS_PER_MINUTE),
        )
    }

    /// Returns the seconds since 1970-01-01 00:00 local.
    #[must_use]
    pub const fn seconds(self) -> i64 {
        self.0
    }

    /// Returns the day, in days since 1970-01-01.
    #[must_use]
    pub const fn day(self) -> i64 {
        self.0.div_euclid(SECONDS_PER_DAY)
    }

    /// Returns the minute of the day, 0..1440.
    #[must_use]
    pub const fn minute_of_day(self) -> u16 {
        // `rem_euclid` keeps the value in 0..86_400, so the quotient fits.
        (self.0.rem_euclid(SECONDS_PER_DAY) / SECONDS_PER_MINUTE) as u16
    }

    /// Returns the day of the week.
    #[must_use]
    pub fn weekday(self) -> Weekday {
        let index = (self.day() + EPOCH_WEEKDAY).rem_euclid(7);
        // `rem_euclid(7)` is in 0..7, a valid index.
        Weekday::from_index(index as usize).unwrap_or(Weekday::Monday)
    }

    /// Returns the week number, counted in Monday-to-Sunday weeks.
    #[must_use]
    pub const fn week(self) -> i64 {
        (self.day() + EPOCH_WEEKDAY).div_euclid(7)
    }

    /// Adds seconds, saturating at the ends of the range.
    #[must_use]
    pub const fn plus_seconds(self, seconds: i64) -> Self {
        Self(self.0.saturating_add(seconds))
    }
}

#[cfg(test)]
#[path = "time_tests.rs"]
mod time_tests;
