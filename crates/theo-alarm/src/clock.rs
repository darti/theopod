//! Ring lifecycle: when a ring starts, snoozes and ends.
//!
//! [`AlarmClock`] holds the schedule and the ring state the firmware keeps
//! (t-233). It allocates nothing; the Wake playlist stays with the caller,
//! which passes [`crate::pick`]'s choice to [`AlarmClock::ring`].

use crate::schedule::{AlarmTime, Periodicity, Schedule, WeekId};
use crate::time::{LocalTime, Weekday};
use crate::wake::{SNOOZE_SECONDS, WakeChoice, ramp_volume};

/// How late a scheduled alarm may still ring: 10 minutes.
///
/// The firmware wakes from the RTC with some latency, and a check can land
/// a few seconds after the alarm; later than this the alarm is missed.
pub const LATE_GRACE_SECONDS: i64 = 10 * 60;

/// Ring state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ring {
    /// Not ringing.
    Idle,
    /// Ringing since `since`, playing `choice`.
    Ringing {
        /// Start of the ring (or of the ring after a snooze).
        since: LocalTime,
        /// What it plays.
        choice: WakeChoice,
    },
    /// Snoozed: rings `choice` again at `until`.
    Snoozed {
        /// End of the snooze.
        until: LocalTime,
        /// What it plays again.
        choice: WakeChoice,
    },
}

/// Why a ring is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Due {
    /// The scheduled alarm at `at`; the caller picks what it plays.
    Scheduled {
        /// When the alarm was set to ring.
        at: LocalTime,
    },
    /// A snooze ended; it rings `choice` again.
    Snooze {
        /// What the snoozed ring played.
        choice: WakeChoice,
    },
}

/// Schedule and ring state of the alarm.
///
/// Every alarm at or before the handled mark has rung or was absorbed (it
/// fell during an edit, a ring or a snooze); none rings twice. A mark later
/// than `now` (the clock was set back) is ignored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AlarmClock {
    schedule: Schedule,
    ring: Ring,
    last: Option<u32>,
    handled: Option<LocalTime>,
}

impl AlarmClock {
    /// Builds an idle clock; `handled` is the persisted mark, `None` after a reset.
    #[must_use]
    pub const fn new(schedule: Schedule, handled: Option<LocalTime>) -> Self {
        Self {
            schedule,
            ring: Ring::Idle,
            last: None,
            handled,
        }
    }

    /// Returns the schedule.
    #[must_use]
    pub const fn schedule(&self) -> &Schedule {
        &self.schedule
    }

    /// Returns the ring state.
    #[must_use]
    pub const fn state(&self) -> Ring {
        self.ring
    }

    /// Returns the episode the last ring played, if any.
    #[must_use]
    pub const fn last(&self) -> Option<u32> {
        self.last
    }

    /// Returns the handled mark, to persist across a deep sleep.
    #[must_use]
    pub const fn handled(&self) -> Option<LocalTime> {
        self.handled
    }

    /// Returns the next ring: the snooze end, or the next scheduled alarm.
    ///
    /// It can be up to [`LATE_GRACE_SECONDS`] in the past when a check came
    /// late; `None` when the master switch is off.
    #[must_use]
    pub fn next(&self, now: LocalTime) -> Option<LocalTime> {
        if !self.schedule.enabled {
            return None;
        }
        if let Ring::Snoozed { until, .. } = self.ring {
            return Some(until);
        }
        let floor = now.plus_seconds(-LATE_GRACE_SECONDS);
        let from = match self.handled {
            Some(handled) if handled <= now => floor.max(handled.plus_seconds(1)),
            _ => floor,
        };
        self.schedule.next_alarm(from)
    }

    /// Returns why a ring should start at `now`, if one should.
    #[must_use]
    pub fn due(&self, now: LocalTime) -> Option<Due> {
        match self.ring {
            Ring::Ringing { .. } => None,
            Ring::Snoozed { until, choice } => (until <= now).then_some(Due::Snooze { choice }),
            Ring::Idle => self
                .next(now)
                .filter(|at| *at <= now)
                .map(|at| Due::Scheduled { at }),
        }
    }

    /// Starts ringing `choice`, for a due alarm or on demand.
    ///
    /// Alarms up to `now` are handled; a later one still rings.
    pub fn ring(&mut self, now: LocalTime, choice: WakeChoice) {
        if let WakeChoice::Episode(id) = choice {
            self.last = Some(id);
        }
        self.ring = Ring::Ringing { since: now, choice };
        self.handled = Some(now);
    }

    /// Snoozes a ring for [`SNOOZE_SECONDS`]; ignored unless ringing.
    ///
    /// Scheduled alarms inside the snooze do not ring on their own.
    pub fn snooze(&mut self, now: LocalTime) {
        if let Ring::Ringing { choice, .. } = self.ring {
            self.ring = Ring::Snoozed {
                until: now.plus_seconds(SNOOZE_SECONDS),
                choice,
            };
            self.handled = Some(now);
        }
    }

    /// Ends a ring or a snooze; ignored when idle.
    pub fn stop(&mut self, now: LocalTime) {
        if self.ring != Ring::Idle {
            self.ring = Ring::Idle;
            self.handled = Some(now);
        }
    }

    /// Flips the master switch; off ends a ring or a snooze.
    ///
    /// Switching on never rings an alarm already past.
    pub fn toggle(&mut self, now: LocalTime) {
        self.schedule.enabled = !self.schedule.enabled;
        if !self.schedule.enabled {
            self.stop(now);
        }
        self.handled = Some(now);
    }

    /// Sets the time of one day; a time already past does not ring today.
    pub fn set_day_time(&mut self, week: WeekId, day: Weekday, time: AlarmTime, now: LocalTime) {
        self.schedule.week_mut(week).set_time(day, time);
        self.handled = Some(now);
    }

    /// Enables or disables one day.
    pub fn toggle_day(&mut self, week: WeekId, day: Weekday, now: LocalTime) {
        self.schedule.week_mut(week).toggle(day);
        self.handled = Some(now);
    }

    /// Copies one day's time and state to Monday to Friday of `week`.
    pub fn copy_to_school_days(&mut self, week: WeekId, day: Weekday, now: LocalTime) {
        self.schedule.week_mut(week).copy_to_school_days(day);
        self.handled = Some(now);
    }

    /// Sets how the weeks alternate.
    pub fn set_periodicity(&mut self, periodicity: Periodicity, now: LocalTime) {
        self.schedule.periodicity = periodicity;
        self.handled = Some(now);
    }

    /// Returns the ring volume at `now`, ramping up to `target`; `None` unless ringing.
    #[must_use]
    pub fn ring_volume(&self, now: LocalTime, target: u8) -> Option<u8> {
        let Ring::Ringing { since, .. } = self.ring else {
            return None;
        };
        // Before `since` (clock set back) counts as the ring's start.
        let elapsed = now.seconds().saturating_sub(since.seconds()).max(0);
        Some(ramp_volume(
            target,
            u32::try_from(elapsed).unwrap_or(u32::MAX),
        ))
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod clock_tests;
