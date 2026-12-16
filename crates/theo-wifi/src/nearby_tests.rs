use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;
use crate::credentials::Passphrase;

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).unwrap()
}

fn seen(name: &str, rssi: i8, security: Security) -> Seen {
    Seen {
        ssid: ssid(name),
        rssi,
        security,
    }
}

fn names(rows: &[Nearby]) -> Vec<String> {
    rows.iter().map(|r| r.ssid.as_str().to_owned()).collect()
}

fn known(list: &[&str]) -> KnownNetworks {
    let mut known = KnownNetworks::new();
    for name in list {
        known.remember(ssid(name), Passphrase::OPEN, Security::Open);
    }
    known
}

#[test]
fn nearby_duplicate_ssid_keeps_strongest() {
    let scan = [
        seen("X", -80, Security::Wpa2),
        seen("X", -50, Security::Wpa2),
    ];
    let rows = nearby(&scan, &KnownNetworks::new(), None);
    assert_that!(names(&rows)).is_equal_to(vec!["X".to_owned()]);
    assert_that!(rows[0].bars).is_equal_to(3);
}

#[test]
fn nearby_excludes_current_and_unsupported() {
    let scan = [
        seen("Cur", -40, Security::Wpa2),
        seen("Ent", -40, Security::Unsupported),
        seen("Ok", -70, Security::Wpa3),
    ];
    let rows = nearby(&scan, &KnownNetworks::new(), Some(&ssid("Cur")));
    assert_that!(names(&rows)).is_equal_to(vec!["Ok".to_owned()]);
}

#[test]
fn nearby_known_first_then_by_rssi() {
    let scan = [
        seen("far", -85, Security::Wpa2),
        seen("near", -40, Security::Wpa2),
        seen("kfar", -80, Security::Wpa2),
        seen("knear", -55, Security::Wpa2),
    ];
    let rows = nearby(&scan, &known(&["kfar", "knear"]), None);
    assert_that!(names(&rows)).is_equal_to(
        ["knear", "kfar", "near", "far"]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>(),
    );
    assert_that!(rows[0].known).is_true();
    assert_that!(rows[2].known).is_false();
}

#[test]
fn nearby_more_than_12_is_capped_to_strongest() {
    let scan: Vec<Seen> = (0..15)
        .map(|i| seen(&format!("n{i:02}"), -40 - i as i8, Security::Wpa2))
        .collect();
    let rows = nearby(&scan, &KnownNetworks::new(), None);
    let want: Vec<String> = (0..12).map(|i| format!("n{i:02}")).collect();
    assert_that!(names(&rows)).is_equal_to(want);
}

#[test]
fn nearby_more_than_12_keeps_known_over_stronger_unknown() {
    let mut scan: Vec<Seen> = (0..12)
        .map(|i| seen(&format!("n{i:02}"), -40, Security::Wpa2))
        .collect();
    scan.push(seen("home", -90, Security::Wpa2));
    let rows = nearby(&scan, &known(&["home"]), None);
    assert_that!(rows.len()).is_equal_to(12);
    assert_that!(rows[0].ssid.as_str()).is_equal_to("home");
}

#[test]
fn nearby_bars_follow_rssi() {
    for (rssi, want) in [(-50, 3), (-60, 3), (-61, 2), (-70, 2), (-71, 1)] {
        assert_that!(bars(rssi))
            .named(&format!("{rssi}"))
            .is_equal_to(want);
    }
}

#[test]
fn nearby_equal_rssi_duplicate_keeps_one() {
    let scan = [
        seen("X", -55, Security::Wpa2),
        seen("X", -55, Security::Wpa2),
    ];
    let rows = nearby(&scan, &KnownNetworks::new(), None);
    assert_that!(names(&rows)).is_equal_to(vec!["X".to_owned()]);
}
