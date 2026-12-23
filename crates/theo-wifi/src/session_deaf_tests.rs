//! A radio that stops hearing anything is restarted (t-453).

use super::*;

/// Home dropped, then `empty` scans that find nothing, the last's actions.
fn deaf_after_drop(empty: usize) -> Vec<String> {
    deaf_after_drop_hearing(empty, &[])
}

/// Home dropped, then `scans` scans hearing only `heard`, the last's actions.
fn deaf_after_drop_hearing(scans: usize, heard: &[&str]) -> Vec<String> {
    let mut s = connected_home();
    assert_that!(show(&s.event(Event::Dropped))).is_equal_to(expect(&["StartScan"]));
    let mut last = Vec::new();
    for _ in 0..scans {
        last = show(&s.event(scan(heard)));
        s.tick_minute();
    }
    last
}

// Regression (t-453): after a drop the radio heard no network, its own
// included, for 16 scans in a row; the session kept scanning a deaf radio.
#[test]
fn session_deaf_radio_restarted_after_three_empty_scans() {
    assert_that!(deaf_after_drop(usize::from(DEAF_SCANS)))
        .is_equal_to(expect(&["RestartRadio", "StartScan"]));
}

#[test]
fn session_deaf_radio_two_empty_scans_no_restart() {
    assert_that!(deaf_after_drop(usize::from(DEAF_SCANS) - 1)).is_equal_to(expect(&[]));
}

#[test]
fn session_deaf_radio_count_restarts_after_restart() {
    let mut s = session(&[("Home", PASS_HOME)]);
    let mut restarts = 0;
    for _ in 0..2 * DEAF_SCANS {
        s.tick_minute();
        let actions = show(&s.event(scan(&[])));
        restarts += actions.iter().filter(|a| *a == "RestartRadio").count();
    }
    assert_that!(restarts).is_equal_to(2);
}

// Regression (t-464): after a drop the half-deaf radio heard a few distant
// networks but not its own at -47 dBm for 7 minutes; a scan that heard
// anything reset the count, so the radio was never restarted.
#[test]
fn session_deaf_radio_restarted_after_three_scans_without_known_network() {
    assert_that!(deaf_after_drop_hearing(
        usize::from(DEAF_SCANS),
        &["Cafe", "Shop"]
    ))
    .is_equal_to(expect(&["RestartRadio", "StartScan"]));
}

#[test]
fn session_deaf_radio_strangers_without_known_networks_no_restart() {
    let mut s = session(&[]);
    let mut actions = Vec::new();
    for _ in 0..2 * DEAF_SCANS {
        s.request(Request::Scan);
        actions.extend(show(&s.event(scan(&["Cafe"]))));
    }
    assert_that!(actions).does_not_contain("RestartRadio".to_string());
}

#[test]
fn session_deaf_radio_heard_network_resets_count() {
    let mut s = session(&[("Home", PASS_HOME)]);
    for _ in 0..DEAF_SCANS - 1 {
        s.event(scan(&[]));
    }
    s.event(scan(&["Home"]));
    for _ in 0..DEAF_SCANS - 1 {
        let actions = show(&s.event(scan(&[])));
        assert_that!(actions.contains(&"RestartRadio".to_owned())).is_false();
    }
}

#[test]
fn session_deaf_radio_failed_scans_count_as_empty() {
    let mut s = session(&[("Home", PASS_HOME)]);
    s.event(Event::ScanFailed);
    s.event(scan(&[]));
    assert_that!(show(&s.event(Event::ScanFailed)))
        .is_equal_to(expect(&["RestartRadio", "StartScan"]));
}

#[test]
fn session_deaf_radio_manual_attempt_restart_comes_before_rescan() {
    let mut s = session(&[]);
    s.request(connect("Cafe", Some(PASS_CAFE)));
    for _ in 0..DEAF_SCANS - 1 {
        s.event(scan(&[]));
    }
    s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&s.event(scan(&[])))).is_equal_to(expect(&["RestartRadio", "StartScan"]));
}

