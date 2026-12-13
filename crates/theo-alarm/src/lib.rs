//! Alarm schedule and wake rules of the Theo Pod (t-232, ADR-0036).
//!
//! Pure and `no_std`: no clock, no HAL, no allocation. Time is local wall
//! time given by the caller ([`LocalTime`]); converting from the RTC's UTC
//! (ADR-0035) is the firmware's job.
//!
//! - [`LocalTime`], [`Weekday`]: local time in seconds since 1970-01-01.
//! - [`Schedule`], [`Week`], [`DayAlarm`], [`AlarmTime`], [`Periodicity`],
//!   [`WeekId`]: the A/B weekly schedule and its next alarm.
//! - [`pick`], [`WakeEntry`], [`WakeChoice`]: what a ring plays.
//! - [`ramp_volume`], [`SNOOZE_SECONDS`]: ring volume ramp and snooze length.
//! - [`AlarmClock`], [`Ring`], [`Due`]: when a ring starts, snoozes and ends.
//! - [`low_battery_risk`]: whether the battery may not last until a ring.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod clock;
mod risk;
mod schedule;
mod time;
mod wake;

pub use clock::{AlarmClock, Due, LATE_GRACE_SECONDS, Ring};
pub use risk::{RISK_BATTERY_PERCENT, RISK_WINDOW_SECONDS, low_battery_risk};
pub use schedule::{AlarmTime, DayAlarm, Periodicity, Schedule, Week, WeekId};
pub use time::{LocalTime, MINUTES_PER_DAY, Weekday};
pub use wake::{
    RAMP_SECONDS, RAMP_START_PERCENT, SNOOZE_SECONDS, WAKE_PLAYLIST_MAX, WakeChoice, WakeEntry,
    pick, ramp_volume,
};
