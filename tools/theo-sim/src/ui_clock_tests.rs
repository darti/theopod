//! The wall clock in the status bar (t-351, docs/design/README.md §2):
//! "7h05" once synced, "--h--" in corail before. The status bar's text has
//! no accessible label in the testing backend, so the text is checked
//! through `Format.status-clock`, which `ui/main.slint` binds to it.

use std::time::Duration;

use super::*;
use crate::{AlarmPeriodicity, AlarmWeek, AlarmWeeks, DayName, Format, WeekDates};

impl Ui {
    /// The status bar's clock text for these `Pod` clock members.
    fn status_clock(&self, synced: bool, minute: i32) -> String {
        self.window
            .global::<Format>()
            .invoke_status_clock(synced, minute)
            .to_string()
    }
}

#[test]
fn ui_status_clock_shows_the_synced_time() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, 7 * 60 + 5)).is_equal_to("7h05".to_owned());
    assert_that!(ui.status_clock(true, 0)).is_equal_to("0h00".to_owned());
    assert_that!(ui.status_clock(true, 23 * 60 + 59)).is_equal_to("23h59".to_owned());
}

#[test]
fn ui_status_clock_is_unknown_until_synced() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(false, -1)).is_equal_to("--h--".to_owned());
    assert_that!(ui.status_clock(false, 7 * 60)).is_equal_to("--h--".to_owned());
}

#[test]
fn ui_status_clock_is_empty_without_a_time() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, -1)).is_equal_to(String::new());
}

#[test]
fn ui_status_clock_is_empty_out_of_range() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, 24 * 60)).is_equal_to(String::new());
    assert_that!(ui.status_clock(true, -2)).is_equal_to(String::new());
}

#[test]
fn ui_clock_backend_time_reaches_pod() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::Normal);
    // Monday 16:00 (`alarm::START`, day 20 794) + 61 s.
    backend.tick(Duration::from_secs(61));
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();

    assert_that!(pod.get_clock_synced()).is_true();
    assert_that!(pod.get_clock_day()).is_equal_to(20_794);
    assert_that!(pod.get_clock_minute()).is_equal_to(16 * 60 + 1);
}

#[test]
fn ui_clock_backend_unsynced_is_unknown_until_online() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::NoWifi);
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();
    let unsynced = (pod.get_clock_day(), pod.get_clock_minute());
    backend.set_wifi(true);
    backend.tick(Duration::from_secs(3));
    ui.push_backend(&backend);

    assert_that!(unsynced).is_equal_to((-1, -1));
    assert_that!(pod.get_clock_synced()).is_true();
    assert_that!((pod.get_clock_day(), pod.get_clock_minute())).is_equal_to((20_794, 16 * 60));
}

#[test]
fn ui_clock_backend_reset_drops_the_time() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::Normal);
    ui.push_backend(&backend);
    backend.set_scenario(theo_sim::Scenario::NoWifi);
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();

    assert_that!((pod.get_clock_day(), pod.get_clock_minute())).is_equal_to((-1, -1));
}

/// Monday 14 December 2026, days since 1970-01-01.
const MONDAY: i32 = 20_801;

impl Ui {
    /// The tile marked as today on the overview showing `week`, or -1.
    fn today_tile(&self, week: AlarmWeek) -> i32 {
        self.window.global::<AlarmWeeks>().invoke_today(week)
    }

    /// Sets the wall clock to `day` and the weeks to `periodicity`, current
    /// week `current`.
    fn set_today(&self, day: i32, periodicity: AlarmPeriodicity, current: AlarmWeek) {
        let pod = self.window.global::<Pod>();
        pod.set_clock_day(day);
        pod.set_alarm_periodicity(periodicity);
        pod.set_alarm_current_week(current);
    }
}

#[test]
fn ui_weekday_counts_from_monday() {
    let ui = Ui::new(vec![], &[]);
    let format = ui.window.global::<Format>();

    // 1970-01-01 was a Thursday.
    assert_that!(format.invoke_weekday(0)).is_equal_to(3);
    assert_that!(format.invoke_weekday(MONDAY)).is_equal_to(0);
    assert_that!(format.invoke_weekday(MONDAY + 6)).is_equal_to(6);
    assert_that!(format.invoke_weekday(MONDAY + 7)).is_equal_to(0);
}

#[test]
fn ui_today_tile_is_the_weekday_of_the_clock() {
    let ui = Ui::new(vec![], &[]);
    ui.set_today(MONDAY + 1, AlarmPeriodicity::EveryWeek, AlarmWeek::A);

    assert_that!(ui.today_tile(AlarmWeek::A)).is_equal_to(1);
}

#[test]
fn ui_today_tile_is_none_without_a_clock() {
    let ui = Ui::new(vec![], &[]);
    ui.set_today(-1, AlarmPeriodicity::EveryWeek, AlarmWeek::A);

    assert_that!(ui.today_tile(AlarmWeek::A)).is_equal_to(-1);
}

