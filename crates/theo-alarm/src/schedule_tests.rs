use speculoos::prelude::*;

use crate::schedule::{AlarmTime, Periodicity, SCHOOL_DAYS, Schedule, Week, WeekId};
use crate::time::{LocalTime, MINUTES_PER_DAY, Weekday};

/// Monday 2026-12-07, in days since 1970-01-01.
const MONDAY: i64 = 20_794;

fn hm(hour: u16, minute: u16) -> AlarmTime {
    AlarmTime::from_hm(hour, minute).unwrap_or(AlarmTime::MIDNIGHT)
}

fn week(days: &[(Weekday, u16, u16)]) -> Week {
    let mut week = Week::default();
    for &(day, hour, minute) in days {
        week.set_time(day, hm(hour, minute));
        week.toggle(day);
    }
    week
}

fn every_week(a: Week) -> Schedule {
    Schedule {
        enabled: true,
        week_a: a,
        week_b: Week::default(),
        periodicity: Periodicity::EveryWeek,
    }
}

fn at(day: i64, hour: u16, minute: u16) -> LocalTime {
    LocalTime::at(day, hour * 60 + minute)
}

#[test]
fn alarm_time_rejects_out_of_range() {
    assert_that!(AlarmTime::new(MINUTES_PER_DAY)).is_none();
    assert_that!(AlarmTime::from_hm(24, 0)).is_none();
    assert_that!(AlarmTime::from_hm(7, 60)).is_none();
    assert_that!(AlarmTime::from_hm(23, 59).map(AlarmTime::minute)).is_equal_to(Some(1439));
}

#[test]
fn week_default_is_all_off_at_seven() {
    let week = Week::default();
    for day in Weekday::ALL {
        assert_that!(week.day(day).enabled).is_false();
        assert_that!(week.day(day).time).is_equal_to(hm(7, 0));
    }
}

#[test]
fn next_alarm_same_day_later_is_today() {
    let s = every_week(week(&[(Weekday::Monday, 7, 0)]));
    assert_that!(s.next_alarm(at(MONDAY, 6, 0))).is_equal_to(Some(at(MONDAY, 7, 0)));
}

#[test]
fn next_alarm_exactly_now_is_now() {
    let s = every_week(week(&[(Weekday::Monday, 7, 0)]));
    assert_that!(s.next_alarm(at(MONDAY, 7, 0))).is_equal_to(Some(at(MONDAY, 7, 0)));
}

#[test]
fn next_alarm_passed_today_is_next_week() {
    let s = every_week(week(&[(Weekday::Monday, 7, 0)]));
    let now = LocalTime::from_seconds(at(MONDAY, 7, 0).seconds() + 1);
    assert_that!(s.next_alarm(now)).is_equal_to(Some(at(MONDAY + 7, 7, 0)));
}

#[test]
fn next_alarm_skips_disabled_days() {
    let mut a = week(&[(Weekday::Monday, 7, 0), (Weekday::Thursday, 8, 15)]);
    a.set_time(Weekday::Tuesday, hm(6, 0));
    let s = every_week(a);
    assert_that!(s.next_alarm(at(MONDAY, 9, 0))).is_equal_to(Some(at(MONDAY + 3, 8, 15)));
}

#[test]
fn next_alarm_all_days_off_is_none() {
    let s = every_week(Week::default());
    assert_that!(s.next_alarm(at(MONDAY, 0, 0))).is_none();
}

#[test]
fn next_alarm_master_switch_off_is_none() {
    let mut s = every_week(week(&[(Weekday::Monday, 7, 0)]));
    s.enabled = false;
    assert_that!(s.next_alarm(at(MONDAY, 6, 0))).is_none();
}

#[test]
fn next_alarm_every_week_ignores_week_b() {
    let mut s = every_week(Week::default());
    s.week_b = week(&[(Weekday::Monday, 7, 0)]);
    assert_that!(s.next_alarm(at(MONDAY, 6, 0))).is_none();
}

#[test]
fn next_alarm_alternates_week_a_and_week_b() {
    let now = at(MONDAY, 6, 0);
    let s = Schedule {
        enabled: true,
        week_a: week(&[(Weekday::Monday, 7, 0)]),
        week_b: week(&[(Weekday::Monday, 8, 0)]),
        periodicity: Periodicity::every_other_week(now, WeekId::A),
    };
    assert_that!(s.next_alarm(now)).is_equal_to(Some(at(MONDAY, 7, 0)));
    let after = at(MONDAY, 7, 1);
    assert_that!(s.next_alarm(after)).is_equal_to(Some(at(MONDAY + 7, 8, 0)));
    let next_b = at(MONDAY + 7, 8, 1);
    assert_that!(s.next_alarm(next_b)).is_equal_to(Some(at(MONDAY + 14, 7, 0)));
}

