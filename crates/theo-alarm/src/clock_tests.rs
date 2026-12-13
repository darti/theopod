use speculoos::prelude::*;

use super::*;
use crate::schedule::{AlarmTime, Periodicity, Schedule, Week, WeekId};
use crate::time::Weekday;
use crate::wake::RAMP_START_PERCENT;

/// Monday 2026-12-07.
const MONDAY: i64 = 20_794;
const SEVEN: LocalTime = LocalTime::at(MONDAY + 1, 7 * 60);

fn at(day: i64, hour: u16, minute: u16) -> LocalTime {
    LocalTime::at(day, hour * 60 + minute)
}

/// Weekdays at 07:00, every week, handled up to Monday 16:00.
fn clock() -> AlarmClock {
    let mut schedule = Schedule {
        enabled: true,
        ..Schedule::default()
    };
    for day in Weekday::ALL.iter().take(5) {
        schedule.week_a.set_enabled(*day, true);
    }
    AlarmClock::new(schedule, Some(at(MONDAY, 16, 0)))
}

#[test]
fn clock_next_is_the_next_scheduled_alarm() {
    assert_that!(clock().next(at(MONDAY, 16, 0))).is_equal_to(Some(SEVEN));
}

#[test]
fn clock_due_only_from_the_alarm_on() {
    let clock = clock();
    assert_that!(clock.due(SEVEN.plus_seconds(-1))).is_none();
    assert_that!(clock.due(SEVEN)).is_equal_to(Some(Due::Scheduled { at: SEVEN }));
}

// Regression (t-232): a check one second (or minutes) late lost the alarm.
#[test]
fn clock_due_late_within_grace_still_rings() {
    let clock = clock();
    assert_that!(clock.due(SEVEN.plus_seconds(1))).is_equal_to(Some(Due::Scheduled { at: SEVEN }));
    assert_that!(clock.due(SEVEN.plus_seconds(LATE_GRACE_SECONDS)))
        .is_equal_to(Some(Due::Scheduled { at: SEVEN }));
}

#[test]
fn clock_due_later_than_grace_is_missed() {
    assert_that!(clock().due(SEVEN.plus_seconds(LATE_GRACE_SECONDS + 1))).is_none();
}

#[test]
fn clock_ring_handles_the_alarm_once() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    clock.stop(SEVEN.plus_seconds(1));
    assert_that!(clock.due(SEVEN.plus_seconds(2))).is_none();
    assert_that!(clock.next(SEVEN.plus_seconds(2))).is_equal_to(Some(at(MONDAY + 2, 7, 0)));
}

#[test]
fn clock_ring_records_the_episode() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Episode(7));
    assert_that!(clock.last()).is_equal_to(Some(7));
    clock.stop(SEVEN);
    clock.ring(SEVEN, WakeChoice::Tone);
    assert_that!(clock.last()).is_equal_to(Some(7));
}

#[test]
fn clock_manual_ring_keeps_the_next_alarm() {
    let mut clock = clock();
    let now = at(MONDAY, 16, 0);
    clock.ring(now, WakeChoice::Tone);
    clock.stop(now);
    assert_that!(clock.next(now)).is_equal_to(Some(SEVEN));
}

#[test]
fn clock_snooze_rings_the_same_choice_five_minutes_later() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Episode(7));
    clock.snooze(SEVEN);
    let until = SEVEN.plus_seconds(SNOOZE_SECONDS);
    assert_that!(clock.state()).is_equal_to(Ring::Snoozed {
        until,
        choice: WakeChoice::Episode(7),
    });
    assert_that!(clock.next(SEVEN)).is_equal_to(Some(until));
    assert_that!(clock.due(until.plus_seconds(-1))).is_none();
    assert_that!(clock.due(until)).is_equal_to(Some(Due::Snooze {
        choice: WakeChoice::Episode(7),
    }));
}

