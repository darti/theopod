use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;

const PASS_HOME: &str = "passwordHome";
const PASS_CAFE: &str = "passwordCafe";

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).unwrap()
}

fn pass(text: &str) -> Passphrase {
    Passphrase::new(text).unwrap()
}

/// Actions as comparable text; `Connect` shows the secret for exact checks.
fn show(actions: &Actions) -> Vec<String> {
    actions
        .iter()
        .map(|action| match action {
            Action::StartScan => "StartScan".to_owned(),
            Action::Connect {
                ssid,
                passphrase,
                security,
            } => format!(
                "Connect({}, {}, {security:?})",
                ssid.as_str(),
                passphrase.expose()
            ),
            Action::Disconnect => "Disconnect".to_owned(),
            Action::Save => "Save".to_owned(),
            Action::RestartRadio => "RestartRadio".to_owned(),
            Action::StopRadio => "StopRadio".to_owned(),
        })
        .collect()
}

fn expect(actions: &[&str]) -> Vec<String> {
    actions.iter().map(|a| (*a).to_owned()).collect()
}

/// A scan of WPA2 networks at -50 dBm.
fn scan(names: &[&str]) -> Event {
    let mut seen = heapless::Vec::new();
    for name in names {
        seen.push(Seen {
            ssid: ssid(name),
            rssi: -50,
            security: Security::Wpa2,
        })
        .unwrap();
    }
    Event::ScanDone(seen)
}

/// A storable session over WPA2 networks, the last the most recent.
fn session(known: &[(&str, &str)]) -> Session {
    let mut list = KnownNetworks::new();
    for (name, secret) in known {
        list.remember(ssid(name), pass(secret), Security::Wpa2);
    }
    Session::new(list, true)
}

fn connect(name: &str, secret: Option<&str>) -> Request {
    Request::Connect {
        ssid: ssid(name),
        passphrase: secret.map(pass),
    }
}

fn joins(s: &mut Session) -> Vec<String> {
    let mut all = show(&s.event(Event::Associated));
    all.extend(show(&s.event(Event::DhcpUp)));
    all
}

/// Home known and auto-joined.
fn connected_home() -> Session {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    s.event(scan(&["Home", "Cafe"]));
    joins(&mut s);
    s
}

/// Cafe joined manually from an empty session.
fn manual_cafe(s: &mut Session) -> Vec<String> {
    s.event(scan(&["Cafe"]));
    let mut all = show(&s.request(connect("Cafe", Some(PASS_CAFE))));
    all.extend(joins(s));
    all
}

/// Refuses the tried network's stored secret until it is rejected, `seen`
/// scanned in between so it is tried again; the last refusal's actions.
fn refuse_stored(s: &mut Session, seen: &[&str]) -> Vec<String> {
    let mut last = show(&s.event(Event::AuthFailed));
    for _ in 1..REFUSALS_BEFORE_REJECT {
        s.event(scan(seen));
        last = show(&s.event(Event::AuthFailed));
    }
    last
}

fn rank(s: &Session, name: &str) -> Option<u32> {
    s.known().find(&ssid(name)).map(|k| k.rank)
}

#[test]
fn session_manual_connect_success_saves_and_is_connected() {
    let mut s = session(&[]);
    assert_that!(show(&s.event(scan(&["Cafe"])))).is_equal_to(expect(&[]));
    let actions = s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connecting);
    assert_that!(view.attempt).is_equal_to(Some(ssid("Cafe")));
    assert_that!(view.attempt_id).is_equal_to(1);
    assert_that!(show(&s.event(Event::Associated))).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::DhcpUp))).is_equal_to(expect(&["Save"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.current).is_equal_to(Some(ssid("Cafe")));
    assert_that!(view.attempt).is_equal_to(None);
    assert_that!(rank(&s, "Cafe")).is_equal_to(Some(1));
}

#[test]
fn session_auto_connect_success_does_not_save() {
    let mut s = session(&[("Home", PASS_HOME)]);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&["StartScan"]));
    assert_that!(s.view().scanning).is_true();
    let actions = s.event(scan(&["Home"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
    assert_that!(s.view().scanning).is_false();
    assert_that!(s.view().attempt_id).is_equal_to(1);
    assert_that!(joins(&mut s)).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::Connected);
    assert_that!(s.view().current).is_equal_to(Some(ssid("Home")));
    assert_that!(rank(&s, "Home")).is_equal_to(Some(1));
}

#[test]
fn session_auth_failed_is_wrong_password_and_not_saved() {
    let mut s = session(&[]);
    s.event(scan(&["Cafe"]));
    s.request(connect("Cafe", Some("wrongpass")));
    s.event(Event::Associated);
    assert_that!(show(&s.event(Event::AuthFailed))).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::WrongPassword);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Cafe"), Failure::WrongPassword)));
    assert_that!(view.attempt).is_equal_to(None);
    assert_that!(view.rejected.is_empty()).is_true();
    assert_that!(s.known().is_empty()).is_true();
}

