use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;
use crate::session::Failure;

/// Every session state and the banner it shows.
const LINKS: [(State, Link); 6] = [
    (State::Offline, Link::Offline),
    (State::Connecting, Link::Connecting),
    (State::Connected, Link::Online),
    (State::WaitingForTime, Link::Online),
    (State::WrongPassword, Link::Offline),
    (State::Unreachable, Link::Offline),
];

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).expect("valid test name")
}

fn view(state: State, attempt_id: u32, last_failure: Option<(&str, Failure)>) -> View {
    View {
        current: None,
        attempt: None,
        state,
        scanning: false,
        nearby: heapless::Vec::new(),
        away: heapless::Vec::new(),
        rejected: heapless::Vec::new(),
        last_failure: last_failure.map(|(name, why)| (ssid(name), why)),
        attempt_id,
    }
}

/// `(ssid, passphrase given)` of a `Connect`, `None` for anything else.
fn connect_of(request: Option<Request>) -> Option<(String, bool)> {
    match request? {
        Request::Connect { ssid, passphrase } => {
            Some((ssid.as_str().to_owned(), passphrase.is_some()))
        }
        _ => None,
    }
}

#[test]
fn link_each_state_maps_to_its_banner() {
    for (state, expected) in LINKS {
        assert_that!(link(state))
            .named(&format!("{state:?}"))
            .is_equal_to(expected);
    }
}

// Regression (t-342): the banner read the catalogue's status, so a pod
// joined without an SD card ("storage unavailable") showed Offline.
#[test]
fn link_connected_without_card_is_online() {
    assert_that!(link(State::Connected)).is_equal_to(Link::Online);
    assert_that!(link(State::WaitingForTime)).is_equal_to(Link::Online);
}

#[test]
fn connect_request_empty_password_uses_stored() {
    let request = connect_request("Maison", "");
    assert_that!(connect_of(request)).is_equal_to(Some(("Maison".to_owned(), false)));
}

#[test]
fn connect_request_valid_password_is_typed() {
    let request = connect_request("Maison", "theo1234");
    assert_that!(connect_of(request)).is_equal_to(Some(("Maison".to_owned(), true)));
}

#[test]
fn connect_request_short_password_is_ignored() {
    assert_that!(connect_request("Maison", "short")).is_none();
}

#[test]
fn connect_request_invalid_ssid_is_ignored() {
    assert_that!(connect_request("", "theo1234")).is_none();
    let long = "x".repeat(33);
    assert_that!(connect_request(&long, "")).is_none();
}

#[test]
fn row_key_same_ssid_is_stable_and_names_differ() {
    assert_that!(row_key("Maison")).is_equal_to(row_key("Maison"));
    assert_that!(row_key("Maison")).is_not_equal_to(row_key("Mamie"));
    assert_that!(row_key("")).is_equal_to(0);
}

#[test]
fn held_unchanged_view_is_not_pushed_again() {
    let mut held = Held::new(10);
    let first = held.next(view(State::Offline, 0, None), 0).cloned();
    assert_that!(first).is_equal_to(Some(view(State::Offline, 0, None)));

    assert_that!(held.next(view(State::Offline, 0, None), 0)).is_none();
}

// Regression (t-342): an automatic attempt published while the screen's
// `Connect` waited in the queue read as that attempt's outcome: a new id
// beside the old failure reopened the keyboard ("false reopen").
#[test]
fn held_view_before_ticket_handled_is_not_pushed() {
    let mut held = Held::new(10);
    let failed = view(
        State::WrongPassword,
        4,
        Some(("Maison", Failure::WrongPassword)),
    );
    let _ = held.next(failed, 2);
    held.sent(3);

    let automatic = view(
        State::Connecting,
        5,
        Some(("Maison", Failure::WrongPassword)),
    );
    assert_that!(held.next(automatic, 2)).is_none();
}

#[test]
fn held_ticket_handled_pushes_latest_view() {
    let mut held = Held::new(10);
    let _ = held.next(view(State::Offline, 4, None), 2);
    held.sent(3);
    let _ = held.next(view(State::Connecting, 5, None), 2);

    let mine = view(State::Connecting, 6, None);
    assert_that!(held.next(mine.clone(), 3).cloned()).is_equal_to(Some(mine));
}

#[test]
fn held_cancel_releases_the_view() {
    let mut held = Held::new(10);
    let _ = held.next(view(State::Offline, 4, None), 2);
    held.sent(3);
    held.release();

    let latest = view(State::Connecting, 5, None);
    assert_that!(held.next(latest.clone(), 2).cloned()).is_equal_to(Some(latest));
}

#[test]
fn held_wait_ends_after_max_pushes() {
    let mut held = Held::new(2);
    let _ = held.next(view(State::Offline, 4, None), 2);
    held.sent(3);
    let latest = view(State::Connecting, 5, None);
    assert_that!(held.next(latest.clone(), 2)).is_none();
    assert_that!(held.next(latest.clone(), 2)).is_none();

    assert_that!(held.next(latest.clone(), 2).cloned()).is_equal_to(Some(latest));
}

#[test]
fn held_ticket_handled_across_wrap_releases() {
    let mut held = Held::new(10);
    let _ = held.next(view(State::Offline, 4, None), u32::MAX - 1);
    held.sent(u32::MAX);
    let latest = view(State::Connecting, 5, None);

    assert_that!(held.next(latest.clone(), 1).cloned()).is_equal_to(Some(latest));
}

