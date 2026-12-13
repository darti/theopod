//! Weekly A/B alarm schedule and the next alarm it sets.

use crate::time::{LocalTime, MINUTES_PER_DAY, Weekday};

/// Days searched for the next alarm: two full weeks and today again.
const SEARCH_DAYS: i64 = 15;

/// A time of day, in minutes since midnight (0..1440).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AlarmTime(u16);

impl AlarmTime {
    /// 00:00.
    pub const MIDNIGHT: Self = Self(0);
    /// 07:00, the time of a day never set.
    pub const SEVEN: Self = Self(7 * 60);

    /// Validates minutes since midnight; `None` from 1440 on.
    #[must_use]
    pub const fn new(minute: u16) -> Option<Self> {
        if minute < MINUTES_PER_DAY {
            Some(Self(minute))
        } else {
            None
        }
    }

    /// Builds a time from hours (0..24) and minutes (0..60).
    #[must_use]
    pub const fn from_hm(hour: u16, minute: u16) -> Option<Self> {
        if hour < 24 && minute < 60 {
            Some(Self(hour * 60 + minute))
        } else {
            None
        }
    }

    /// Returns the minutes since midnight.
    #[must_use]
    pub const fn minute(self) -> u16 {
        self.0
    }
}

/// The alarm of one weekday.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DayAlarm {
    /// Whether the alarm rings that day.
    pub enabled: bool,
    /// When it rings; kept while disabled.
    pub time: AlarmTime,
}

impl Default for DayAlarm {
    fn default() -> Self {
        Self {
            enabled: false,
            time: AlarmTime::SEVEN,
        }
    }
}

/// Monday to Friday, the school days, at the start of a week.
pub(crate) const SCHOOL_DAYS: usize = 5;
const _: () = assert!(Weekday::Friday.index() + 1 == SCHOOL_DAYS);

/// One week of alarms, Monday first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Week {
    days: [DayAlarm; 7],
}

impl Week {
    /// Returns the alarm of `day`.
    #[must_use]
    pub fn day(&self, day: Weekday) -> DayAlarm {
        self.days[day.index()]
    }

    /// Returns every day's alarm, Monday first.
    #[must_use]
    pub fn days(&self) -> &[DayAlarm; 7] {
        &self.days
    }

    /// Sets the time of `day`, keeping whether it is enabled.
    pub fn set_time(&mut self, day: Weekday, time: AlarmTime) {
        self.days[day.index()].time = time;
    }

    /// Enables or disables `day`.
    pub fn set_enabled(&mut self, day: Weekday, enabled: bool) {
        self.days[day.index()].enabled = enabled;
    }

    /// Flips whether `day` rings.
    pub fn toggle(&mut self, day: Weekday) {
        let alarm = &mut self.days[day.index()];
        alarm.enabled = !alarm.enabled;
    }

    /// Copies the time and state of `day` to Monday to Friday.
    pub fn copy_to_school_days(&mut self, day: Weekday) {
        let alarm = self.day(day);
        self.days[..SCHOOL_DAYS].fill(alarm);
    }
}

/// Which of the two weeks applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeekId {
    /// Week A, the only one when every week is the same.
    A,
    /// Week B, used every other week only.
    B,
}

/// How the two weeks alternate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Periodicity {
    /// Week A every week; week B is kept but unused.
    EveryWeek,
    /// A and B alternate; `week_a` is a week number ([`LocalTime::week`])
    /// that is an A week.
    EveryOtherWeek {
        /// Reference A week.
        week_a: i64,
    },
}

impl Periodicity {
    /// Alternates the weeks so that the week of `now` is `current`.
    #[must_use]
    pub const fn every_other_week(now: LocalTime, current: WeekId) -> Self {
        let week = now.week();
        Self::EveryOtherWeek {
            week_a: match current {
                WeekId::A => week,
                WeekId::B => week.wrapping_sub(1),
            },
        }
    }
}

/// The whole alarm configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Schedule {
    /// Master switch: off, no day rings.
    pub enabled: bool,
    /// Week A, used every week or on A weeks.
    pub week_a: Week,
    /// Week B, used on B weeks only.
    pub week_b: Week,
    /// How A and B alternate.
    pub periodicity: Periodicity,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            week_a: Week::default(),
            week_b: Week::default(),
            periodicity: Periodicity::EveryWeek,
        }
    }
}

impl Schedule {
    /// Returns which week applies at `time`.
    #[must_use]
    pub fn week_of(&self, time: LocalTime) -> WeekId {
        match self.periodicity {
            Periodicity::EveryWeek => WeekId::A,
            Periodicity::EveryOtherWeek { week_a } => {
                if time.week().wrapping_sub(week_a).rem_euclid(2) == 0 {
                    WeekId::A
                } else {
                    WeekId::B
                }
            }
        }
    }

    /// Returns the week `id`.
    #[must_use]
    pub fn week(&self, id: WeekId) -> &Week {
        match id {
            WeekId::A => &self.week_a,
            WeekId::B => &self.week_b,
        }
    }

    /// Returns the week `id` for changes.
    pub fn week_mut(&mut self, id: WeekId) -> &mut Week {
        match id {
            WeekId::A => &mut self.week_a,
            WeekId::B => &mut self.week_b,
        }
    }

    /// Returns the first alarm at or after `now`, or `None` if none rings.
    ///
    /// An alarm exactly at `now` counts: the caller rings when `now` reaches
    /// it, then asks again from one second later.
    #[must_use]
    pub fn next_alarm(&self, now: LocalTime) -> Option<LocalTime> {
        if !self.enabled {
            return None;
        }
        (0..SEARCH_DAYS).find_map(|offset| {
            let start = LocalTime::at(now.day().saturating_add(offset), 0);
            let alarm = self.week(self.week_of(start)).day(start.weekday());
            let at = LocalTime::at(start.day(), alarm.time.minute());
            (alarm.enabled && at >= now).then_some(at)
        })
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod schedule_tests;
