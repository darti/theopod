//! Alarm screens of the firmware UI (t-333, t-334, t-335): the Réveil
//! overview, opened from the Accueil's tile (t-428), and the day editor and
//! Périodicité it opens.
//!
//! Like the other UI tests, these check what the UI asks of `Pod`: the
//! screen shown is read from the calls a tap or BOOT makes there.

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};

use super::*;
use crate::{AlarmDay, AlarmPeriodicity, AlarmWeek, AlarmWeeks};

/// 7h05, the weekday alarm.
const WEEKDAY: i32 = 7 * 60 + 5;
/// 9h00, the weekend time, kept while the weekend is off.
const WEEKEND: i32 = 9 * 60;

/// Monday to Friday at 7h05, the weekend off at 9h00.
fn week() -> ModelRc<AlarmDay> {
    let days = (0..7)
        .map(|day| AlarmDay {
            enabled: day < 5,
            minute: if day < 5 { WEEKDAY } else { WEEKEND },
        })
        .collect::<Vec<_>>();
    ModelRc::from(Rc::new(VecModel::from(days)))
}

impl Ui {
    /// The alarm on, every week, next ringing on `next_day` at 7h05.
    pub(super) fn alarm(&self, next_day: i32) {
        let pod = self.window.global::<Pod>();
        pod.set_alarm_enabled(true);
        pod.set_alarm_week_a(week());
        pod.set_alarm_week_b(week());
        pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
        pod.set_alarm_current_week(AlarmWeek::A);
        pod.set_alarm_next_day(next_day);
        pod.set_alarm_next_minute(WEEKDAY);
    }

    /// A tap on the day editor's OK.
    fn tap_ok(&self) {
        let ok = ElementHandle::find_by_element_type_name(&self.window, "OkButton")
            .next()
            .expect("no OK button");
        let at = ok.absolute_position();
        let size = ok.size();
        self.tap(at.x + size.width / 2.0, at.y + size.height / 2.0);
    }

    /// Advances the mock clock by `ms` in 10 ms steps, so a repeating timer
    /// fires each time it is due.
    fn hold(&self, ms: u64) {
        for _ in 0..ms / 10 {
            mock_elapsed_time(Duration::from_millis(10));
        }
    }

    /// Opens Réveil from the Accueil's tile (t-428).
    pub(super) fn open_alarm(&self) {
        self.go_home();
        self.tap_id("Home::alarm", 0);
    }

    /// The calls whose name starts with `alarm-`.
    fn alarm_calls(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|c| c.starts_with("alarm-"))
            .collect()
    }
}

pub(super) fn alarm_ui(size: PhysicalSize, next_day: i32) -> Ui {
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        size,
    );
    ui.alarm(next_day);
    ui
}

fn set(week: &str, day: i32, minute: i32) -> String {
    format!("alarm-set-day-time {week} {day} {minute}")
}

#[test]
fn ui_alarm_boot_opens_the_next_ringing_day_in_portrait() {
    boot_opens_the_next_ringing_day(PORTRAIT);
}

#[test]
fn ui_alarm_boot_opens_the_next_ringing_day_in_landscape() {
    boot_opens_the_next_ringing_day(LANDSCAPE);
}

fn boot_opens_the_next_ringing_day(size: PhysicalSize) {
    let ui = alarm_ui(size, 1);
    ui.open_alarm();
    ui.boot(); // The focused tile: Tuesday, the next ring.
    ui.tap_id("TimeColumn::plus", 0);

    assert_that!(ui.calls()).is_equal_to(vec![set("A", 1, WEEKDAY + 60)]);
}

#[test]
fn ui_alarm_boot_without_next_ring_opens_monday() {
    let ui = alarm_ui(PORTRAIT, -1);
    ui.open_alarm();
    ui.boot();
    ui.tap_id("TimeColumn::plus", 1);

    assert_that!(ui.calls()).is_equal_to(vec![set("A", 0, WEEKDAY + 5)]);
}

#[test]
fn ui_alarm_chip_opens_reveil_when_the_alarm_is_off() {
    let ui = alarm_ui(PORTRAIT, -1);
    ui.window.global::<Pod>().set_alarm_enabled(false);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::master", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle".to_owned()]);
}

#[test]
fn ui_alarm_tile_tap_opens_that_day() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tile", 5); // Saturday.
    ui.tap_id("AlarmDayEditor::day-switch", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle-day A 5".to_owned()]);
}