#[test]
fn session_auth_failed_on_known_marks_rejected_keeps_rank() {
    let mut s = session(&[("A", "passwordA"), ("B", "passwordB")]);
    s.tick_minute();
    let actions = s.event(scan(&["A", "B"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(B, passwordB, Wpa2)"]));
    assert_that!(refuse_stored(&mut s, &["A", "B"])).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.rejected.to_vec()).is_equal_to(vec![ssid("B")]);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("B"), Failure::WrongPassword)));
    assert_that!(rank(&s, "A")).is_equal_to(Some(1));
    assert_that!(rank(&s, "B")).is_equal_to(Some(2));
}

/// B then A known (A most recent); A refused, B joined as fallback.
fn fallback_to_b() -> Session {
    let mut s = session(&[("B", "passwordB"), ("A", "passwordA")]);
    s.tick_minute();
    s.event(scan(&["A", "B"]));
    refuse_stored(&mut s, &["A", "B"]);
    s
}

#[test]
fn session_rejected_known_is_not_chosen_again() {
    let mut s = fallback_to_b();
    let actions = s.event(scan(&["A", "B"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(B, passwordB, Wpa2)"]));
    assert_that!(s.view().attempt_id).is_equal_to(u32::from(REFUSALS_BEFORE_REJECT) + 1);
    s.event(Event::TimedOut);
    let actions = s.event(scan(&["A"]));
    assert_that!(show(&actions)).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::Offline);
}

#[test]
fn session_wrong_password_stays_visible_after_fallback_connects() {
    let mut s = fallback_to_b();
    s.event(scan(&["A", "B"]));
    assert_that!(joins(&mut s)).is_equal_to(expect(&[]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.current).is_equal_to(Some(ssid("B")));
    assert_that!(view.last_failure).is_equal_to(Some((ssid("A"), Failure::WrongPassword)));
}

#[test]
fn session_timeout_is_unreachable_then_reconnects_previous() {
    let mut s = connected_home();
    let actions = s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&actions))
        .is_equal_to(expect(&["Disconnect", "Connect(Cafe, passwordCafe, Wpa2)"]));
    assert_that!(show(&s.event(Event::TimedOut))).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Cafe"), Failure::Unreachable)));
    let actions = s.event(scan(&["Home", "Cafe"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2)"]));
    assert_that!(joins(&mut s)).is_equal_to(expect(&[]));
    let view = s.view();
    assert_that!(view.current).is_equal_to(Some(ssid("Home")));
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Cafe"), Failure::Unreachable)));
    assert_that!(s.known().find(&ssid("Cafe")).is_none()).is_true();
}

#[test]
fn session_cancel_while_connecting_disconnects_and_rescans() {
    let mut s = session(&[]);
    s.event(scan(&["Cafe"]));
    s.request(connect("Cafe", Some(PASS_CAFE)));
    let actions = s.request(Request::Cancel);
    assert_that!(show(&actions)).is_equal_to(expect(&["Disconnect", "StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.attempt).is_equal_to(None);
    assert_that!(view.scanning).is_true();
}

#[test]
fn session_late_dhcp_after_cancel_is_ignored_and_not_saved() {
    let mut s = session(&[]);
    s.event(scan(&["Cafe"]));
    s.request(connect("Cafe", Some(PASS_CAFE)));
    s.request(Request::Cancel);
    assert_that!(joins(&mut s)).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::AuthFailed))).is_equal_to(expect(&[]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.current).is_equal_to(None);
    assert_that!(view.last_failure).is_equal_to(None);
    assert_that!(s.known().is_empty()).is_true();
}

#[test]
fn session_cancel_while_connected_is_noop() {
    let mut s = connected_home();
    assert_that!(show(&s.request(Request::Cancel))).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::Connected);
    assert_that!(s.view().current).is_equal_to(Some(ssid("Home")));
}

#[test]
fn session_connect_while_connected_disconnects_then_connects() {
    let mut s = connected_home();
    let actions = s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&actions))
        .is_equal_to(expect(&["Disconnect", "Connect(Cafe, passwordCafe, Wpa2)"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connecting);
    assert_that!(view.current).is_equal_to(None);
    assert_that!(view.attempt).is_equal_to(Some(ssid("Cafe")));
    assert_that!(view.attempt_id).is_equal_to(2);
}

#[test]
fn session_forget_current_disconnects_and_saves() {
    let mut s = connected_home();
    let actions = s.request(Request::Forget(ssid("Home")));
    assert_that!(show(&actions)).is_equal_to(expect(&["Disconnect", "Save", "StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.current).is_equal_to(None);
    assert_that!(s.known().is_empty()).is_true();
}

#[test]
fn session_forget_other_saves_only() {
    let mut s = connected_home();
    s.request(connect("Cafe", Some(PASS_CAFE)));
    joins(&mut s);
    let actions = s.request(Request::Forget(ssid("Home")));
    assert_that!(show(&actions)).is_equal_to(expect(&["Save"]));
    assert_that!(s.view().state).is_equal_to(State::Connected);
    assert_that!(s.view().current).is_equal_to(Some(ssid("Cafe")));
    assert_that!(s.known().len()).is_equal_to(1);
    let actions = s.request(Request::Forget(ssid("Nowhere")));
    assert_that!(show(&actions)).is_equal_to(expect(&[]));
}

#[test]
fn session_dropped_while_connected_is_offline_and_rescans() {
    let mut s = connected_home();
    assert_that!(show(&s.event(Event::Dropped))).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Offline);
    assert_that!(view.current).is_equal_to(None);
    assert_that!(view.scanning).is_true();
}

#[test]
fn session_connect_absent_from_scan_scans_first() {
    let mut s = session(&[]);
    let actions = s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&actions)).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connecting);
    assert_that!(view.attempt).is_equal_to(Some(ssid("Cafe")));
    assert_that!(view.scanning).is_true();
    let actions = s.event(scan(&["Cafe"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
    assert_that!(s.view().attempt_id).is_equal_to(1);
}

#[test]
fn session_connect_absent_after_scan_is_unreachable() {
    let mut s = session(&[]);
    s.request(connect("Cafe", Some(PASS_CAFE)));
    let actions = s.event(scan(&["Other"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.attempt).is_equal_to(None);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Cafe"), Failure::Unreachable)));
}

#[test]
fn session_save_while_busy_is_deferred_until_idle() {
    let mut s = session(&[]);
    s.event(Event::Busy(true));
    assert_that!(manual_cafe(&mut s)).is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
    assert_that!(s.view().state).is_equal_to(State::Connected);
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&["Save"]));
    assert_that!(show(&s.event(Event::Busy(false)))).is_equal_to(expect(&[]));
}

#[test]
fn session_save_failed_is_retried_on_tick() {
    let mut s = session(&[]);
    manual_cafe(&mut s);
    assert_that!(show(&s.event(Event::SaveFailed))).is_equal_to(expect(&[]));
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&["Save"]));
    assert_that!(show(&s.event(Event::Saved))).is_equal_to(expect(&[]));
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
}

#[test]
fn session_not_storable_never_saves() {
    let mut s = Session::new(KnownNetworks::new(), false);
    assert_that!(manual_cafe(&mut s)).is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
    assert_that!(rank(&s, "Cafe")).is_equal_to(Some(1));
    s.event(Event::SaveFailed);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
    let actions = s.request(Request::Forget(ssid("Cafe")));
    assert_that!(show(&actions)).is_equal_to(expect(&["Disconnect", "StartScan"]));
}

#[test]
fn session_no_known_networks_tick_does_not_scan() {
    let mut s = session(&[]);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
    assert_that!(s.view().scanning).is_false();
}

#[test]
fn session_known_but_offline_tick_scans() {
    let mut s = session(&[("Home", PASS_HOME)]);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&["StartScan"]));
    assert_that!(s.view().scanning).is_true();
}

#[test]
fn session_connected_tick_does_not_scan() {
    let mut s = connected_home();
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
}

#[test]
fn session_connect_known_without_passphrase_uses_stored() {
    let mut s = session(&[("Cafe", PASS_CAFE), ("Home", PASS_HOME)]);
    let actions = s.request(connect("Cafe", None));
    assert_that!(show(&actions)).is_equal_to(expect(&["StartScan"]));
    let actions = s.event(scan(&["Home", "Cafe"]));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
    assert_that!(joins(&mut s)).is_equal_to(expect(&["Save"]));
    assert_that!(rank(&s, "Cafe")).is_equal_to(Some(3));
}

#[test]
fn session_connect_rejected_with_new_passphrase_replaces_on_success() {
    let mut s = session(&[("Home", "oldpassword")]);
    s.tick_minute();
    s.event(scan(&["Home"]));
    refuse_stored(&mut s, &["Home"]);
    assert_that!(show(&s.event(scan(&["Home"])))).is_equal_to(expect(&[]));
    let actions = s.request(connect("Home", Some("newpassword")));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, newpassword, Wpa2)"]));
    assert_that!(s.view().last_failure).is_equal_to(None);
    assert_that!(joins(&mut s)).is_equal_to(expect(&["Save"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Connected);
    assert_that!(view.rejected.is_empty()).is_true();
    let stored = s
        .known()
        .find(&ssid("Home"))
        .map(|k| k.passphrase.expose().to_owned());
    assert_that!(stored).is_equal_to(Some("newpassword".to_owned()));
}

#[test]
fn session_scan_failed_clears_scanning() {
    let mut s = session(&[]);
    assert_that!(show(&s.request(Request::Scan))).is_equal_to(expect(&["StartScan"]));
    assert_that!(s.view().scanning).is_true();
    assert_that!(show(&s.event(Event::ScanFailed))).is_equal_to(expect(&[]));
    assert_that!(s.view().scanning).is_false();
    assert_that!(s.view().state).is_equal_to(State::Offline);
}

#[test]
fn session_waiting_for_time_then_time_known_is_connected() {
    let mut s = connected_home();
    assert_that!(show(&s.event(Event::TimeUnknown))).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::WaitingForTime);
    assert_that!(show(&s.tick_minute())).is_equal_to(expect(&[]));
    assert_that!(show(&s.event(Event::TimeKnown))).is_equal_to(expect(&[]));
    assert_that!(s.view().state).is_equal_to(State::Connected);
}

#[test]
fn session_debug_never_prints_a_passphrase() {
    const SECRET: &str = "topsecret1";
    let request = format!("{:?}", connect("Cafe", Some(SECRET)));
    let action = format!(
        "{:?}",
        Action::Connect {
            ssid: ssid("Cafe"),
            passphrase: pass(SECRET),
            security: Security::Wpa2,
        }
    );
    for text in [&request, &action] {
        assert_that!(text.contains(SECRET)).is_false();
        assert_that!(text.contains("Cafe")).is_true();
    }
}

#[test]
fn session_known_seen_with_weaker_security_is_not_sent_the_stored_passphrase() {
    let mut list = KnownNetworks::new();
    list.remember(ssid("Home"), pass(PASS_HOME), Security::Wpa3);
    let mut s = Session::new(list, true);
    s.request(connect("Home", None));
    let mut seen = heapless::Vec::new();
    seen.push(Seen {
        ssid: ssid("Home"),
        rssi: -50,
        security: Security::Wpa2,
    })
    .unwrap();
    let actions = s.event(Event::ScanDone(seen));
    assert_that!(show(&actions)).is_equal_to(expect(&["StartScan"]));
    let view = s.view();
    assert_that!(view.state).is_equal_to(State::Unreachable);
    assert_that!(view.last_failure).is_equal_to(Some((ssid("Home"), Failure::Unreachable)));
}

#[test]
fn session_nearby_excludes_the_current_network() {
    let s = connected_home();
    let rows: Vec<String> = s
        .view()
        .nearby
        .iter()
        .map(|n| n.ssid.as_str().to_owned())
        .collect();
    assert_that!(rows).is_equal_to(vec!["Cafe".to_owned()]);
}

#[test]
fn session_duplicate_access_points_join_with_the_strongest_security() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.tick_minute();
    let mut seen = heapless::Vec::new();
    for security in [Security::Unsupported, Security::Wpa2Wpa3, Security::Wpa2] {
        seen.push(Seen {
            ssid: ssid("Home"),
            rssi: -50,
            security,
        })
        .unwrap();
    }
    let actions = s.event(Event::ScanDone(seen));
    assert_that!(show(&actions)).is_equal_to(expect(&["Connect(Home, passwordHome, Wpa2Wpa3)"]));
}

#[path = "session_failure_tests.rs"]
mod failure;

#[path = "session_away_tests.rs"]
mod away_tests;

#[path = "session_deaf_tests.rs"]
mod deaf_tests;

#[path = "session_power_tests.rs"]
mod power_tests;
