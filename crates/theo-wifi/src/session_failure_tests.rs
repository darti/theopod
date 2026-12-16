//! Session failure paths: the way back online, and saves held back.

use super::*;

// Regression (t-342): a mistyped passphrase for a known network used to mark
// it rejected, leaving the pod offline when it was online before.
#[test]
fn session_typed_passphrase_refused_on_known_keeps_auto_reconnect() {
    let mut s = connected_home();
    let actions = s.request(connect("Home", Some("typo12345")));
    assert_that!(show(&actions))
        .is_equal_to(expect(&["Disconnect", "Connect(Home, typo12345, Wpa2)"]));
    assert_that!(show(&s.event(Event::AuthFailed))).is_equal_to(expect(&["StartScan"]));
    assert_that!(s.view().rejected.is_empty()).is_true();
    let actions = s.event(scan(&["Home", "Cafe"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connecting);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::WrongPassword)));
    let stored = s
        .known()
        .find(&ssid("Home"))
        .map(|k| k.passphrase.expose().to_owned());
    assert_that!(stored).is_equal_to(Some(PASS_HOME.to_owned()));
}

#[test]
fn session_scan_failed_while_manual_waits_is_unreachable() {
    let mut s = session(&[]);
    assert_that!(show(&s.request(connect("Cafe", Some(PASS_CAFE)))))
        .is_equal_to(expect(&["StartScan"]));
    assert_that!(show(&s.event(Event::ScanFailed))).is_equal_to(expect(&[]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.attempt).is_equal_to(None);
    assert_that!(view.scanning).is_false();
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Cafe"), Failure::Unreachable)));
}

// Regression (t-342): the driver's `Busy` is up to 5 s stale; a `Save` it
// holds back because playback just started must still be written later.
#[test]
fn session_save_deferred_by_driver_saves_once_flash_is_free() {
    let mut s = session(&[]);
    assert_that!(manual_cafe(&mut s))
        .is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)", "Save"]));

    assert_that!(show(&s.event(Event::SaveDeferred))).is_equal_to(expect(&[]));
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&["Save"]));
    assert_that!(show(&s.event(Event::Saved))).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&[]));
}

#[test]
fn session_save_deferred_without_flash_never_saves() {
    let mut s = Session::new(KnownNetworks::new(), false);
    manual_cafe(&mut s);

    assert_that!(show(&s.event(Event::SaveDeferred))).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&[]));
}
