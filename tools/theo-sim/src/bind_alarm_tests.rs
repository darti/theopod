use speculoos::prelude::*;
use theo_alarm::{LocalTime, Weekday};
use theo_sim::alarm::START;

use super::*;
use crate::DownloadState;

fn backend() -> fake::Backend {
    fake::Backend::new(fake::Scenario::Normal)
}

#[test]
fn day_rows_has_seven_rows_monday_first() {
    let b = backend();
    let rows = day_rows(&b.alarm().clock().schedule().week_a);
    assert_that!(rows.len()).is_equal_to(7);
    assert_that!(rows[0]).is_equal_to(AlarmDay {
        enabled: true,
        minute: 420,
    });
    assert_that!(rows[6].enabled).is_false();
}

#[test]
fn next_fields_maps_day_and_minute() {
    let tuesday = LocalTime::at(START.day() + 1, 450);
    assert_that!(next_fields(Some(tuesday))).is_equal_to((1, 450));
    assert_that!(next_fields(None)).is_equal_to((-1, -1));
}

#[test]
fn wake_rows_mark_next_and_download() {
    let rows = wake_rows(&backend());
    let ids: Vec<i32> = rows.iter().map(|r| r.id).collect();
    assert_that!(ids).is_equal_to(vec![102, 201, 401, 103]);
    assert_that!(rows[0].next).is_true();
    assert_that!(rows.iter().filter(|r| r.next).count()).is_equal_to(1);
    assert_that!(rows[3].download).is_equal_to(DownloadState::Downloading);
}

#[test]
fn wake_rows_carry_the_show_and_download_progress() {
    let rows = wake_rows(&backend());
    let shows: Vec<String> = rows.iter().map(|r| r.show_title.to_string()).collect();
    assert_that!(shows).is_equal_to(
        [
            "Le Rendez-vous Tech",
            "Histoires de Science",
            "Le Journal du Soir",
            "Le Rendez-vous Tech",
        ]
        .map(String::from)
        .to_vec(),
    );
    assert_that!((rows[0].download, rows[0].download_percent))
        .is_equal_to((DownloadState::Downloaded, 100));
    assert_that!((rows[3].download, rows[3].download_percent))
        .is_equal_to((DownloadState::Downloading, 10));
}

#[test]
fn apply_set_day_time_and_toggle_day() {
    let mut b = backend();
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::B, 5, 545));
    apply(&mut b, AlarmIntent::ToggleDay(AlarmWeek::B, 5));
    let day = b.alarm().clock().schedule().week_b.day(Weekday::Saturday);
    assert_that!(day.enabled).is_true();
    assert_that!(day.time.minute()).is_equal_to(545);
}

#[test]
fn apply_ignores_invalid_day_and_minute() {
    let mut b = backend();
    let before = *b.alarm().clock().schedule();
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::A, 7, 60));
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::A, 0, 1440));
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::A, -1, 60));
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::A, 0, -1));
    apply(&mut b, AlarmIntent::ToggleDay(AlarmWeek::A, 9));
    apply(&mut b, AlarmIntent::ToggleDay(AlarmWeek::A, -1));
    assert_that!(*b.alarm().clock().schedule()).is_equal_to(before);
}

#[test]
fn apply_accepts_the_last_minute_of_sunday() {
    let mut b = backend();
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::A, 6, 1439));
    let day = b.alarm().clock().schedule().week_a.day(Weekday::Sunday);
    assert_that!(day.time.minute()).is_equal_to(1439);
}

#[test]
fn apply_ignores_negative_wake_ids() {
    let mut b = backend();
    let before = b.alarm().playlist().to_vec();
    apply(&mut b, AlarmIntent::WakeRemove(-1));
    apply(&mut b, AlarmIntent::WakeMove(-1, 0));
    apply(&mut b, AlarmIntent::WakeAdd(-1));
    assert_that!(b.alarm().playlist()).is_equal_to(&before[..]);
}

#[test]
fn apply_set_periodicity_makes_today_the_given_week() {
    let mut b = backend();
    apply(
        &mut b,
        AlarmIntent::SetPeriodicity(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B),
    );
    assert_that!(b.alarm().clock().schedule().week_of(b.now())).is_equal_to(WeekId::B);
    apply(
        &mut b,
        AlarmIntent::SetPeriodicity(AlarmPeriodicity::EveryWeek, AlarmWeek::B),
    );
    assert_that!(b.alarm().clock().schedule().periodicity).is_equal_to(Periodicity::EveryWeek);
}

#[test]
fn apply_ring_intents_drive_the_ring() {
    let mut b = backend();
    b.ring_now();
    apply(&mut b, AlarmIntent::Snooze);
    assert_that!(ring_state(b.alarm().clock().state())).is_equal_to(AlarmRing::Snoozed);
    apply(&mut b, AlarmIntent::Stop);
    assert_that!(ring_state(b.alarm().clock().state())).is_equal_to(AlarmRing::Idle);
    apply(&mut b, AlarmIntent::Toggle);
    assert_that!(b.alarm().clock().schedule().enabled).is_false();
}

#[test]
fn apply_wake_intents_edit_the_playlist() {
    let mut b = backend();
    apply(&mut b, AlarmIntent::WakeAdd(301));
    apply(&mut b, AlarmIntent::WakeAdd(-1));
    apply(&mut b, AlarmIntent::WakeRemove(201));
    apply(&mut b, AlarmIntent::WakeMove(301, -5));
    let ids: Vec<u32> = b.alarm().playlist().to_vec();
    assert_that!(ids).is_equal_to(vec![301, 102, 401, 103]);
}

#[test]
fn summary_shows_clock_week_and_next_alarm() {
    let mut b = backend();
    assert_that!(summary(&b)).is_equal_to("Mon 16:00:00 (week A) | alarm Tue 07:00".to_owned());
    b.ring_now();
    assert_that!(summary(&b).contains("RINGING")).is_true();
    b.alarm_toggle();
    assert_that!(summary(&b).ends_with("alarm off")).is_true();
}

#[test]
fn summary_without_the_time_says_the_alarm_waits() {
    let b = fake::Backend::new(fake::Scenario::NoWifi);
    assert_that!(summary(&b).ends_with("alarm waits for the time")).is_true();
}

#[test]
fn apply_copy_to_school_days_copies_one_week() {
    let mut b = backend();
    let week_a = b.alarm().clock().schedule().week_a;
    apply(&mut b, AlarmIntent::SetDayTime(AlarmWeek::B, 5, 545));
    if !b
        .alarm()
        .clock()
        .schedule()
        .week_b
        .day(Weekday::Saturday)
        .enabled
    {
        apply(&mut b, AlarmIntent::ToggleDay(AlarmWeek::B, 5));
    }
    apply(&mut b, AlarmIntent::CopyToSchoolDays(AlarmWeek::B, 5));
    let schedule = b.alarm().clock().schedule();
    for day in &Weekday::ALL[..5] {
        let alarm = schedule.week_b.day(*day);
        assert_that!(alarm.enabled).is_true();
        assert_that!(alarm.time.minute()).is_equal_to(545);
    }
    assert_that!(schedule.week_a).is_equal_to(week_a);
}

#[test]
fn apply_copy_to_school_days_ignores_an_invalid_day() {
    let mut b = backend();
    let before = *b.alarm().clock().schedule();
    apply(&mut b, AlarmIntent::CopyToSchoolDays(AlarmWeek::A, 7));
    apply(&mut b, AlarmIntent::CopyToSchoolDays(AlarmWeek::A, -1));
    assert_that!(*b.alarm().clock().schedule()).is_equal_to(before);
}