#[test]
fn ui_alarm_pwr_goes_back_one_level() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.boot(); // Day editor.
    ui.pwr(); // Overview.
    ui.boot(); // The day editor again: the overview kept its focus.
    ui.pwr();
    ui.pwr(); // The Accueil.
    ui.boot(); // Opens Podcasts.
    ui.boot(); // Opens the show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_alarm_ok_goes_back_to_the_overview() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.boot(); // Day editor.
    ui.boot(); // OK.
    ui.tap_id("AlarmOverview::master", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle".to_owned()]);
}

#[test]
fn ui_alarm_ok_tap_goes_back_to_the_overview() {
    let ui = alarm_ui(LANDSCAPE, 1);
    ui.open_alarm();
    ui.boot();
    ui.tap_ok();
    ui.tap_id("AlarmOverview::master", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle".to_owned()]);
}

#[test]
fn ui_alarm_minutes_wrap_without_changing_the_hour() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.boot();
    ui.tap_id("TimeColumn::minus", 1); // 7h05 → 7h00.
    ui.tap_id("TimeColumn::minus", 1); // 7h00 → 7h55.
    ui.tap_id("TimeColumn::plus", 1); // 7h55 → 7h00.

    assert_that!(ui.calls()).is_equal_to(vec![
        set("A", 1, 7 * 60),
        set("A", 1, 7 * 60 + 55),
        set("A", 1, 7 * 60),
    ]);
}

#[test]
fn ui_alarm_hours_wrap_around_midnight() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.boot();
    for _ in 0..8 {
        ui.tap_id("TimeColumn::minus", 0); // 7h05 → 23h05.
    }

    assert_that!(ui.calls().last().cloned()).is_equal_to(Some(set("A", 1, 23 * 60 + 5)));
    ui.tap_id("TimeColumn::plus", 0);
    assert_that!(ui.calls().last().cloned()).is_equal_to(Some(set("A", 1, 5)));
}

// Regression (t-334): fast repeats stepped from the lagging `Pod` value.
#[test]
fn ui_alarm_held_step_repeats_then_accelerates() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.boot();
    let (x, y) = ui.centre("TimeColumn::plus", 1);
    let position = LogicalPosition::new(x, y);
    let window = ui.window.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });

    // 4 steps a second for 1.5 s.
    ui.hold(1_500);
    assert_that!(ui.alarm_calls().len()).is_equal_to(6);

    // Then 12 a second.
    ui.hold(1_000);
    let held = ui.alarm_calls().len();
    assert_that!(held).is_greater_than_or_equal_to(6 + 11);
    assert_that!(held).is_less_than_or_equal_to(6 + 13);

    // A release after repeating adds no step.
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    assert_that!(ui.alarm_calls().len()).is_equal_to(held);
    // Each step went on from the last one, not from the stale `Pod` value.
    assert_that!(ui.alarm_calls().last().cloned()).is_equal_to(Some(set(
        "A",
        1,
        7 * 60 + (5 + 5 * held as i32) % 60,
    )));
}

#[test]
fn ui_alarm_disabled_day_ignores_the_steppers() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tile", 6); // Sunday, off.
    ui.tap_id("TimeColumn::plus", 0);
    ui.tap_id("TimeColumn::minus", 1);

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_alarm_week_b_tab_edits_week_b() {
    let ui = alarm_ui(PORTRAIT, 1);
    let pod = ui.window.global::<Pod>();
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tab-b", 0);
    ui.tap_id("AlarmOverview::tile", 0);
    ui.tap_id("TimeColumn::plus", 0);

    assert_that!(ui.calls()).is_equal_to(vec![set("B", 0, WEEKDAY + 60)]);
}

#[test]
fn ui_alarm_opens_on_the_current_week() {
    let ui = alarm_ui(PORTRAIT, 1);
    let pod = ui.window.global::<Pod>();
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    pod.set_alarm_current_week(AlarmWeek::B);
    ui.open_alarm();
    ui.boot();
    ui.tap_id("TimeColumn::plus", 0);

    assert_that!(ui.calls()).is_equal_to(vec![set("B", 1, WEEKDAY + 60)]);
}

#[test]
fn ui_alarm_every_week_has_no_week_tabs() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_alarm();

    assert_that!(ElementHandle::find_by_element_id(&ui.window, "AlarmOverview::tab-b").count())
        .is_equal_to(0);
}

#[test]
fn ui_alarm_landscape_picker_clears_the_ok_column() {
    let ui = alarm_ui(LANDSCAPE, 1);
    ui.open_alarm();
    ui.boot();
    let minutes = ui.element("TimeColumn::plus", 1);
    let right = minutes.absolute_position().x + minutes.size().width;
    let ok = ElementHandle::find_by_element_type_name(&ui.window, "OkButton")
        .next()
        .expect("no OK button");

    assert_that!(right).is_less_than_or_equal_to(ok.absolute_position().x);
}

