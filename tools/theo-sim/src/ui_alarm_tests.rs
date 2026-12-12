//! Alarm screens of the firmware UI (t-333, t-334): the Réveil overview,
//! opened from the Library's chip, and the day editor it opens.
//!
//! Like the other UI tests, these check what the UI asks of `Pod`: the
//! screen shown is read from the calls a tap or BOOT makes there.

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};

use super::*;
use crate::{AlarmDay, AlarmPeriodicity, AlarmWeek};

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
    fn alarm(&self, next_day: i32) {
        let pod = self.window.global::<Pod>();
        pod.set_alarm_enabled(true);
        pod.set_alarm_week_a(week());
        pod.set_alarm_week_b(week());
        pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
        pod.set_alarm_current_week(AlarmWeek::A);
        pod.set_alarm_next_day(next_day);
        pod.set_alarm_next_minute(WEEKDAY);
    }

    /// The `nth` element with the qualified id `id` (`Component::id`).
    fn element(&self, id: &str, nth: usize) -> ElementHandle {
        ElementHandle::find_by_element_id(&self.window, id)
            .nth(nth)
            .unwrap_or_else(|| panic!("no element {id} #{nth}"))
    }

    /// The centre of the `nth` element with the qualified id `id`.
    fn centre(&self, id: &str, nth: usize) -> (f32, f32) {
        let element = self.element(id, nth);
        let at = element.absolute_position();
        let size = element.size();
        (at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    /// A tap on the centre of the `nth` element with the qualified id `id`.
    fn tap_id(&self, id: &str, nth: usize) {
        let (x, y) = self.centre(id, nth);
        self.tap(x, y);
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

    /// Opens Réveil from the Library's chip.
    fn open_alarm(&self) {
        self.tap_id("Library::alarm-chip", 0);
    }

    /// The calls whose name starts with `alarm-`.
    fn alarm_calls(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|c| c.starts_with("alarm-"))
            .collect()
    }
}

fn alarm_ui(size: PhysicalSize, next_day: i32) -> Ui {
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
    ui.pwr(); // Library.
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