#[test]
fn clock_snooze_ignored_unless_ringing() {
    let mut clock = clock();
    clock.snooze(SEVEN);
    assert_that!(clock.state()).is_equal_to(Ring::Idle);
}

#[test]
fn clock_alarm_inside_a_snooze_is_absorbed() {
    let mut clock = clock();
    // Manual ring at 06:58, snoozed to 07:03, over the 07:00 alarm.
    let start = SEVEN.plus_seconds(-120);
    clock.ring(start, WakeChoice::Tone);
    clock.snooze(start);
    let until = start.plus_seconds(SNOOZE_SECONDS);
    clock.ring(until, WakeChoice::Tone);
    clock.stop(until);
    assert_that!(clock.due(until.plus_seconds(1))).is_none();
}

#[test]
fn clock_alarm_inside_a_ring_is_absorbed() {
    let mut clock = clock();
    let start = SEVEN.plus_seconds(-60);
    clock.ring(start, WakeChoice::Tone);
    assert_that!(clock.due(SEVEN)).is_none();
    clock.stop(SEVEN.plus_seconds(60));
    assert_that!(clock.due(SEVEN.plus_seconds(61))).is_none();
}

#[test]
fn clock_stop_ends_a_snooze() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    clock.snooze(SEVEN);
    clock.stop(SEVEN);
    assert_that!(clock.state()).is_equal_to(Ring::Idle);
    assert_that!(clock.next(SEVEN)).is_equal_to(Some(at(MONDAY + 2, 7, 0)));
}

#[test]
fn clock_toggle_off_ends_ring_and_next() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    clock.toggle(SEVEN);
    assert_that!(clock.state()).is_equal_to(Ring::Idle);
    assert_that!(clock.next(SEVEN)).is_none();
    clock.toggle(SEVEN);
    assert_that!(clock.next(SEVEN)).is_some();
}

#[test]
fn clock_toggle_on_does_not_ring_a_past_alarm() {
    let mut clock = clock();
    clock.toggle(at(MONDAY, 16, 0));
    clock.toggle(SEVEN.plus_seconds(60));
    assert_that!(clock.due(SEVEN.plus_seconds(61))).is_none();
}

#[test]
fn clock_edit_does_not_ring_a_past_alarm() {
    let mut clock = clock();
    let now = SEVEN.plus_seconds(-30 * 60);
    let past = AlarmTime::from_hm(6, 25).unwrap_or(AlarmTime::MIDNIGHT);
    clock.set_day_time(WeekId::A, Weekday::Tuesday, past, now);
    assert_that!(clock.due(now)).is_none();
}

#[test]
fn clock_edit_to_a_later_time_rings_again_the_same_day() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    clock.stop(SEVEN);
    let later = AlarmTime::from_hm(7, 5).unwrap_or(AlarmTime::MIDNIGHT);
    clock.set_day_time(WeekId::A, Weekday::Tuesday, later, SEVEN.plus_seconds(60));
    assert_that!(clock.next(SEVEN.plus_seconds(60))).is_equal_to(Some(SEVEN.plus_seconds(300)));
}

#[test]
fn clock_toggle_day_and_periodicity_edit_the_schedule() {
    let mut clock = clock();
    let now = at(MONDAY, 16, 0);
    clock.toggle_day(WeekId::A, Weekday::Tuesday, now);
    assert_that!(clock.next(now)).is_equal_to(Some(at(MONDAY + 2, 7, 0)));
    clock.set_periodicity(Periodicity::every_other_week(now, WeekId::B), now);
    assert_that!(clock.schedule().week_of(now)).is_equal_to(WeekId::B);
    // Week B is empty, so the next alarm is the next A week's Monday.
    assert_that!(clock.next(now)).is_equal_to(Some(at(MONDAY + 7, 7, 0)));
}