// Périodicité (t-335).

impl Ui {
    /// The id `name` in the orientation of `size`: landscape ids end in `-wide`.
    fn oriented(size: PhysicalSize, component: &str, name: &str) -> String {
        let suffix = if size.width > size.height {
            "-wide"
        } else {
            ""
        };
        format!("{component}::{name}{suffix}")
    }

    /// Opens Périodicité from the Accueil, through Réveil.
    pub(super) fn open_period(&self, size: PhysicalSize) {
        self.open_alarm();
        self.tap_id(&Self::oriented(size, "AlarmOverview", "period-row"), 0);
    }

    /// A tap on Périodicité's option `name`.
    fn tap_option(&self, size: PhysicalSize, name: &str) {
        self.tap_id(&Self::oriented(size, "AlarmPeriod", name), 0);
    }

    /// How many of Périodicité's options `name` are instantiated.
    fn options(&self, size: PhysicalSize, name: &str) -> usize {
        ElementHandle::find_by_element_id(&self.window, &Self::oriented(size, "AlarmPeriod", name))
            .count()
    }

    /// Sets every other week in `Pod`, `current` being this week.
    fn set_every_other_week(&self, current: AlarmWeek) {
        let pod = self.window.global::<Pod>();
        pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
        pod.set_alarm_current_week(current);
    }

    /// The preview's 4 weeks, from this one.
    fn preview_weeks(&self) -> Vec<AlarmWeek> {
        let weeks = self.window.global::<AlarmWeeks>();
        (0..4).map(|offset| weeks.invoke_week_at(offset)).collect()
    }
}

/// The logged `alarm-set-periodicity` call.
fn set_call(periodicity: AlarmPeriodicity, current: AlarmWeek) -> String {
    format!("alarm-set-periodicity {periodicity:?} {current:?}")
}

#[test]
fn ui_alarm_period_taps_choose_in_portrait() {
    taps_choose(PORTRAIT);
}

#[test]
fn ui_alarm_period_taps_choose_in_landscape() {
    taps_choose(LANDSCAPE);
}

/// Each option, tapped, sets its periodicity; this week stays as it is
/// but for A and B.
fn taps_choose(size: PhysicalSize) {
    let ui = alarm_ui(size, 1);
    ui.set_every_other_week(AlarmWeek::B);
    ui.open_period(size);
    for option in ["every-week", "every-other-week", "week-a", "week-b"] {
        ui.tap_option(size, option);
    }

    assert_that!(ui.calls()).is_equal_to(vec![
        set_call(AlarmPeriodicity::EveryWeek, AlarmWeek::B),
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B),
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::A),
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B),
    ]);
}

#[test]
fn ui_alarm_period_boot_chooses_every_week_in_force() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_period(PORTRAIT);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![set_call(AlarmPeriodicity::EveryWeek, AlarmWeek::A)]);
}

#[test]
fn ui_alarm_period_boot_chooses_every_other_week_in_force() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.set_every_other_week(AlarmWeek::B);
    ui.open_period(PORTRAIT);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![set_call(
        AlarmPeriodicity::EveryOtherWeek,
        AlarmWeek::B,
    )]);
}

#[test]
fn ui_alarm_period_boot_follows_a_tap_in_portrait() {
    boot_follows_a_tap(PORTRAIT);
}

#[test]
fn ui_alarm_period_boot_follows_a_tap_in_landscape() {
    boot_follows_a_tap(LANDSCAPE);
}

/// The tap on B moves the focus: BOOT then sends B again, not the default.
fn boot_follows_a_tap(size: PhysicalSize) {
    let ui = alarm_ui(size, 1);
    ui.set_every_other_week(AlarmWeek::A);
    ui.open_period(size);
    ui.tap_option(size, "week-b");
    ui.boot();

    let b = set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B);
    assert_that!(ui.calls()).is_equal_to(vec![b.clone(), b]);
}

#[test]
fn ui_alarm_period_reopening_resets_the_focus() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.set_every_other_week(AlarmWeek::A);
    ui.open_period(PORTRAIT);
    ui.tap_option(PORTRAIT, "week-b");
    ui.pwr();
    ui.pwr();
    ui.open_period(PORTRAIT);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B),
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::A),
    ]);
}

#[test]
fn ui_alarm_period_boot_on_a_hidden_week_chooses_every_week() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.set_every_other_week(AlarmWeek::A);
    ui.open_period(PORTRAIT);
    ui.tap_option(PORTRAIT, "week-b");
    // Every week, set elsewhere: the week options disappear.
    ui.window
        .global::<Pod>()
        .set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        set_call(AlarmPeriodicity::EveryOtherWeek, AlarmWeek::B),
        set_call(AlarmPeriodicity::EveryWeek, AlarmWeek::A),
    ]);
}

