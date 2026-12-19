//! The house in the status bar (t-428): one tap goes back to the Accueil
//! from any depth. It is absent on the Accueil and while an alarm rings.

use i_slint_backend_testing::ElementHandle;

use super::*;

const HOME_TAP: &str = "StatusBar::home-tap";
const CLOCK: &str = "StatusBar::clock-text";
const NETWORK: &str = "StatusBar::network-icon";
const BATTERY_LEVEL: &str = "StatusBar::battery-level";
/// `Theme.status-height`: the hit area must not reach the header below.
const STATUS_HEIGHT: f32 = 36.0;

impl Ui {
    fn house_count(&self) -> usize {
        ElementHandle::find_by_element_id(&self.window, HOME_TAP).count()
    }
}

#[test]
fn ui_home_icon_absent_on_the_accueil() {
    let ui = Ui::at_home(vec![episode(101, DownloadState::Downloaded)], PORTRAIT);

    assert_that!(ui.home_shown()).is_true();
    assert_that!(ui.house_count()).is_equal_to(0);
}

#[test]
fn ui_home_icon_from_episodes_lands_on_the_accueil() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.boot(); // Podcasts: open the show.
    assert_that!(ui.house_count()).is_equal_to(1);

    ui.tap_id(HOME_TAP, 0);

    assert_that!(ui.home_shown()).is_true();
    assert_that!(ui.house_count()).is_equal_to(0);
}

#[test]
fn ui_home_icon_from_lecture_lands_on_the_accueil() {
    let ui = lecture(PORTRAIT);
    assert_that!(ui.house_count()).is_equal_to(1);

    ui.tap_id(HOME_TAP, 0);

    assert_that!(ui.home_shown()).is_true();
}

#[test]
fn ui_home_icon_present_in_landscape() {
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        LANDSCAPE,
    );
    assert_that!(ui.house_count()).is_equal_to(1);

    ui.tap_id(HOME_TAP, 0);

    assert_that!(ui.home_shown()).is_true();
}

#[test]
fn ui_home_icon_absent_while_the_alarm_rings() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Ringing);
    ui.settle();

    assert_that!(ui.house_count()).is_equal_to(0);
}

#[test]
fn ui_home_icon_hit_area_stays_in_the_status_bar() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    let area = ui.element(HOME_TAP, 0);
    let (at, size) = (area.absolute_position(), area.size());

    assert_that!(at.x).is_equal_to(0.0);
    assert_that!(at.y).is_equal_to(0.0);
    assert_that!(size.height).is_equal_to(STATUS_HEIGHT);
}

#[test]
fn ui_home_icon_absent_while_the_alarm_is_snoozed() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Snoozed);
    ui.settle();

    assert_that!(ui.house_count()).is_equal_to(0);
}

/// The clock is centred, and the network icon sits right of it, before the
/// battery's percentage (the right group is [network][bolt][NN %][battery]).
fn status_bar_order(size: PhysicalSize) {
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        size,
    );
    let width = ui.window.window().size().to_logical(1.0).width;
    let clock = ui.element(CLOCK, 0);
    let (clock_left, clock_width) = (clock.absolute_position().x, clock.size().width);
    let network = ui.element(NETWORK, 0);
    let level = ui.element(BATTERY_LEVEL, 0);

    assert_that!((clock_left + clock_width / 2.0 - width / 2.0).abs() <= 1.0).is_true();
    assert_that!(network.absolute_position().x >= clock_left + clock_width).is_true();
    assert_that!(
        network.absolute_position().x + network.size().width <= level.absolute_position().x
    )
    .is_true();
}

#[test]
fn ui_home_icon_status_bar_order_in_portrait() {
    status_bar_order(PORTRAIT);
}

#[test]
fn ui_home_icon_status_bar_order_in_landscape() {
    status_bar_order(LANDSCAPE);
}

#[test]
fn ui_home_icon_tap_on_a_blank_screen_only_wakes() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    let pod = ui.window.global::<Pod>();
    let (x, y) = ui.centre(HOME_TAP, 0);
    // PWR twice on a snoozed ring blanks the screen on Épisodes; the ring
    // then ends and the house comes back under the blank overlay.
    pod.set_alarm_ring(AlarmRing::Ringing);
    ui.settle();
    ui.pwr(); // Snoozed.
    ui.pwr(); // Blank.
    pod.set_alarm_ring(AlarmRing::Idle);
    ui.settle();
    assert_that!(ui.house_count()).is_equal_to(1);

    ui.tap(x, y);
    assert_that!(ui.home_shown()).is_false();
    ui.tap(x, y);

    assert_that!(ui.home_shown()).is_true();
}
