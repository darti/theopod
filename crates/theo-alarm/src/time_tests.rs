use speculoos::prelude::*;

use crate::time::{LocalTime, MINUTES_PER_DAY, Weekday};

/// Monday 2026-12-07, in days since 1970-01-01.
const MONDAY: i64 = 20_794;

#[test]
fn weekday_epoch_is_thursday() {
    assert_that!(LocalTime::at(0, 0).weekday()).is_equal_to(Weekday::Thursday);
}

#[test]
fn weekday_known_monday_is_monday() {
    assert_that!(LocalTime::at(MONDAY, 0).weekday()).is_equal_to(Weekday::Monday);
    assert_that!(LocalTime::at(MONDAY + 6, 0).weekday()).is_equal_to(Weekday::Sunday);
}

#[test]
fn weekday_before_epoch_wraps() {
    // 1969-12-31 was a Wednesday.
    assert_that!(LocalTime::at(-1, 0).weekday()).is_equal_to(Weekday::Wednesday);
}

#[test]
fn week_changes_on_monday_only() {
    let sunday = LocalTime::at(MONDAY - 1, MINUTES_PER_DAY - 1);
    let monday = LocalTime::at(MONDAY, 0);
    assert_that!(monday.week()).is_equal_to(sunday.week() + 1);
    assert_that!(LocalTime::at(MONDAY + 6, 0).week()).is_equal_to(monday.week());
}

#[test]
fn at_splits_back_into_day_and_minute() {
    let t = LocalTime::at(MONDAY, 7 * 60 + 30);
    assert_that!(t.day()).is_equal_to(MONDAY);
    assert_that!(t.minute_of_day()).is_equal_to(450);
    assert_that!(t.seconds()).is_equal_to(MONDAY * 86_400 + 450 * 60);
}

#[test]
fn minute_of_day_ignores_seconds() {
    let t = LocalTime::from_seconds(LocalTime::at(MONDAY, 61).seconds() + 59);
    assert_that!(t.minute_of_day()).is_equal_to(61);
}

#[test]
fn plus_seconds_saturates() {
    let t = LocalTime::from_seconds(i64::MAX - 1);
    assert_that!(t.plus_seconds(10).seconds()).is_equal_to(i64::MAX);
}

#[test]
fn weekday_index_round_trips() {
    for (i, day) in Weekday::ALL.iter().enumerate() {
        assert_that!(day.index()).is_equal_to(i);
        assert_that!(Weekday::from_index(i)).is_equal_to(Some(*day));
    }
    assert_that!(Weekday::from_index(7)).is_none();
}

// Regression (t-232): `at` overflowed (debug panic) on extreme days.
#[test]
fn at_saturates_on_extreme_days() {
    assert_that!(LocalTime::at(i64::MAX, 0).seconds()).is_equal_to(i64::MAX);
    assert_that!(LocalTime::at(i64::MIN, 0).seconds()).is_equal_to(i64::MIN);
}

#[test]
fn at_minute_past_the_day_spills_into_the_next() {
    assert_that!(LocalTime::at(MONDAY, MINUTES_PER_DAY)).is_equal_to(LocalTime::at(MONDAY + 1, 0));
}

#[test]
fn minute_of_day_before_epoch_is_end_of_day() {
    let time = LocalTime::from_seconds(-1);
    assert_that!(time.minute_of_day()).is_equal_to(MINUTES_PER_DAY - 1);
    assert_that!(time.day()).is_equal_to(-1);
}
