//! Alarm edge cases of the firmware UI (t-338, docs/design/README.md §5f,
//! mockup 12): the time not set yet and the battery that may not last until
//! the next ring. The tone case lives with the Wake and ring tests.
//!
//! Texts are not findable (see `ui_states_tests.rs`): the tests read the
//! `NextAlarm` and `Notices` globals, and count elements by id.

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

use super::*;
use crate::{AlarmPeriodicity, AlarmWeek, NextAlarm, NoticeKind, Notices};

/// 7h05.
const SEVEN_FIVE: i32 = 7 * 60 + 5;
/// Tuesday.
const TUESDAY: i32 = 1;

const CLOCK_BANNER: &str = "AlarmOverview::clock-banner";

/// The alarm on, next ringing on Tuesday at 7h05 unless `synced` is false.
fn edge_ui(size: PhysicalSize, synced: bool) -> Ui {
    let ui = Ui::with(vec![], &[], &[SHOW], size);
    let pod = ui.window.global::<Pod>();
    pod.set_alarm_enabled(true);
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    pod.set_alarm_current_week(AlarmWeek::A);
    pod.set_clock_synced(synced);
    let (day, minute) = if synced {
        (TUESDAY, SEVEN_FIVE)
    } else {
        (-1, -1)
    };
    pod.set_alarm_next_day(day);
    pod.set_alarm_next_minute(minute);
    settle_edge();
    ui
}

/// Runs the `changed` handlers.
fn settle_edge() {
    mock_elapsed_time(Duration::ZERO);
}

fn count_id(ui: &Ui, id: &str) -> usize {
    ElementHandle::find_by_element_id(&ui.window, id).count()
}

/// Opens Réveil from the Library's chip.
fn open_reveil(ui: &Ui) {
    let chip = ElementHandle::find_by_element_id(&ui.window, "Library::alarm-chip")
        .next()
        .expect("the alarm chip");
    let at = chip.absolute_position();
    let size = chip.size();
    ui.tap(at.x + size.width / 2.0, at.y + size.height / 2.0);
}

/// The battery at `percent`, unplugged, with the risk raised or not.
fn battery(ui: &Ui, percent: i32, risk: bool) {
    let pod = ui.window.global::<Pod>();
    pod.set_battery_percent(percent);
    pod.set_charging(false);
    pod.set_alarm_low_battery_risk(risk);
    settle_edge();
}

#[test]
fn ui_edge_without_the_time_the_chip_asks_for_it() {
    let ui = edge_ui(PORTRAIT, false);
    let next = ui.window.global::<NextAlarm>();

    assert_that!(next.get_waiting()).is_true();
    assert_that!(next.get_label().as_str()).is_equal_to("heure ?");
}

#[test]
fn ui_edge_with_the_time_the_chip_shows_the_next_ring() {
    let ui = edge_ui(PORTRAIT, true);
    let next = ui.window.global::<NextAlarm>();

    assert_that!(next.get_waiting()).is_false();
    assert_that!(next.get_label().as_str()).is_equal_to("mar 7h05");
}

#[test]
fn ui_edge_without_the_time_and_the_alarm_off_the_chip_says_off() {
    let ui = edge_ui(PORTRAIT, false);
    ui.window.global::<Pod>().set_alarm_enabled(false);
    let next = ui.window.global::<NextAlarm>();

    assert_that!(next.get_waiting()).is_false();
    assert_that!(next.get_label().as_str()).is_equal_to("off");
}

// Regression (t-338): without the time, Réveil says why nothing will ring.
#[test]
fn ui_edge_without_the_time_reveil_shows_the_banner_in_portrait() {
    let ui = edge_ui(PORTRAIT, false);
    open_reveil(&ui);

    assert_that!(count_id(&ui, CLOCK_BANNER)).is_equal_to(1);
}

#[test]
fn ui_edge_without_the_time_reveil_has_no_banner_in_landscape() {
    let ui = edge_ui(LANDSCAPE, false);
    open_reveil(&ui);

    // The header's chip says "heure ?" instead.
    assert_that!(count_id(&ui, CLOCK_BANNER)).is_equal_to(0);
    assert_that!(count_id(&ui, "AlarmOverview::chip")).is_equal_to(1);
}

#[test]
fn ui_edge_the_time_set_removes_the_banner() {
    let ui = edge_ui(PORTRAIT, false);
    open_reveil(&ui);
    let pod = ui.window.global::<Pod>();
    pod.set_clock_synced(true);
    pod.set_alarm_next_day(TUESDAY);
    pod.set_alarm_next_minute(SEVEN_FIVE);
    settle_edge();

    assert_that!(count_id(&ui, CLOCK_BANNER)).is_equal_to(0);
}