#[test]
fn next_alarm_reference_week_b_starts_with_week_b() {
    let now = at(MONDAY + 2, 12, 0);
    let s = Schedule {
        enabled: true,
        week_a: week(&[(Weekday::Friday, 7, 0)]),
        week_b: week(&[(Weekday::Friday, 9, 0)]),
        periodicity: Periodicity::every_other_week(now, WeekId::B),
    };
    assert_that!(s.week_of(now)).is_equal_to(WeekId::B);
    assert_that!(s.next_alarm(now)).is_equal_to(Some(at(MONDAY + 4, 9, 0)));
}

#[test]
fn next_alarm_only_one_day_in_week_a_is_two_weeks_away() {
    let now = at(MONDAY, 7, 1);
    let s = Schedule {
        enabled: true,
        week_a: week(&[(Weekday::Monday, 7, 0)]),
        week_b: Week::default(),
        periodicity: Periodicity::every_other_week(now, WeekId::A),
    };
    assert_that!(s.next_alarm(now)).is_equal_to(Some(at(MONDAY + 14, 7, 0)));
}

#[test]
fn next_alarm_empty_week_a_uses_week_b_only() {
    let now = at(MONDAY, 6, 0);
    let s = Schedule {
        enabled: true,
        week_a: Week::default(),
        week_b: week(&[(Weekday::Sunday, 10, 0)]),
        periodicity: Periodicity::every_other_week(now, WeekId::A),
    };
    assert_that!(s.next_alarm(now)).is_equal_to(Some(at(MONDAY + 13, 10, 0)));
}

#[test]
fn week_of_alternates_before_reference_too() {
    let now = at(MONDAY, 0, 0);
    let s = Schedule {
        periodicity: Periodicity::every_other_week(now, WeekId::A),
        ..every_week(Week::default())
    };
    assert_that!(s.week_of(at(MONDAY - 7, 0, 0))).is_equal_to(WeekId::B);
    assert_that!(s.week_of(at(MONDAY - 14, 0, 0))).is_equal_to(WeekId::A);
    assert_that!(s.week_of(at(MONDAY - 1, 23, 59))).is_equal_to(WeekId::B);
}

#[test]
fn week_of_every_week_is_always_a() {
    let s = every_week(Week::default());
    assert_that!(s.week_of(at(MONDAY + 7, 0, 0))).is_equal_to(WeekId::A);
}

#[test]
fn toggle_flips_one_day_only() {
    let mut w = Week::default();
    w.toggle(Weekday::Wednesday);
    assert_that!(w.day(Weekday::Wednesday).enabled).is_true();
    assert_that!(w.day(Weekday::Tuesday).enabled).is_false();
    w.toggle(Weekday::Wednesday);
    assert_that!(w.day(Weekday::Wednesday).enabled).is_false();
}

#[test]
fn set_enabled_is_idempotent() {
    let mut week = Week::default();
    week.set_enabled(Weekday::Friday, true);
    week.set_enabled(Weekday::Friday, true);
    assert_that!(week.day(Weekday::Friday).enabled).is_true();
    week.set_enabled(Weekday::Friday, false);
    assert_that!(week.day(Weekday::Friday).enabled).is_false();
}

#[test]
fn next_alarm_sunday_night_wraps_to_monday() {
    let schedule = every_week(week(&[(Weekday::Monday, 0, 0)]));
    let sunday_late = at(MONDAY + 6, 23, 59).plus_seconds(59);
    assert_that!(schedule.next_alarm(sunday_late)).is_equal_to(Some(at(MONDAY + 7, 0, 0)));
}

#[test]
fn next_alarm_last_minute_of_the_day() {
    let schedule = every_week(week(&[(Weekday::Monday, 23, 59)]));
    let alarm = at(MONDAY, 23, 59);
    assert_that!(schedule.next_alarm(alarm)).is_equal_to(Some(alarm));
    assert_that!(schedule.next_alarm(alarm.plus_seconds(1))).is_equal_to(Some(at(
        MONDAY + 7,
        23,
        59,
    )));
}

