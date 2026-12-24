use super::*;
use speculoos::prelude::*;
use theo_wifi::{Failure, Passphrase, Request, Ssid, State};

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).expect("a valid ssid")
}

fn secs(wifi: &mut FakeWifi, n: u64) {
    wifi.advance(Duration::from_secs(n));
}

/// Booted in the Normal scenario: scan (2 s) then join Maison-Box (3 s).
fn booted() -> FakeWifi {
    let mut wifi = FakeWifi::new(Scenario::Normal);
    secs(&mut wifi, 5);
    wifi
}

fn connect(wifi: &mut FakeWifi, name: &str, password: &str) {
    wifi.request(Request::Connect {
        ssid: ssid(name),
        passphrase: Some(Passphrase::new(password).expect("a valid passphrase")),
    });
}

fn stored(wifi: &FakeWifi) -> Vec<String> {
    wifi.stored()
        .iter()
        .map(|k| k.ssid.as_str().to_owned())
        .collect()
}

fn nearby(wifi: &FakeWifi) -> Vec<String> {
    wifi.view()
        .nearby
        .iter()
        .map(|n| n.ssid.as_str().to_owned())
        .collect()
}

#[test]
fn fake_wifi_boot_connects_known_maison_box() {
    let mut wifi = FakeWifi::new(Scenario::Normal);
    secs(&mut wifi, 4);
    let joining = wifi.view();
    secs(&mut wifi, 1);
    let view = wifi.view();

    assert_that!(joining.state).is_equal_to(State::Connecting);
    assert_that!(joining.attempt).is_equal_to(Some(ssid("Maison-Box")));
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.current).is_equal_to(Some(ssid("Maison-Box")));
    assert_that!(view.attempt).is_none();
}

#[test]
fn fake_wifi_wrong_password_is_wrong_password_and_reconnects_previous() {
    let mut wifi = booted();
    connect(&mut wifi, "Livebox-12AB", "not-the-password");
    secs(&mut wifi, 3);
    let refused = wifi.view();
    // The failure rescans (2 s), then rejoins Maison-Box (3 s).
    secs(&mut wifi, 5);
    let view = wifi.view();

    assert_that!(refused.state).is_equal_to(State::WrongPassword);
    assert_that!(refused.current).is_none();
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.current).is_equal_to(Some(ssid("Maison-Box")));
    assert_that!(view.last_failure)
        .is_equal_to(Some((ssid("Livebox-12AB"), Failure::WrongPassword)));
    assert_that!(stored(&wifi)).is_equal_to(vec!["Bureau".to_owned(), "Maison-Box".to_owned()]);
}

#[test]
fn fake_wifi_right_password_saves_livebox() {
    let mut wifi = booted();
    connect(&mut wifi, "Livebox-12AB", PASSWORD);
    secs(&mut wifi, 2);
    let joining = stored(&wifi);
    secs(&mut wifi, 1);
    let view = wifi.view();

    assert_that!(joining).is_equal_to(vec!["Bureau".to_owned(), "Maison-Box".to_owned()]);
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.current).is_equal_to(Some(ssid("Livebox-12AB")));
    assert_that!(stored(&wifi)).is_equal_to(vec![
        "Bureau".to_owned(),
        "Maison-Box".to_owned(),
        "Livebox-12AB".to_owned(),
    ]);
}

#[test]
fn fake_wifi_mamie_is_unreachable_after_20_seconds() {
    let mut wifi = booted();
    connect(&mut wifi, "Mamie", PASSWORD);
    secs(&mut wifi, 19);
    let waiting = wifi.view();
    secs(&mut wifi, 1);
    let view = wifi.view();

    assert_that!(waiting.state).is_equal_to(State::Connecting);
    assert_that!(waiting.attempt).is_equal_to(Some(ssid("Mamie")));
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.attempt).is_none();
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Mamie"), Failure::Unreachable)));
    assert_that!(stored(&wifi)).is_equal_to(vec!["Bureau".to_owned(), "Maison-Box".to_owned()]);
}

#[test]
fn fake_wifi_no_wifi_scenario_scans_nothing() {
    let mut wifi = FakeWifi::new(Scenario::NoWifi);
    wifi.request(Request::Scan);
    secs(&mut wifi, 2);
    let scanned = wifi.view();
    secs(&mut wifi, 600);
    let view = wifi.view();

    assert_that!(scanned.scanning).is_false();
    assert_that!(scanned.nearby.is_empty()).is_true();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.current).is_none();
    assert_that!(view.nearby.is_empty()).is_true();
}

#[test]
fn fake_wifi_enterprise_and_hidden_are_not_listed() {
    let wifi = booted();

    // Known first, then by falling RSSI; the joined Maison-Box is excluded.
    assert_that!(nearby(&wifi)).is_equal_to(vec![
        "Mamie".to_owned(),
        "Livebox-12AB".to_owned(),
        "Café".to_owned(),
    ]);
}

// R6: events carry no attempt id. Livebox's association, due 3 s after its
// `Connect`, must not complete the Mamie attempt started after the cancel
// (which would store Mamie).
#[test]
fn fake_wifi_cancel_then_late_connect_is_not_saved() {
    let mut wifi = booted();
    connect(&mut wifi, "Livebox-12AB", PASSWORD);
    secs(&mut wifi, 1);
    wifi.request(Request::Cancel);
    connect(&mut wifi, "Mamie", PASSWORD);
    secs(&mut wifi, 5);
    let view = wifi.view();

    assert_that!(view.state).is_equal_to(State::Connecting);
    assert_that!(view.attempt).is_equal_to(Some(ssid("Mamie")));
    assert_that!(view.current).is_none();
    assert_that!(stored(&wifi)).is_equal_to(vec!["Bureau".to_owned(), "Maison-Box".to_owned()]);
}

#[test]
fn fake_wifi_bureau_is_stored_but_never_in_range() {
    let wifi = booted();
    let view = wifi.view();
    let away: Vec<&str> = view.away.iter().map(|a| a.ssid.as_str()).collect();

    assert_that!(away).is_equal_to(vec!["Bureau"]);
    assert_that!(nearby(&wifi).contains(&"Bureau".to_owned())).is_false();
}

#[test]
fn fake_wifi_power_off_then_on_rejoins_maison_box() {
    let mut wifi = booted();
    wifi.request(Request::Power(false));
    secs(&mut wifi, 600);

    assert_that!(wifi.on()).is_false();
    assert_that!(wifi.state()).is_equal_to(State::Offline);
    assert_that!(nearby(&wifi)).is_empty();
    assert_that!(stored(&wifi)).contains("Maison-Box".to_owned());

    wifi.request(Request::Power(true));
    secs(&mut wifi, SCAN_SECONDS + CONNECT_SECONDS);

    assert_that!(wifi.on()).is_true();
    assert_that!(wifi.view().current).is_equal_to(Some(ssid("Maison-Box")));
}

#[test]
fn fake_wifi_power_cycled_during_a_scan_scans_once() {
    let mut wifi = booted();
    wifi.request(Request::Scan);
    secs(&mut wifi, 1);
    wifi.request(Request::Power(false));
    wifi.request(Request::Power(true));

    // The scan the stop cut would have ended now.
    secs(&mut wifi, 1);
    assert_that!(wifi.view().scanning).is_true();
    secs(&mut wifi, 1);
    assert_that!(wifi.view().scanning).is_false();
}
