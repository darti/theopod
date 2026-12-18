//! Stored networks the last scan did not find (t-389).

use super::*;

fn away(s: &Session) -> Vec<String> {
    s.view()
        .away
        .iter()
        .map(|a| a.ssid.as_str().to_owned())
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn view_away_lists_known_absent_from_scan() {
    let mut s = session(&[("Home", PASS_HOME), ("Office", PASS_CAFE)]);
    s.request(Request::Scan);
    // Home is joined; Office is not around.
    s.event(scan(&["Home"]));
    joins(&mut s);
    assert_that!(away(&s)).is_equal_to(names(&["Office"]));
}

#[test]
fn view_away_empty_before_first_scan() {
    let mut s = session(&[("Home", PASS_HOME)]);
    assert_that!(away(&s)).is_empty();
    s.tick_minute();
    assert_that!(away(&s)).is_empty();
}

#[test]
fn view_away_excludes_networks_in_the_scan() {
    let mut s = session(&[("Home", PASS_HOME), ("Office", PASS_CAFE)]);
    s.request(Request::Scan);
    s.event(scan(&["Home", "Office"]));
    s.request(Request::Cancel);
    assert_that!(away(&s)).is_empty();
}

#[test]
fn view_away_excludes_the_tried_network() {
    let mut s = session(&[
        ("A", "passwordAAA"),
        ("B", "passwordBBB"),
        ("C", "passwordCCC"),
    ]);
    s.request(Request::Scan);
    s.event(scan(&[]));
    // B waits for a scan: it is being tried, so it is not listed away.
    s.request(connect("B", None));
    assert_that!(away(&s)).is_equal_to(names(&["C", "A"]));
}

#[test]
fn view_away_is_most_recent_first() {
    let mut s = session(&[
        ("A", "passwordAAA"),
        ("B", "passwordBBB"),
        ("C", "passwordCCC"),
    ]);
    s.request(Request::Scan);
    s.event(scan(&[]));
    assert_that!(away(&s)).is_equal_to(names(&["C", "B", "A"]));
}

#[test]
fn view_away_is_kept_while_rescanning_and_when_a_scan_fails() {
    let mut s = session(&[("A", "passwordAAA")]);
    s.request(Request::Scan);
    s.event(scan(&[]));
    s.request(Request::Scan);
    assert_that!(away(&s)).is_equal_to(names(&["A"]));
    s.event(Event::ScanFailed);
    assert_that!(away(&s)).is_equal_to(names(&["A"]));
}

#[test]
fn view_away_drops_a_forgotten_network() {
    let mut s = session(&[("A", "passwordAAA"), ("B", "passwordBBB")]);
    s.request(Request::Scan);
    s.event(scan(&[]));
    s.request(Request::Forget(ssid("A")));
    assert_that!(away(&s)).is_equal_to(names(&["B"]));
}

// Regression (t-389): a stored network seen only as an unsupported access
// point is in neither list (`nearby` drops it), so it must be away: the
// screen is the only place to forget it.
#[test]
fn view_away_includes_a_network_seen_with_unsupported_security() {
    let mut s = session(&[("A", "passwordAAA")]);
    let mut seen = heapless::Vec::new();
    seen.push(Seen {
        ssid: ssid("A"),
        rssi: -50,
        security: Security::Unsupported,
    })
    .unwrap();
    s.request(Request::Scan);
    s.event(Event::ScanDone(seen));
    assert_that!(away(&s)).is_equal_to(names(&["A"]));
}