#[test]
fn next_alarm_week_flip_at_monday_midnight() {
    // A rings on Sunday only, B on Monday only; this is an A week.
    let mut schedule = every_week(week(&[(Weekday::Sunday, 7, 0)]));
    schedule.week_b = week(&[(Weekday::Monday, 6, 0)]);
    schedule.periodicity = Periodicity::every_other_week(at(MONDAY, 0, 0), WeekId::A);
    let sunday_late = at(MONDAY + 6, 23, 59);
    assert_that!(schedule.next_alarm(sunday_late)).is_equal_to(Some(at(MONDAY + 7, 6, 0)));
}

#[test]
fn next_alarm_before_epoch() {
    // 1969-12-29 was a Monday (day -3).
    let schedule = every_week(week(&[(Weekday::Thursday, 8, 0)]));
    assert_that!(schedule.next_alarm(at(-3, 12, 0))).is_equal_to(Some(at(0, 8, 0)));
}

#[test]
fn next_alarm_reference_week_in_the_future() {
    let mut schedule = every_week(week(&[(Weekday::Monday, 7, 0)]));
    schedule.week_b = week(&[(Weekday::Tuesday, 7, 0)]);
    // Week A is three weeks ahead, so this week is a B week.
    schedule.periodicity = Periodicity::every_other_week(at(MONDAY + 21, 0, 0), WeekId::A);
    assert_that!(schedule.next_alarm(at(MONDAY, 8, 0))).is_equal_to(Some(at(MONDAY + 1, 7, 0)));
}

#[test]
fn next_alarm_only_day_of_week_b_just_passed_is_two_weeks_away() {
    let mut schedule = every_week(Week::default());
    schedule.week_b = week(&[(Weekday::Monday, 7, 0)]);
    schedule.periodicity = Periodicity::every_other_week(at(MONDAY, 0, 0), WeekId::B);
    assert_that!(schedule.next_alarm(at(MONDAY, 7, 0).plus_seconds(1))).is_equal_to(Some(at(
        MONDAY + 14,
        7,
        0,
    )));
}

#[test]
fn next_alarm_both_weeks_empty_is_none() {
    let mut schedule = every_week(Week::default());
    schedule.periodicity = Periodicity::every_other_week(at(MONDAY, 0, 0), WeekId::A);
    assert_that!(schedule.next_alarm(at(MONDAY, 0, 0))).is_none();
}

#[test]
fn week_of_mid_week_reference_is_monday_based() {
    let mut schedule = every_week(Week::default());
    schedule.periodicity = Periodicity::every_other_week(at(MONDAY + 2, 12, 0), WeekId::B);
    assert_that!(schedule.week_of(at(MONDAY, 0, 0))).is_equal_to(WeekId::B);
    assert_that!(schedule.week_of(at(MONDAY + 6, 23, 59))).is_equal_to(WeekId::B);
    assert_that!(schedule.week_of(at(MONDAY + 7, 0, 0))).is_equal_to(WeekId::A);
}

#[test]
fn copy_to_school_days_copies_time_and_state_to_monday_friday() {
    let mut w = week(&[(Weekday::Saturday, 9, 0), (Weekday::Tuesday, 7, 5)]);
    w.set_enabled(Weekday::Saturday, false);
    let before = w;
    w.copy_to_school_days(Weekday::Tuesday);
    let tuesday = w.day(Weekday::Tuesday);
    for day in &Weekday::ALL[..SCHOOL_DAYS] {
        assert_that!(w.day(*day)).is_equal_to(tuesday);
    }
    for day in &Weekday::ALL[SCHOOL_DAYS..] {
        assert_that!(w.day(*day)).is_equal_to(before.day(*day));
    }
}

#[test]
fn copy_to_school_days_from_a_disabled_weekend_day_disables_them() {
    let mut w = week(&[(Weekday::Monday, 6, 30), (Weekday::Friday, 6, 45)]);
    w.set_time(Weekday::Saturday, hm(9, 0));
    assert_that!(w.day(Weekday::Saturday).enabled).is_false();
    assert_that!(w.day(Weekday::Monday).enabled).is_true();
    w.copy_to_school_days(Weekday::Saturday);
    for day in &Weekday::ALL[..SCHOOL_DAYS] {
        assert_that!(w.day(*day).enabled).is_false();
        assert_that!(w.day(*day).time).is_equal_to(hm(9, 0));
    }
}
