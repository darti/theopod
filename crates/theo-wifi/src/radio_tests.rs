use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;

/// Every tag and the security it maps to.
const SECURITY_TABLE: [(AuthTag, Security); 10] = [
    (AuthTag::Open, Security::Open),
    (AuthTag::Wpa2, Security::Wpa2),
    (AuthTag::WpaWpa2, Security::Wpa2),
    (AuthTag::Wpa2Wpa3, Security::Wpa2Wpa3),
    (AuthTag::Wpa3, Security::Wpa3),
    (AuthTag::Wpa, Security::Unsupported),
    (AuthTag::Wep, Security::Unsupported),
    (AuthTag::Wapi, Security::Unsupported),
    (AuthTag::Enterprise, Security::Unsupported),
    (AuthTag::Unknown, Security::Unsupported),
];

/// Disconnect reasons the driver reports for a refused passphrase.
const WRONG_PASSWORD: [u16; 3] = [15, 202, 204];

/// Reasons that say nothing about the passphrase.
const UNREACHABLE: [u16; 12] = [0, 1, 2, 8, 14, 23, 39, 200, 201, 203, 205, 211];

fn raw(ssid: &[u8], rssi: i8) -> RawAp<'_> {
    RawAp {
        ssid,
        rssi,
        auth: AuthTag::Wpa2,
    }
}

fn names(seen: &[Seen]) -> Vec<String> {
    seen.iter().map(|s| s.ssid.as_str().to_owned()).collect()
}

#[test]
fn radio_security_maps_every_auth_tag() {
    for (tag, expected) in SECURITY_TABLE {
        assert_that!(security(tag))
            .named(&format!("{tag:?}"))
            .is_equal_to(expected);
    }
}

#[test]
fn radio_wrong_password_reasons_are_wrong_password() {
    for reason in WRONG_PASSWORD {
        assert_that!(disconnect_failure(reason))
            .named(&format!("reason {reason}"))
            .is_equal_to(Failure::WrongPassword);
    }
}

#[test]
fn radio_other_reasons_are_unreachable() {
    for reason in UNREACHABLE {
        assert_that!(disconnect_failure(reason))
            .named(&format!("reason {reason}"))
            .is_equal_to(Failure::Unreachable);
    }
}

#[test]
fn radio_scan_results_drop_hidden_and_invalid_utf8() {
    let scan = [
        raw(b"Maison", -50),
        raw(b"", -40),
        raw(&[0xC3, 0x28], -45),
        raw("Café".as_bytes(), -70),
    ];
    let seen = scan_results(scan);
    assert_that!(names(&seen)).is_equal_to(vec!["Maison".to_owned(), "Café".to_owned()]);
    assert_that!(seen[1].clone()).is_equal_to(Seen {
        ssid: Ssid::new("Café").unwrap(),
        rssi: -70,
        security: Security::Wpa2,
    });
}

#[test]
fn radio_scan_results_keep_32_strongest() {
    // 40 access points, -100 dBm (weakest) first up to -61 dBm.
    let labels: Vec<String> = (0..40).map(|i| format!("AP{i:02}")).collect();
    let scan: Vec<RawAp<'_>> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| raw(label.as_bytes(), -100 + i as i8))
        .collect();
    let seen = scan_results(scan);
    let expected: Vec<String> = (8..40).rev().map(|i| format!("AP{i:02}")).collect();
    assert_that!(names(&seen)).is_equal_to(expected);
    assert_that!(seen.len()).is_equal_to(MAX_SEEN);
}