fn nearby(name: &str, security: Security, known: bool, bars: u8) -> Nearby {
    Nearby {
        ssid: ssid(name),
        security,
        known,
        bars,
    }
}

#[test]
fn shown_waiting_for_time_is_connected() {
    let view = view(State::WaitingForTime, 0, None);
    assert_that!(Shown::of(&view).state).is_equal_to(Shade::Connected);
}

#[test]
fn shown_each_state_maps_to_its_shade() {
    let shades = [
        (State::Offline, Shade::Offline),
        (State::Connecting, Shade::Connecting),
        (State::Connected, Shade::Connected),
        (State::WrongPassword, Shade::WrongPassword),
        (State::Unreachable, Shade::Unreachable),
    ];
    for (state, expected) in shades {
        let view = view(state, 0, None);
        assert_that!(Shown::of(&view).state)
            .named(&format!("{state:?}"))
            .is_equal_to(expected);
    }
}

#[test]
fn shown_without_failure_is_empty_and_offline() {
    let view = view(State::Connected, 0, None);
    let shown = Shown::of(&view);
    assert_that!(shown.failed_ssid).is_equal_to("");
    assert_that!(shown.failure).is_equal_to(Shade::Offline);
}

#[test]
fn shown_failure_names_its_network_and_reason() {
    let refused = view(State::Offline, 0, Some(("Maison", Failure::WrongPassword)));
    let lost = view(State::Offline, 0, Some(("Mamie", Failure::Unreachable)));
    let (refused, lost) = (Shown::of(&refused), Shown::of(&lost));
    assert_that!((refused.failed_ssid, refused.failure))
        .is_equal_to(("Maison", Shade::WrongPassword));
    assert_that!((lost.failed_ssid, lost.failure)).is_equal_to(("Mamie", Shade::Unreachable));
}

#[test]
fn shown_names_current_and_attempt_or_empty() {
    let mut joined = view(State::Connecting, 0, None);
    joined.current = Some(ssid("Maison"));
    joined.attempt = Some(ssid("Gare"));
    let none = view(State::Offline, 0, None);
    let shown = Shown::of(&joined);
    assert_that!((shown.current, shown.attempt)).is_equal_to(("Maison", "Gare"));
    let shown = Shown::of(&none);
    assert_that!((shown.current, shown.attempt)).is_equal_to(("", ""));
}

#[test]
fn shown_attempt_id_saturates_to_slint_int() {
    let small = view(State::Offline, 7, None);
    let large = view(State::Offline, u32::MAX, None);
    assert_that!(Shown::of(&small).attempt_id).is_equal_to(7);
    assert_that!(Shown::of(&large).attempt_id).is_equal_to(i32::MAX);
}

#[test]
fn shown_rows_flag_secured_known_and_rejected() {
    let mut view = view(State::Offline, 0, None);
    view.scanning = true;
    let _ = view.nearby.push(nearby("Maison", Security::Wpa2, true, 3));
    let _ = view.nearby.push(nearby("Cafe", Security::Open, false, 1));
    let _ = view.rejected.push(ssid("Maison"));
    let shown = Shown::of(&view);

    assert_that!(shown.scanning).is_true();
    assert_that!(shown.rows.as_slice()).is_equal_to(
        [
            Row {
                ssid: "Maison",
                secured: true,
                known: true,
                rejected: true,
                bars: 3,
            },
            Row {
                ssid: "Cafe",
                secured: false,
                known: false,
                rejected: false,
                bars: 1,
            },
        ]
        .as_slice(),
    );
}

#[test]
fn shown_away_rows_follow_nearby_with_zero_bars() {
    let mut view = view(State::Offline, 0, None);
    let _ = view.nearby.push(nearby("Cafe", Security::Open, false, 2));
    let _ = view.away.push(Away {
        ssid: ssid("Bureau"),
        security: Security::Wpa2,
    });
    let _ = view.away.push(Away {
        ssid: ssid("Gare"),
        security: Security::Open,
    });
    let _ = view.rejected.push(ssid("Gare"));
    let shown = Shown::of(&view);

    let rows: Vec<(&str, bool, bool, bool, i32)> = shown
        .rows
        .iter()
        .map(|r| (r.ssid, r.secured, r.known, r.rejected, r.bars))
        .collect();
    assert_that!(rows).is_equal_to(vec![
        ("Cafe", false, false, false, 2),
        ("Bureau", true, true, false, 0),
        ("Gare", false, true, true, 0),
    ]);
}

#[test]
fn shown_rows_hold_a_full_nearby_list_and_every_stored_network() {
    let mut view = view(State::Offline, 0, None);
    for i in 0..MAX_NEARBY {
        let _ = view
            .nearby
            .push(nearby(&format!("N{i}"), Security::Open, false, 1));
    }
    for i in 0..MAX_KNOWN {
        let _ = view.away.push(Away {
            ssid: ssid(&format!("K{i}")),
            security: Security::Wpa2,
        });
    }
    assert_that!(Shown::of(&view).rows.len()).is_equal_to(MAX_NEARBY + MAX_KNOWN);
}