#[test]
fn session_deaf_radio_failed_scans_while_connected_no_restart() {
    let mut s = connected_home();
    let mut actions = Vec::new();
    for _ in 0..DEAF_SCANS {
        s.request(Request::Scan);
        actions.extend(show(&s.event(Event::ScanFailed)));
    }
    assert_that!(actions).does_not_contain("RestartRadio".to_string());
}

#[test]
fn session_deaf_radio_join_resets_count() {
    let mut s = session(&[]);
    for _ in 0..DEAF_SCANS - 1 {
        s.request(Request::Scan);
        s.event(scan(&[]));
    }
    s.request(connect("Cafe", Some(PASS_CAFE)));
    s.event(scan(&["Cafe"]));
    s.event(Event::Associated);
    s.event(Event::DhcpUp);
    s.event(Event::Dropped);
    let mut actions = Vec::new();
    for _ in 0..DEAF_SCANS - 1 {
        actions.extend(show(&s.event(scan(&[]))));
        s.tick_minute();
    }
    assert_that!(actions).does_not_contain("RestartRadio".to_string());
}

/// Restarts over `scans` scans hearing only `heard`, a tick after each.
fn restarts(s: &mut Session, scans: u8, heard: &[&str]) -> usize {
    let mut restarts = 0;
    for _ in 0..scans {
        let actions = show(&s.event(scan(heard)));
        restarts += actions.iter().filter(|a| *a == "RestartRadio").count();
        s.tick_minute();
    }
    restarts
}

// Regression (t-464): away from home, stored networks out of range, scans
// hearing only strangers would restart a healthy radio every three minutes.
#[test]
fn session_deaf_radio_strangers_from_boot_no_restart() {
    let mut s = session(&[("Home", PASS_HOME)]);
    assert_that!(restarts(&mut s, 4 * DEAF_SCANS, &["Cafe"])).is_equal_to(0);
}

#[test]
fn session_deaf_radio_strangers_after_drop_restart_once() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    assert_that!(restarts(&mut s, 4 * DEAF_SCANS, &["Cafe"])).is_equal_to(1);
}

#[test]
fn session_deaf_radio_stored_network_heard_rearms_strangers() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    restarts(&mut s, DEAF_SCANS, &["Cafe"]);
    s.event(scan(&["Home"]));
    s.event(Event::TimedOut);
    assert_that!(restarts(&mut s, DEAF_SCANS, &["Cafe"])).is_equal_to(1);
}

#[test]
fn session_deaf_radio_strangers_while_connected_no_restart() {
    let mut s = connected_home();
    let mut actions = Vec::new();
    for _ in 0..DEAF_SCANS {
        s.request(Request::Scan);
        actions.extend(show(&s.event(scan(&["Cafe"]))));
    }
    assert_that!(actions).does_not_contain("RestartRadio".to_owned());
}

// Review (t-464): a typed attempt on a new network, stored ones out of
// range, found its target on the third scan: the radio restarted under the
// join and a scan ran beside it.
#[test]
fn session_deaf_radio_attempt_target_heard_no_restart() {
    let mut s = connected_home();
    s.event(Event::Dropped);
    for _ in 0..DEAF_SCANS - 1 {
        s.event(scan(&["Shop"]));
    }
    s.request(connect("Cafe", Some(PASS_CAFE)));
    assert_that!(show(&s.event(scan(&["Cafe"]))))
        .is_equal_to(expect(&["Connect(Cafe, passwordCafe, Wpa2)"]));
}

#[test]
fn session_deaf_radio_scans_during_join_no_restart() {
    let mut s = session(&[]);
    s.request(connect("Cafe", Some(PASS_CAFE)));
    s.event(scan(&["Cafe"]));
    let mut actions = Vec::new();
    for _ in 0..DEAF_SCANS {
        s.request(Request::Scan);
        actions.extend(show(&s.event(scan(&[]))));
    }
    assert_that!(actions).does_not_contain("RestartRadio".to_owned());
}