#[test]
fn ui_today_tile_is_only_on_the_current_week() {
    let ui = Ui::new(vec![], &[]);
    ui.set_today(MONDAY + 4, AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B);

    assert_that!(ui.today_tile(AlarmWeek::B)).is_equal_to(4);
    assert_that!(ui.today_tile(AlarmWeek::A)).is_equal_to(-1);
}

#[test]
fn ui_today_tile_is_on_week_a_every_week() {
    let ui = Ui::new(vec![], &[]);
    ui.set_today(MONDAY + 2, AlarmPeriodicity::EveryWeek, AlarmWeek::B);

    assert_that!(ui.today_tile(AlarmWeek::A)).is_equal_to(2);
}

#[test]
fn ui_date_names_weekday_day_and_month() {
    let ui = Ui::new(vec![], &[]);
    let names = ui.window.global::<DayName>();
    let cases = [
        (0, "jeudi 1er janvier"),
        (MONDAY, "lundi 14 décembre"),
        (MONDAY + 1, "mardi 15 décembre"),
        (MONDAY + 17, "jeudi 31 décembre"),
        (MONDAY + 18, "vendredi 1er janvier"),
        (MONDAY - 14, "lundi 30 novembre"),
        (MONDAY - 13, "mardi 1er décembre"),
        // Leap days: 2024 (every 4 years), 2000 (every 400), none in 2100.
        (19_782, "jeudi 29 février"),
        (11_017, "mercredi 1er mars"),
        (47_540, "dimanche 28 février"),
        (47_541, "lundi 1er mars"),
    ];

    for (day, expected) in cases {
        assert_that!(names.invoke_date(day).as_str())
            .named(&day.to_string())
            .is_equal_to(expected);
    }
}

#[test]
fn ui_date_is_empty_without_a_day() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.window.global::<DayName>().invoke_date(-1).as_str()).is_equal_to("");
}

impl Ui {
    /// The preview's name for the week `offset` weeks from this one.
    fn week_label(&self, offset: i32, wide: bool) -> String {
        self.window
            .global::<WeekDates>()
            .invoke_label(offset, wide)
            .into()
    }
}

#[test]
fn ui_week_label_spans_monday_to_sunday() {
    let ui = Ui::new(vec![], &[]);
    // Wednesday 16 December 2026: the week of 14-20 December.
    ui.window.global::<Pod>().set_clock_day(MONDAY + 2);
    let labels: Vec<String> = (0..4).map(|offset| ui.week_label(offset, false)).collect();

    assert_that!(labels).is_equal_to(
        ["14–20 déc", "21–27 déc", "28 déc–3 jan", "4–10 jan"]
            .map(str::to_owned)
            .to_vec(),
    );
}

#[test]
fn ui_week_label_wide_is_mondays_day() {
    let ui = Ui::new(vec![], &[]);
    // Sunday 20 December: still the week of Monday 14.
    ui.window.global::<Pod>().set_clock_day(MONDAY + 6);
    let labels: Vec<String> = (0..4).map(|offset| ui.week_label(offset, true)).collect();

    assert_that!(labels).is_equal_to(["14", "21", "28", "4"].map(str::to_owned).to_vec());
}

#[test]
fn ui_month_short_names_every_month() {
    let ui = Ui::new(vec![], &[]);
    let names = ui.window.global::<DayName>();
    let months: Vec<String> = (1..=12)
        .map(|month| names.invoke_month_short(month).into())
        .collect();

    assert_that!(months).is_equal_to(
        [
            "jan", "fév", "mar", "avr", "mai", "juin", "juil", "août", "sept", "oct", "nov", "déc",
        ]
        .map(str::to_owned)
        .to_vec(),
    );
}

#[test]
fn ui_week_label_without_a_clock_counts_from_this_week() {
    let ui = Ui::new(vec![], &[]);
    ui.window.global::<Pod>().set_clock_day(-1);

    assert_that!(ui.week_label(0, false).as_str()).is_equal_to("Cette sem.");
    assert_that!(ui.week_label(2, false).as_str()).is_equal_to("+2 sem.");
    assert_that!(ui.week_label(0, true).as_str()).is_equal_to("S");
    assert_that!(ui.week_label(3, true).as_str()).is_equal_to("S+3");
}

#[test]
fn ui_this_week_question_carries_its_dates() {
    let ui = Ui::new(vec![], &[]);
    let dates = ui.window.global::<WeekDates>();
    ui.window.global::<Pod>().set_clock_day(MONDAY);
    assert_that!(dates.invoke_question().as_str()).is_equal_to("Cette semaine (14–20 déc) est :");

    ui.window.global::<Pod>().set_clock_day(-1);
    assert_that!(dates.invoke_question().as_str()).is_equal_to("Cette semaine est :");
}
