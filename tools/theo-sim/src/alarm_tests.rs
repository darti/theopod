use speculoos::prelude::*;
use theo_alarm::{Periodicity, WAKE_PLAYLIST_MAX, Weekday};

use super::*;

/// Monday 2026-12-07.
const MONDAY: i64 = 20_794;

#[test]
fn seed_with_library_rings_weekdays_at_seven_and_seven_thirty() {
    let alarm = Alarm::seed(true);
    let schedule = alarm.clock().schedule();
    assert_that!(schedule.enabled).is_true();
    assert_that!(schedule.periodicity).is_equal_to(Periodicity::EveryWeek);
    for day in Weekday::ALL {
        let weekday = day.index() < 5;
        let (a, b) = (schedule.week_a.day(day), schedule.week_b.day(day));
        assert_that!(a.enabled).is_equal_to(weekday);
        assert_that!(b.enabled).is_equal_to(weekday);
        if weekday {
            assert_that!(a.time.minute()).is_equal_to(7 * 60);
            assert_that!(b.time.minute()).is_equal_to(7 * 60 + 30);
        }
    }
    assert_that!(alarm.playlist()).is_equal_to(&SEED_PLAYLIST[..]);
}

#[test]
fn seed_without_library_has_empty_playlist() {
    assert_that!(Alarm::seed(false).playlist().is_empty()).is_true();
}

#[test]
fn start_is_monday_afternoon() {
    assert_that!(START.weekday()).is_equal_to(Weekday::Monday);
    assert_that!(START.minute_of_day()).is_equal_to(16 * 60);
}

#[test]
fn seed_next_is_tomorrow_seven_from_start() {
    let next = Alarm::seed(true).clock().next(START);
    assert_that!(next).is_equal_to(Some(LocalTime::at(MONDAY + 1, 7 * 60)));
}

#[test]
fn add_ignores_duplicates_and_full_playlist() {
    let mut alarm = Alarm::seed(false);
    alarm.add(1);
    alarm.add(1);
    assert_that!(alarm.playlist()).is_equal_to(&[1][..]);
    for id in 2..=60 {
        alarm.add(id);
    }
    let full: Vec<u32> = (1..=50).collect();
    assert_that!(alarm.playlist().len()).is_equal_to(WAKE_PLAYLIST_MAX);
    assert_that!(alarm.playlist()).is_equal_to(&full[..]);
}

#[test]
fn add_reaches_the_limit_exactly() {
    let mut alarm = Alarm::seed(false);
    for id in 1..50 {
        alarm.add(id);
    }
    alarm.add(50);
    assert_that!(alarm.playlist().last()).is_equal_to(Some(&50));
    alarm.add(1);
    assert_that!(alarm.playlist().len()).is_equal_to(WAKE_PLAYLIST_MAX);
}

#[test]
fn remove_drops_only_that_id() {
    let mut alarm = Alarm::seed(false);
    for id in [1, 2, 3] {
        alarm.add(id);
    }
    alarm.remove(2);
    alarm.remove(9);
    assert_that!(alarm.playlist()).is_equal_to(&[1, 3][..]);
}

#[test]
fn move_to_clamps_the_index() {
    let mut alarm = Alarm::seed(false);
    for id in [1, 2, 3] {
        alarm.add(id);
    }
    alarm.move_to(1, 9);
    assert_that!(alarm.playlist()).is_equal_to(&[2, 3, 1][..]);
    alarm.move_to(3, 0);
    assert_that!(alarm.playlist()).is_equal_to(&[3, 2, 1][..]);
    alarm.move_to(2, 1);
    assert_that!(alarm.playlist()).is_equal_to(&[3, 2, 1][..]);
    alarm.move_to(7, 0);
    assert_that!(alarm.playlist()).is_equal_to(&[3, 2, 1][..]);
}
