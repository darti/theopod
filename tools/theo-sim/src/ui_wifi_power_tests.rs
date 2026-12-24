//! Paramètres › Wi-Fi: the header's switch, off to save power (t-493).

use i_slint_backend_testing::ElementHandle;
use theo_sim::Scenario;
use theo_sim::backend_wifi::{CONNECT_SECONDS, SCAN_SECONDS};

use super::wifi::{Air, calls};
use super::*;
use crate::NetworkState;

/// Taps the switch, then the simulator's tick.
fn tap_switch(air: &Air) {
    air.ui.tap_id("Wifi::power", 0);
    air.sync();
}

fn shown(air: &Air, id: &str) -> bool {
    ElementHandle::find_by_element_id(&air.ui.window, id).count() > 0
}

#[test]
fn wifi_switch_off_hides_the_networks() {
    let air = Air::new(Scenario::Normal);
    air.open();
    assert_that!(shown(&air, "Wifi::rescan")).is_true();
    tap_switch(&air);

    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-power false"]));
    assert_that!(shown(&air, "Wifi::off")).is_true();
    assert_that!(shown(&air, "Wifi::rescan")).is_false();
    assert_that!(shown(&air, "Wifi::row")).is_false();
}

#[test]
fn wifi_switch_on_scans_and_rejoins() {
    let air = Air::new(Scenario::Normal);
    air.open();
    tap_switch(&air);
    tap_switch(&air);
    air.run(SCAN_SECONDS + CONNECT_SECONDS);

    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-power false",
        "wifi-power true",
    ]));
    assert_that!(shown(&air, "Wifi::off")).is_false();
    assert_that!(shown(&air, "Wifi::rescan")).is_true();
    let pod = air.ui.window.global::<Pod>();
    assert_that!(pod.get_wifi_current()).is_equal_to(SharedString::from("Maison-Box"));
}

#[test]
fn wifi_screen_opened_while_off_does_not_scan() {
    let air = Air::new(Scenario::Normal);
    air.open();
    tap_switch(&air);
    air.ui.pwr(); // Paramètres.
    air.ui.pwr(); // The Accueil.
    air.open();

    assert_that!(shown(&air, "Wifi::off")).is_true();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-power false"]));
}

#[test]
fn wifi_switch_off_during_an_attempt_lets_pwr_leave() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Mamie");
    air.type_text("theo1234");
    air.ok();
    tap_switch(&air);
    air.ui.pwr();

    // Left at once: nothing to cancel.
    assert_that!(air.ui.count("Wifi")).is_equal_to(0);
    assert_that!(air.ui.calls().last()).is_equal_to(Some(&"wifi-power false".to_owned()));
}

#[test]
fn wifi_off_shows_no_offline_banner() {
    let air = Air::new(Scenario::Normal);
    let pod = air.ui.window.global::<Pod>();
    pod.set_network(NetworkState::Offline);
    assert_that!(air.ui.banner()).is_some();

    pod.set_wifi_on(false);

    assert_that!(air.ui.banner()).is_none();
}

// Regression (t-494): the « Réseaux à proximité » heading looked like a
// rescan target but only the ⟳ button scanned; a tap on the heading did
// nothing and the list stayed empty.
#[test]
fn wifi_heading_tap_rescans_and_is_ignored_while_scanning() {
    let air = Air::new(Scenario::Normal);
    air.open();
    // The scan of `open` runs: the heading is not a target meanwhile.
    air.ui.tap_id("Wifi::heading-tap", 0);
    air.sync();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan"]));

    // Idle again: a tap on the heading rescans.
    air.run(SCAN_SECONDS + 1);
    air.ui.tap_id("Wifi::heading-tap", 0);
    air.sync();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-scan"]));

    // That scan is running: another tap is ignored.
    air.ui.tap_id("Wifi::heading-tap", 0);
    air.sync();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-scan"]));
}