// Regression (t-338): a ring at risk names itself in the banner and circles
// the chip.
#[test]
fn ui_edge_low_battery_risk_names_the_next_ring() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 9, true);
    let notices = ui.window.global::<Notices>();

    assert_that!(notices.get_kind()).is_equal_to(NoticeKind::AlarmRisk);
    assert_that!(notices.get_text().as_str())
        .is_equal_to("9 % : branche-moi, sinon pas de réveil mardi 7h05");
    assert_that!(ui.window.global::<NextAlarm>().get_risk()).is_true();
}

#[test]
fn ui_edge_low_battery_risk_wins_over_the_low_battery_banner() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 9, false);
    let before = ui.window.global::<Notices>().get_kind();
    battery(&ui, 9, true);

    assert_that!(before).is_equal_to(NoticeKind::Battery);
    assert_that!(ui.window.global::<Notices>().get_kind()).is_equal_to(NoticeKind::AlarmRisk);
}

#[test]
fn ui_edge_low_battery_risk_without_a_next_ring_shows_nothing() {
    let ui = edge_ui(PORTRAIT, true);
    let pod = ui.window.global::<Pod>();
    pod.set_alarm_next_day(-1);
    battery(&ui, 15, true);

    assert_that!(ui.window.global::<Notices>().get_kind()).is_equal_to(NoticeKind::None);
    assert_that!(ui.window.global::<NextAlarm>().get_risk()).is_false();
}

#[test]
fn ui_edge_low_battery_risk_banner_cannot_be_closed() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 9, false);
    let battery_close = count_id(&ui, "Banner::close");
    battery(&ui, 9, true);

    // The plain low-battery banner closes: the id is findable.
    assert_that!(battery_close).is_equal_to(1);
    assert_that!(count_id(&ui, "Banner::close")).is_equal_to(0);
}

#[test]
fn ui_edge_low_battery_risk_inline_puts_the_ring_first() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 15, true);

    assert_that!(ui.window.global::<Notices>().get_inline_text().as_str())
        .is_equal_to("Réveil mar 7h05 : branche-moi");
}

#[test]
fn ui_edge_low_battery_risk_banner_takes_two_lines() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 15, true);
    let notice = ElementHandle::find_by_element_type_name(&ui.window, "Notice")
        .next()
        .expect("the banner");

    // Two 27 px lines, 8 px above and below, then the 8 px gap.
    assert_that!(notice.size().height).is_equal_to(2.0 * 27.0 + 16.0 + 8.0);
}

#[test]
fn ui_edge_low_battery_risk_cleared_by_the_backend_leaves_the_banner() {
    let ui = edge_ui(PORTRAIT, true);
    battery(&ui, 15, true);
    battery(&ui, 15, false);

    assert_that!(ui.window.global::<Notices>().get_kind()).is_equal_to(NoticeKind::None);
}

/// Pushes the state of a simulator `backend` into the UI, as the sim does.
fn push_backend(ui: &Ui, backend: &theo_sim::Backend) {
    let pod = ui.window.global::<Pod>();
    let models = crate::bind::PodModels::install(&pod);
    let alarm = crate::bind_alarm::AlarmModels::install(&pod);
    crate::bind::push(backend, &models, &pod);
    crate::bind_alarm::push(backend, &alarm, &pod);
    settle_edge();
}

// Regression (t-338): the backend's risk reaches the banner through `Pod`.
#[test]
fn ui_edge_backend_low_battery_risk_reaches_the_banner() {
    let ui = edge_ui(PORTRAIT, true);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::LowBattery);
    // Monday 16:00 + 3 h: 12 h before Tuesday 7:00.
    backend.tick(Duration::from_secs(3 * 3600));
    push_backend(&ui, &backend);

    assert_that!(ui.window.global::<Pod>().get_alarm_low_battery_risk()).is_true();
    assert_that!(ui.window.global::<Notices>().get_kind()).is_equal_to(NoticeKind::AlarmRisk);
}

// Regression (t-338): the backend's clock state reaches the chip through `Pod`.
#[test]
fn ui_edge_backend_clock_sync_reaches_the_chip() {
    let ui = edge_ui(PORTRAIT, true);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::NoWifi);
    push_backend(&ui, &backend);
    let waiting = ui.window.global::<NextAlarm>().get_waiting();
    backend.set_wifi(true);
    backend.tick(Duration::from_secs(3));
    push_backend(&ui, &backend);

    assert_that!(waiting).is_true();
    assert_that!(ui.window.global::<Pod>().get_clock_synced()).is_true();
    assert_that!(ui.window.global::<NextAlarm>().get_waiting()).is_false();
}
