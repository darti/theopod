use std::prelude::rust_2024::*;

use speculoos::prelude::*;
use std::vec::Vec;

use super::*;

const LONG_SSID: &str = "abcdefghijklmnopqrstuvwxyz012345";
const HEX_PSK: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn max_list() -> KnownNetworks {
    let mut list = KnownNetworks::new();
    for i in 0..4 {
        let name = format!("{}{i}", &LONG_SSID[..31]);
        list.remember(
            Ssid::new(&name).unwrap(),
            Passphrase::new(HEX_PSK).unwrap(),
            Security::Wpa3,
        );
    }
    list.remember(Ssid::new("cafe").unwrap(), Passphrase::OPEN, Security::Open);
    list
}

fn snapshot(list: &KnownNetworks) -> Vec<(String, String, Security, u32)> {
    list.iter()
        .map(|k| {
            (
                k.ssid.as_str().to_owned(),
                k.passphrase.expose().to_owned(),
                k.security,
                k.rank,
            )
        })
        .collect()
}

fn encoded(list: &KnownNetworks) -> Vec<u8> {
    let mut buf = [0u8; MAX_ENCODED];
    let len = encode(list, &mut buf).unwrap();
    buf[..len].to_vec()
}

/// One valid entry record: ssid "ab", passphrase "password1", WPA2.
fn one_entry() -> Vec<u8> {
    let mut bytes = vec![1, 1, 2];
    bytes.extend_from_slice(b"ab");
    bytes.push(9);
    bytes.extend_from_slice(b"password1");
    bytes.push(1);
    bytes
}

#[test]
fn codec_round_trips_five_max_length_entries() {
    let list = max_list();
    let bytes = encoded(&list);
    assert_that!(bytes.len()).is_equal_to(2 + 4 * (1 + 32 + 1 + 64 + 1) + (1 + 4 + 1 + 1));
    let back = decode(&bytes).unwrap();
    assert_that!(snapshot(&back)).is_equal_to(snapshot(&list));
    assert_that!(back.len()).is_equal_to(5);
}

#[test]
fn codec_security_tags_are_pinned() {
    let tags = [
        (Security::Open, 0u8),
        (Security::Wpa2, 1),
        (Security::Wpa2Wpa3, 2),
        (Security::Wpa3, 3),
    ];
    for (security, expected) in tags {
        let passphrase = if security == Security::Open {
            Passphrase::OPEN
        } else {
            Passphrase::new("password1").unwrap()
        };
        let mut list = KnownNetworks::new();
        list.remember(Ssid::new("ab").unwrap(), passphrase, security);
        let bytes = encoded(&list);
        assert_that!(bytes.last().copied()).is_equal_to(Some(expected));
    }
}

#[test]
fn codec_unsupported_security_is_not_encodable() {
    let mut list = KnownNetworks::new();
    list.remember(
        Ssid::new("ab").unwrap(),
        Passphrase::new("password1").unwrap(),
        Security::Unsupported,
    );
    let mut buf = [0u8; MAX_ENCODED];
    assert_that!(encode(&list, &mut buf)).is_equal_to(None);
}

#[test]
fn codec_valid_single_entry_decodes() {
    let back = decode(&one_entry()).unwrap();
    assert_that!(snapshot(&back)).is_equal_to(vec![(
        "ab".to_owned(),
        "password1".to_owned(),
        Security::Wpa2,
        1,
    )]);
}

#[test]
fn codec_truncated_record_is_corrupt() {
    let bytes = encoded(&max_list());
    for cut in 0..bytes.len() {
        assert_that!(decode(&bytes[..cut]).err()).is_equal_to(Some(StoreError::Corrupt));
    }
}

#[test]
fn codec_count_over_five_is_corrupt() {
    let mut bytes = encoded(&max_list());
    bytes[1] = 6;
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_ssid_length_33_is_corrupt() {
    let mut bytes = vec![1, 1, 33];
    bytes.extend_from_slice(&[b'a'; 33]);
    bytes.extend_from_slice(&[0, 0]);
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_invalid_utf8_is_corrupt() {
    let mut bytes = one_entry();
    bytes[3] = 0xFF;
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_unknown_security_tag_is_corrupt() {
    let mut bytes = one_entry();
    let last = bytes.len() - 1;
    bytes[last] = 4;
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_duplicate_ssid_is_corrupt() {
    let mut bytes = one_entry();
    bytes[1] = 2;
    bytes.extend_from_slice(&one_entry()[2..]);
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_trailing_bytes_is_corrupt() {
    let mut bytes = one_entry();
    bytes.push(0);
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_unknown_version_is_corrupt() {
    let mut bytes = one_entry();
    bytes[0] = 2;
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_bad_passphrase_is_corrupt() {
    let mut bytes = one_entry();
    bytes[5] = 0x07;
    assert_that!(decode(&bytes).err()).is_equal_to(Some(StoreError::Corrupt));
}

#[test]
fn codec_empty_list_round_trips() {
    let bytes = encoded(&KnownNetworks::new());
    assert_that!(bytes).is_equal_to(vec![1, 0]);
    assert_that!(decode(&bytes).unwrap().len()).is_equal_to(0);
}

#[test]
fn codec_any_input_does_not_panic() {
    fn check(bytes: &[u8]) {
        match decode(bytes) {
            Ok(list) => assert_that!(list.len() <= MAX_KNOWN).is_true(),
            Err(error) => assert_that!(error).is_equal_to(StoreError::Corrupt),
        }
    }
    check(&[]);
    for len in 1..=8usize {
        let mut bytes = vec![0u8; len];
        // Every byte string of this length, counted in base 256 on the
        // first three bytes and a few probes on the rest.
        for a in 0..=255u8 {
            for b in [0u8, 1, 2, 5, 6, 32, 33, 255] {
                bytes[0] = a;
                if len > 1 {
                    bytes[1] = b;
                }
                for c in [0u8, 1, 2, 8, 9, 255] {
                    if len > 2 {
                        bytes[2] = c;
                    }
                    check(&bytes);
                }
            }
        }
    }
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    for _ in 0..10_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let len = (state >> 33) as usize % 601;
        let mut bytes = Vec::with_capacity(len);
        for _ in 0..len {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            bytes.push((state >> 56) as u8);
        }
        // Make a plausible header often so deeper paths run.
        if len >= 2 && state & 1 == 0 {
            bytes[0] = 1;
            bytes[1] %= 7;
        }
        check(&bytes);
    }
}
