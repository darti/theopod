use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;

fn ssid(name: &str) -> Ssid {
    Ssid::new(name).unwrap()
}

fn pass(text: &str) -> Passphrase {
    Passphrase::new(text).unwrap()
}

fn seen(name: &str, security: Security) -> Seen {
    Seen {
        ssid: ssid(name),
        rssi: -50,
        security,
    }
}

fn names(list: &KnownNetworks) -> Vec<String> {
    list.iter().map(|k| k.ssid.as_str().to_owned()).collect()
}

fn two(first: Security, second: Security) -> KnownNetworks {
    let mut list = KnownNetworks::new();
    list.remember(ssid("A"), pass("passwordA"), first);
    list.remember(ssid("B"), pass("passwordB"), second);
    list
}

#[test]
fn known_network_debug_hides_the_secret() {
    let mut list = KnownNetworks::new();
    list.remember(ssid("Home"), pass("supersecret"), Security::Wpa2);
    let text = format!("{list:?}");
    assert_that!(text.contains("supersecret")).is_false();
    assert_that!(text.contains("Home")).is_true();
}

#[test]
fn known_remember_sixth_evicts_least_recent() {
    let mut list = KnownNetworks::new();
    for i in 0..6 {
        list.remember(ssid(&format!("n{i}")), pass("password1"), Security::Wpa2);
    }
    assert_that!(list.len()).is_equal_to(5);
    assert_that!(list.find(&ssid("n0")).is_none()).is_true();
    assert_that!(names(&list)).is_equal_to(
        vec!["n1", "n2", "n3", "n4", "n5"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>(),
    );
}

#[test]
fn known_remember_existing_replaces_passphrase_and_raises_rank() {
    let mut list = two(Security::Wpa2, Security::Wpa2);
    list.remember(ssid("A"), pass("newpassword"), Security::Wpa2);
    let a = list.find(&ssid("A")).unwrap();
    let b = list.find(&ssid("B")).unwrap();
    assert_that!(a.passphrase.expose()).is_equal_to("newpassword");
    assert_that!(a.rank > b.rank).is_true();
    assert_that!(list.len()).is_equal_to(2);
}

#[test]
fn known_remember_at_rank_max_renumbers_and_keeps_order() {
    let mut list = KnownNetworks::new();
    list.entries
        .push(KnownNetwork {
            ssid: ssid("A"),
            passphrase: pass("passwordA"),
            security: Security::Wpa2,
            rank: u32::MAX - 1,
        })
        .unwrap();
    list.entries
        .push(KnownNetwork {
            ssid: ssid("B"),
            passphrase: pass("passwordB"),
            security: Security::Wpa2,
            rank: u32::MAX,
        })
        .unwrap();
    list.remember(ssid("C"), pass("passwordC"), Security::Wpa2);
    let ranks: Vec<u32> = list.iter().map(|k| k.rank).collect();
    assert_that!(ranks).is_equal_to(vec![1, 2, 3]);
    assert_that!(names(&list)).is_equal_to(vec!["A".to_owned(), "B".to_owned(), "C".to_owned()]);
}

#[test]
fn known_from_entries_renumbers_by_stored_order() {
    let list = KnownNetworks::from_entries([
        (ssid("A"), Passphrase::OPEN, Security::Open),
        (ssid("B"), pass("passwordB"), Security::Wpa2),
    ]);
    let ranks: Vec<u32> = list.iter().map(|k| k.rank).collect();
    assert_that!(ranks).is_equal_to(vec![1, 2]);
}

#[test]
fn known_forget_unknown_returns_false() {
    let mut list = two(Security::Wpa2, Security::Wpa2);
    assert_that!(list.forget(&ssid("Z"))).is_false();
    assert_that!(list.len()).is_equal_to(2);
}

#[test]
fn known_forget_known_returns_true_and_removes() {
    let mut list = two(Security::Wpa2, Security::Wpa2);
    assert_that!(list.forget(&ssid("A"))).is_true();
    assert_that!(names(&list)).is_equal_to(vec!["B".to_owned()]);
}

#[test]
fn known_choose_prefers_most_recent_in_range() {
    let list = two(Security::Wpa2, Security::Wpa2);
    let scan = [seen("A", Security::Wpa2), seen("B", Security::Wpa2)];
    assert_that!(list.choose(&scan, &[]).map(|k| k.ssid.as_str())).is_equal_to(Some("B"));
}

#[test]
fn known_choose_skips_listed_network() {
    let list = two(Security::Wpa2, Security::Wpa2);
    let scan = [seen("A", Security::Wpa2), seen("B", Security::Wpa2)];
    assert_that!(list.choose(&scan, &[ssid("B")]).map(|k| k.ssid.as_str())).is_equal_to(Some("A"));
}

#[test]
fn known_choose_refuses_weaker_security_than_stored() {
    let list = two(Security::Wpa2, Security::Wpa2);
    let scan = [seen("B", Security::Open)];
    assert_that!(list.choose(&scan, &[]).map(|k| k.ssid.as_str())).is_equal_to(None);
}

#[test]
fn known_choose_none_in_range_is_none() {
    let list = two(Security::Wpa2, Security::Wpa2);
    let scan = [seen("Z", Security::Wpa2)];
    assert_that!(list.choose(&scan, &[]).map(|k| k.ssid.as_str())).is_equal_to(None);
}

#[test]
fn known_security_strength_orders_the_modes() {
    for (security, want) in [
        (Security::Open, 0),
        (Security::Wpa2, 1),
        (Security::Wpa2Wpa3, 2),
        (Security::Wpa3, 2),
    ] {
        assert_that!(security.strength()).is_equal_to(want);
    }
}

#[test]
fn known_choose_unsupported_seen_is_none() {
    let list = two(Security::Open, Security::Open);
    let scan = [
        seen("A", Security::Unsupported),
        seen("B", Security::Unsupported),
    ];
    assert_that!(list.choose(&scan, &[]).map(|k| k.ssid.as_str())).is_equal_to(None);
}

#[test]
fn known_from_entries_more_than_five_keeps_first_five() {
    let list = KnownNetworks::from_entries(
        (0..7).map(|i| (ssid(&format!("n{i}")), Passphrase::OPEN, Security::Open)),
    );
    let ranks: Vec<u32> = list.iter().map(|k| k.rank).collect();
    assert_that!(ranks).is_equal_to(vec![1, 2, 3, 4, 5]);
    assert_that!(names(&list).last().cloned()).is_equal_to(Some("n4".to_owned()));
}
