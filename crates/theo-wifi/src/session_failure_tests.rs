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

// Regression (t-455): one `FourWayHandshakeTimeout` on the home network after
// 16 good joins marked it rejected, and the pod never rejoined it until the
// passphrase was retyped. A refused stored secret now retries at once.
#[test]
fn session_stored_secret_refused_once_retries_as_unreachable() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    let actions = s.event(scan(&["Home"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
    assert_that!(show(&s.event(Event::AuthFailed)))
        .is_equal_to(expect(&["RestartRadio", "StartScan"]));
    let view = s.view();
    assert_that!(view.rejected.is_empty()).is_true();
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::Unreachable)));
    let actions = s.event(scan(&["Home"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
}

// Regression (t-464): after a drop the half-deaf radio was refused three
// `FourWayHandshakeTimeout`s by its own router at -47 dBm; counted as a
// wrong passphrase, the home network was rejected for 10 minutes. A refusal
// restarts the radio, and only a refusal on a radio restarted since the
// last join or refusal counts.
#[test]
fn session_stored_secret_refusals_after_drop_count_once_radio_restarted() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    s.event(scan(&["Home"]));
    for _ in 0..REFUSALS_BEFORE_REJECT {
        assert_that!(show(&s.event(Event::AuthFailed)))
            .is_equal_to(expect(&["RestartRadio", "StartScan"]));
        let view = s.view();
        assert_that!(view.rejected.is_empty()).is_true();
        assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::Unreachable)));
        s.event(scan(&["Home"]));
    }
    // The router answered a restarted radio: no restart for the rejection.
    assert_that!(show(&s.event(Event::AuthFailed))).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.rejected.to_vec()).is_equal_to(vec![ssid("Home")]);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::WrongPassword)));
}

#[test]
fn session_rejected_network_refused_again_no_restart() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    s.request(connect("Home", None));
    s.event(scan(&["Home"]));
    assert_that!(show(&s.event(Event::AuthFailed))).is_equal_to(expect(&["StartScan"]));
}

#[test]
fn session_typed_refusal_keeps_the_restart_for_the_stored_secret() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    s.request(connect("Home", Some("typo12345")));
    s.event(scan(&["Home"]));
    s.event(Event::AuthFailed);
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    assert_that!(s.view().rejected.to_vec()).is_equal_to(vec![ssid("Home")]);
}

// Regression (t-464): a deaf-scan restart, like a refusal's, makes the next
// refusal of the stored secret the router's answer.
#[test]
fn session_deaf_restart_makes_the_next_refusal_count() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    for _ in 0..DEAF_SCANS {
        s.event(scan(&[]));
    }
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    assert_that!(s.view().rejected.to_vec()).is_equal_to(vec![ssid("Home")]);
}

#[test]
fn session_stored_secret_refusals_reset_when_joined() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    // Without the reset, the second round would reach the rejection.
    for _ in 0..REFUSALS_BEFORE_REJECT {
        s.event(scan(&["Home"]));
        for _ in 1..REFUSALS_BEFORE_REJECT {
            s.event(Event::AuthFailed);
            s.event(scan(&["Home"]));
        }
        joins(&mut s);
        assert_that!(s.view().current).is_equal_to(Some(ssid("Home")));
        s.event(Event::Dropped);
    }
    assert_that!(s.view().rejected.is_empty()).is_true();
}

// Regression (t-455): a rejection lasted until the passphrase was retyped.
#[test]
fn session_stored_secret_refused_repeatedly_is_rejected_then_retried_later() {
    let mut s = session(&[("Home", "oldpassword")]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    let view = s.view();
    assert_that!(view.rejected.to_vec()).is_equal_to(vec![ssid("Home")]);
    assert_that!(view.state).is_equal_to(State::WrongPassword);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::WrongPassword)));
    assert_that!(show(&s.event(scan(&["Home"])))).is_equal_to(expect(&[]));
    for _ in 1..REJECT_MINUTES {
        s.tick_minute();
        s.event(scan(&["Home"]));
        assert_that!(s.view().attempt).is_equal_to(None);
    }
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.rejected.is_empty()).is_true();
    // A scan with nothing to try already left the refusal behind.
    assert_that!(view.state).is_equal_to(State::Offline);
    let actions = s.event(scan(&["Home"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, oldpassword, Wpa2)"]));
}

#[test]
fn session_stored_secret_refusals_survive_a_timeout_between_them() {
    let mut s = session(&[("Home", "oldpassword")]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    for _ in 1..REFUSALS_BEFORE_REJECT {
        s.event(Event::AuthFailed);
        s.event(scan(&["Home"]));
        s.event(Event::TimedOut);
        s.event(scan(&["Home"]));
    }
    s.event(Event::AuthFailed);
    assert_that!(s.view().rejected.to_vec()).is_equal_to(vec![ssid("Home")]);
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
