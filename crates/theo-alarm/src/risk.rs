//! Whether the battery may run out before the next ring (t-338).

use crate::time::LocalTime;

/// A ring further away than this raises no risk yet: 12 hours.
pub const RISK_WINDOW_SECONDS: i64 = 12 * 60 * 60;

/// Below this battery level a near ring is at risk: 20 %.
pub const RISK_BATTERY_PERCENT: u8 = 20;

/// Returns whether the battery may not last until the next ring.
///
/// True when a ring is due within [`RISK_WINDOW_SECONDS`] (inclusive), the
/// battery is under [`RISK_BATTERY_PERCENT`] and the cable is unplugged.
/// No next ring (`None`), or one already past, is no risk.
#[must_use]
pub fn low_battery_risk(
    now: LocalTime,
    next: Option<LocalTime>,
    battery_percent: u8,
    charging: bool,
) -> bool {
    let Some(next) = next else {
        return false;
    };
    let ahead = next.seconds().saturating_sub(now.seconds());
    !charging
        && battery_percent < RISK_BATTERY_PERCENT
        && (0..=RISK_WINDOW_SECONDS).contains(&ahead)
}

#[cfg(test)]
#[path = "risk_tests.rs"]
mod risk_tests;
