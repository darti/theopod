use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::{ComponentHandle, Model};
use speculoos::prelude::*;
use theo_wifi::{Failure, Nearby, Security, Ssid, State, View};

use super::*;
use crate::MainWindow;

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).expect("a valid ssid")
}

fn window() -> MainWindow {
    // `set_platform` holds per thread; each test runs on its own thread.
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("install the testing backend");
    MainWindow::new().expect("create the main window")
}

fn view(state: State) -> View {
    View {
        current: None,
        attempt: None,
        state,
        scanning: false,
        nearby: heapless::Vec::new(),
        away: heapless::Vec::new(),
        rejected: heapless::Vec::new(),
        last_failure: None,
        attempt_id: 0,
    }
}

fn row(name: &str, security: Security, known: bool, bars: u8) -> Nearby {
    Nearby {
        ssid: ssid(name),
        security,
        known,
        bars,
    }
}

#[test]
fn bind_wifi_waiting_for_time_maps_to_connected() {
    let window = window();
    let pod = window.global::<Pod>();
    let mut joined = view(State::WaitingForTime);
    joined.current = Some(ssid("Maison-Box"));
    joined.attempt_id = 4;

    push(true, &joined, &pod);

    assert_that!(pod.get_wifi_state()).is_equal_to(WifiState::Connected);
    assert_that!(pod.get_wifi_current().as_str()).is_equal_to("Maison-Box");
    assert_that!(pod.get_wifi_attempt().as_str()).is_equal_to("");
    assert_that!(pod.get_wifi_attempt_id()).is_equal_to(4);
}

#[test]
fn bind_wifi_rejected_row_is_flagged() {
    let window = window();
    let pod = window.global::<Pod>();
    let mut scanned = view(State::Offline);
    scanned.scanning = true;
    for nearby in [
        row("Maison-Box", Security::Wpa2, true, 3),
        row("Café", Security::Open, false, 1),
    ] {
        scanned.nearby.push(nearby).expect("room for two rows");
    }
    scanned
        .rejected
        .push(ssid("Maison-Box"))
        .expect("room for one network");

    push(true, &scanned, &pod);
    let rows: Vec<WifiNetwork> = pod.get_wifi_networks().iter().collect();

    assert_that!(pod.get_wifi_scanning()).is_true();
    assert_that!(rows).is_equal_to(vec![
        WifiNetwork {
            ssid: "Maison-Box".into(),
            secured: true,
            known: true,
            rejected: true,
            bars: 3,
        },
        WifiNetwork {
            ssid: "Café".into(),
            secured: false,
            known: false,
            rejected: false,
            bars: 1,
        },
    ]);
}

// A failed attempt rescans, which can turn `state` offline: the error comes
// from the sticky `last_failure`, not from `state`.
#[test]
fn bind_wifi_last_failure_maps_to_failed_ssid() {
    let window = window();
    let pod = window.global::<Pod>();
    let mut failed = view(State::Offline);
    failed.last_failure = Some((ssid("Livebox-12AB"), Failure::WrongPassword));

    push(true, &failed, &pod);
    let wrong = (pod.get_wifi_failed_ssid(), pod.get_wifi_failure());
    failed.last_failure = Some((ssid("Mamie"), Failure::Unreachable));
    push(true, &failed, &pod);
    let unreachable = (pod.get_wifi_failed_ssid(), pod.get_wifi_failure());
    push(true, &view(State::Connected), &pod);
    let none = (pod.get_wifi_failed_ssid(), pod.get_wifi_failure());

    assert_that!(pod.get_wifi_state()).is_equal_to(WifiState::Connected);
    assert_that!(wrong).is_equal_to(("Livebox-12AB".into(), WifiState::WrongPassword));
    assert_that!(unreachable).is_equal_to(("Mamie".into(), WifiState::Unreachable));
    assert_that!(none).is_equal_to(("".into(), WifiState::Offline));
}