#[test]
fn ui_alarm_period_week_choice_follows_the_periodicity_in_portrait() {
    week_choice_follows_the_periodicity(PORTRAIT);
}

#[test]
fn ui_alarm_period_week_choice_follows_the_periodicity_in_landscape() {
    week_choice_follows_the_periodicity(LANDSCAPE);
}

/// A and B show every other week only.
fn week_choice_follows_the_periodicity(size: PhysicalSize) {
    let ui = alarm_ui(size, 1);
    ui.open_period(size);
    let every_week = (ui.options(size, "week-a"), ui.options(size, "week-b"));
    ui.set_every_other_week(AlarmWeek::A);
    let every_other_week = (ui.options(size, "week-a"), ui.options(size, "week-b"));

    assert_that!(every_week).is_equal_to((0, 0));
    assert_that!(every_other_week).is_equal_to((1, 1));
}

#[test]
fn ui_alarm_period_preview_every_week_is_week_a() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.window
        .global::<Pod>()
        .set_alarm_current_week(AlarmWeek::B);

    assert_that!(ui.preview_weeks()).is_equal_to(vec![AlarmWeek::A; 4]);
}

#[test]
fn ui_alarm_period_preview_alternates_from_this_week() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.set_every_other_week(AlarmWeek::A);
    let from_a = ui.preview_weeks();
    ui.set_every_other_week(AlarmWeek::B);
    let from_b = ui.preview_weeks();

    use AlarmWeek::{A, B};
    assert_that!(from_a).is_equal_to(vec![A, B, A, B]);
    assert_that!(from_b).is_equal_to(vec![B, A, B, A]);
}

#[test]
fn ui_alarm_period_pwr_goes_back_to_the_overview() {
    let ui = alarm_ui(PORTRAIT, 1);
    ui.open_period(PORTRAIT);
    ui.pwr();
    ui.tap_id("AlarmOverview::master", 0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle".to_owned()]);
}

#[test]
fn ui_alarm_period_preview_fits_in_portrait() {
    preview_fits(PORTRAIT);
}

#[test]
fn ui_alarm_period_preview_fits_in_landscape() {
    preview_fits(LANDSCAPE);
}

/// With both choices shown, the 4th week ends above the 8 px bottom padding
/// (scale factor 1: logical = physical pixels).
fn preview_fits(size: PhysicalSize) {
    let ui = alarm_ui(size, 1);
    ui.set_every_other_week(AlarmWeek::A);
    ui.open_period(size);
    // One orientation's preview is instantiated.
    let rows: Vec<_> = ElementHandle::find_by_element_type_name(&ui.window, "WeekRow").collect();
    assert_that!(rows.len()).is_equal_to(4);
    let last = &rows[3];
    let bottom = last.absolute_position().y + last.size().height;

    assert_that!(bottom).is_less_than_or_equal_to(size.height as f32 - 8.0);
}

// Regression (t-355): "22h22" spilled out of the 48 px time column onto
// the day squares, and the squares stretched over the label (90 px in
// portrait, 13 in landscape). The testing backend's text metrics are fake,
// so the columns are checked against widths measured with the fonts:
// "22h22" takes 58 px (Fredoka 20), "31 juil–6 août" 107 (portrait) and
// "S+3" 30 (landscape, Fredoka 18).
#[test]
fn ui_alarm_period_columns_fit_the_widest_texts_in_portrait() {
    columns_fit_the_widest_texts(PORTRAIT, 108.0);
}

#[test]
fn ui_alarm_period_columns_fit_the_widest_texts_in_landscape() {
    columns_fit_the_widest_texts(LANDSCAPE, 30.0);
}

fn columns_fit_the_widest_texts(size: PhysicalSize, label: f32) {
    let ui = alarm_ui(size, 1);
    ui.open_period(size);
    let widths = |id: &str| -> Vec<f32> {
        ElementHandle::find_by_element_id(&ui.window, id)
            .map(|e| e.size().width)
            .collect()
    };

    assert_that!(widths("WeekRow::time")).is_equal_to(vec![58.0; 4]);
    assert_that!(widths("WeekRow::squares")).is_equal_to(vec![108.0; 4]);
    let labels = widths("WeekRow::label");
    assert_that!(labels).has_length(4);
    for width in labels {
        assert_that!(width).is_greater_than_or_equal_to(label);
    }
}

#[path = "ui_copy_tests.rs"]
mod copy;
