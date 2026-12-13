use speculoos::prelude::*;

use crate::risk::{RISK_BATTERY_PERCENT, RISK_WINDOW_SECONDS, low_battery_risk};
use crate::time::LocalTime;

const NOW: LocalTime = LocalTime::from_seconds(1_000_000);

fn in_seconds(seconds: i64) -> Option<LocalTime> {
    Some(NOW.plus_seconds(seconds))
}

#[test]
fn low_battery_risk_near_ring_on_low_battery_is_true() {
    assert_that!(low_battery_risk(NOW, in_seconds(3_600), 9, false)).is_true();
}

#[test]
fn low_battery_risk_without_next_ring_is_false() {
    assert_that!(low_battery_risk(NOW, None, 9, false)).is_false();
}

#[test]
fn low_battery_risk_while_charging_is_false() {
    assert_that!(low_battery_risk(NOW, in_seconds(3_600), 9, true)).is_false();
}

#[test]
fn low_battery_risk_at_the_threshold_is_false() {
    assert_that!(low_battery_risk(
        NOW,
        in_seconds(3_600),
        RISK_BATTERY_PERCENT,
        false
    ))
    .is_false();
    assert_that!(low_battery_risk(
        NOW,
        in_seconds(3_600),
        RISK_BATTERY_PERCENT - 1,
        false
    ))
    .is_true();
}

#[test]
fn low_battery_risk_window_end_is_inclusive() {
    assert_that!(low_battery_risk(
        NOW,
        in_seconds(RISK_WINDOW_SECONDS),
        9,
        false
    ))
    .is_true();
    assert_that!(low_battery_risk(
        NOW,
        in_seconds(RISK_WINDOW_SECONDS + 1),
        9,
        false
    ))
    .is_false();
}

#[test]
fn low_battery_risk_ring_now_is_true_and_past_is_false() {
    assert_that!(low_battery_risk(NOW, in_seconds(0), 9, false)).is_true();
    assert_that!(low_battery_risk(NOW, in_seconds(-1), 9, false)).is_false();
}

#[test]
fn low_battery_risk_extreme_times_do_not_overflow() {
    let far = Some(LocalTime::from_seconds(i64::MAX));
    assert_that!(low_battery_risk(
        LocalTime::from_seconds(i64::MIN),
        far,
        9,
        false
    ))
    .is_false();
}

#[test]
fn low_battery_risk_on_an_empty_battery_is_true() {
    assert_that!(low_battery_risk(NOW, in_seconds(3_600), 0, false)).is_true();
}