// Regression (t-232): a clock set back hid every alarm up to the old time.
#[test]
fn clock_set_back_ignores_a_future_handled_mark() {
    let mut clock = clock();
    clock.ring(at(MONDAY + 3, 7, 0), WakeChoice::Tone);
    clock.stop(at(MONDAY + 3, 7, 0));
    assert_that!(clock.next(at(MONDAY, 16, 0))).is_equal_to(Some(SEVEN));
}

#[test]
fn clock_without_handled_mark_rings_within_grace() {
    let clock = AlarmClock::new(*clock().schedule(), None);
    assert_that!(clock.due(SEVEN.plus_seconds(5))).is_equal_to(Some(Due::Scheduled { at: SEVEN }));
}

#[test]
fn clock_handled_reports_the_mark_to_persist() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    assert_that!(clock.handled()).is_equal_to(Some(SEVEN));
}

#[test]
fn clock_ring_volume_ramps_from_the_ring_start() {
    let mut clock = clock();
    assert_that!(clock.ring_volume(SEVEN, 100)).is_none();
    clock.ring(SEVEN, WakeChoice::Tone);
    assert_that!(clock.ring_volume(SEVEN, 100)).is_equal_to(Some(RAMP_START_PERCENT));
    assert_that!(clock.ring_volume(SEVEN.plus_seconds(15), 100)).is_equal_to(Some(55));
    assert_that!(clock.ring_volume(SEVEN.plus_seconds(600), 100)).is_equal_to(Some(100));
}

// Regression (t-232): a negative elapsed time jumped to full volume.
#[test]
fn clock_ring_volume_before_the_ring_start_is_the_start_volume() {
    let mut clock = clock();
    clock.ring(SEVEN, WakeChoice::Tone);
    assert_that!(clock.ring_volume(SEVEN.plus_seconds(-5), 100))
        .is_equal_to(Some(RAMP_START_PERCENT));
}

#[test]
fn clock_copy_to_school_days_edits_one_week_only() {
    let mut clock = clock();
    let now = at(MONDAY, 16, 0);
    let later = AlarmTime::from_hm(8, 0).unwrap_or(AlarmTime::MIDNIGHT);
    let week_b = clock.schedule().week_b;
    clock.set_day_time(WeekId::A, Weekday::Tuesday, later, now);
    clock.copy_to_school_days(WeekId::A, Weekday::Tuesday, now);
    let friday = clock.schedule().week_a.day(Weekday::Friday);
    assert_that!(friday.time).is_equal_to(later);
    assert_that!(friday.enabled).is_true();
    assert_that!(clock.schedule().week_b).is_equal_to(week_b);
}

/// Saturday at 15:00 only, every week, no handled mark.
fn saturday_clock() -> AlarmClock {
    let mut week = Week::default();
    week.set_time(
        Weekday::Saturday,
        AlarmTime::from_hm(15, 0).unwrap_or(AlarmTime::MIDNIGHT),
    );
    week.set_enabled(Weekday::Saturday, true);
    let schedule = Schedule {
        enabled: true,
        week_a: week,
        ..Schedule::default()
    };
    AlarmClock::new(schedule, None)
}

// Regression (t-339): a copy must not ring a time already past today.
#[test]
fn clock_copy_to_school_days_does_not_ring_a_past_alarm() {
    let mut clock = saturday_clock();
    let now = at(MONDAY, 15, 5);
    let mut copied = *clock.schedule();
    copied.week_a.copy_to_school_days(Weekday::Saturday);
    let uncopied = AlarmClock::new(copied, None);
    clock.copy_to_school_days(WeekId::A, Weekday::Saturday, now);
    // Without the handled mark, Monday 15:00 rings within the grace.
    assert_that!(uncopied.due(now)).is_some();
    assert_that!(clock.due(now)).is_none();
}

#[test]
fn clock_copy_to_school_days_still_rings_later_today() {
    let mut clock = saturday_clock();
    clock.copy_to_school_days(WeekId::A, Weekday::Saturday, at(MONDAY, 14, 0));
    assert_that!(clock.due(at(MONDAY, 15, 0))).is_some();
}
