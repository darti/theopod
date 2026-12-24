//! The radio switched off and on from the settings (t-493).

use super::*;

fn off(s: &mut Session) -> Vec<String> {
    show(&s.request(Request::Power(false)))
}

fn on(s: &mut Session) -> Vec<String> {
    show(&s.request(Request::Power(true)))
}

#[test]
fn power_off_when_joined_stops_the_radio_and_empties_the_view() {
    let mut s = connected_home();

    assert_that!(off(&mut s)).is_equal_to(expect(&["StopRadio"]));

    assert_that!(s.on()).is_false();
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.current).is_none();
    assert_that!(view.scanning).is_false();
    assert_that!(view.nearby.is_empty()).is_true();
    assert_that!(view.away.is_empty()).is_true();
    assert_that!(s.known().find(&ssid("Home")).is_some()).is_true();
}

#[test]
fn power_off_during_an_attempt_ends_it_without_a_failure() {
    let mut s = session(&[]);
    s.event(scan(&["Cafe"]));
    s.request(connect("Cafe", Some(PASS_CAFE)));

    assert_that!(off(&mut s)).is_equal_to(expect(&["StopRadio"]));

    assert_that!(s.view().attempt).is_none();
    assert_that!(s.view().last_failure).is_none();
    // Late events of the attempt that was cut.
    for event in [
        Event::Associated,
        Event::DhcpUp,
        Event::AuthFailed,
        Event::TimedOut,
        Event::Dropped,
    ] {
        assert_that!(show(&s.event(event))).is_equal_to(expect(&[]));
    }
    assert_that!(s.view().state).is_equal_to(State::Offline);
    assert_that!(s.known().is_empty()).is_true();
}

#[test]
fn power_off_ignores_scans_joins_and_ticks() {
    let mut s = connected_home();
    off(&mut s);

    assert_that!(show(&s.request(Request::Scan))).is_equal_to(expect(&[]));
    assert_that!(show(&s.request(connect("Cafe", Some(PASS_CAFE))))).is_equal_to(expect(&[]));
    assert_that!(show(&s.request(Request::Cancel))).is_equal_to(expect(&[]));
    for _ in 0..20 {
        assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
    }
    assert_that!(s.view().state).is_equal_to(State::Offline);
    assert_that!(s.view().scanning).is_false();
}

#[test]
fn power_off_during_a_scan_ignores_its_result() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    off(&mut s);

    assert_that!(show(&s.event(scan(&["Home"])))).is_equal_to(expect(&[]));
    for _ in 0..DEAF_SCANS {
        assert_that!(show(&s.event(Event::ScanFailed))).is_equal_to(expect(&[]));
    }
    assert_that!(s.view().nearby.is_empty()).is_true();
}

#[test]
fn power_off_still_forgets_and_saves() {
    let mut s = connected_home();
    s.event(Event::Busy(true));
    off(&mut s);

    assert_that!(show(&s.request(Request::Forget(ssid("Home"))))).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&["Save"]));
    s.event(Event::SaveFailed);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&["Save"]));
    assert_that!(s.known().is_empty()).is_true();
}

#[test]
fn power_on_restarts_the_radio_scans_and_rejoins() {
    let mut s = connected_home();
    off(&mut s);

    assert_that!(on(&mut s)).is_equal_to(expect(&["RestartRadio", "StartScan"]));

    assert_that!(s.on()).is_true();
    assert_that!(s.view().scanning).is_true();
    assert_that!(show(&s.event(scan(&["Home"]))))
        .is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
    joins(&mut s);
    assert_that!(s.view().state).is_equal_to(State::Connected);
}

#[test]
fn power_on_tries_a_rejected_network_again() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    assert_that!(s.view().rejected.is_empty()).is_false();
    off(&mut s);
    on(&mut s);

    assert_that!(show(&s.event(scan(&["Home"]))))
        .is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
}

#[test]
fn power_same_state_does_nothing() {
    let mut s = connected_home();
    assert_that!(on(&mut s)).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::Connected);

    off(&mut s);
    assert_that!(off(&mut s)).is_equal_to(expect(&[]));
}
