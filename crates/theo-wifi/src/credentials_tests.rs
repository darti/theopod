use std::prelude::rust_2024::*;

use speculoos::prelude::*;

use super::*;

#[test]
fn passphrase_new_empty_is_length_error() {
    assert_that!(Passphrase::new("").map(|p| p.is_open()))
        .is_err_containing(CredentialError::PassphraseLength);
}

#[test]
fn passphrase_new_lengths_follow_wpa_rules() {
    for (len, ok) in [(7, false), (8, true), (63, true), (65, false)] {
        assert_that!(Passphrase::new(&"a".repeat(len)).is_ok())
            .named(&format!("{len}"))
            .is_equal_to(ok);
    }
}

#[test]
fn passphrase_new_64_hex_is_accepted() {
    assert_that!(Passphrase::new(&"aB".repeat(32)).map(|p| p.expose().len())).is_ok_containing(64);
}

#[test]
fn passphrase_new_64_non_hex_is_length_error() {
    assert_that!(Passphrase::new(&"g".repeat(64)).map(|p| p.is_open()))
        .is_err_containing(CredentialError::PassphraseLength);
}

#[test]
fn passphrase_new_non_ascii_is_character_error() {
    assert_that!(Passphrase::new("motdepassé").map(|p| p.is_open()))
        .is_err_containing(CredentialError::PassphraseCharacter);
}

#[test]
fn passphrase_new_control_character_is_character_error() {
    assert_that!(Passphrase::new("abc\ndefgh").map(|p| p.is_open()))
        .is_err_containing(CredentialError::PassphraseCharacter);
}

#[test]
fn passphrase_open_is_open_and_empty() {
    assert_that!(Passphrase::OPEN.is_open()).is_true();
    assert_that!(Passphrase::OPEN.expose()).is_equal_to("");
}

#[test]
fn passphrase_from_stored_empty_is_open() {
    assert_that!(Passphrase::from_stored("").map(|p| p.is_open())).is_ok_containing(true);
}

#[test]
fn passphrase_zeroize_clears_the_secret() {
    let mut pass = Passphrase::new("supersecret").unwrap();
    pass.zeroize();
    assert_that!(pass.expose()).is_equal_to("");
    assert_that!(pass.bytes.iter().all(|b| *b == 0)).is_true();
}

#[test]
fn passphrase_debug_hides_the_secret() {
    assert_that!(format!("{:?}", Passphrase::new("supersecret").unwrap()))
        .is_equal_to("Passphrase(***)".to_string());
}

#[test]
fn ssid_new_32_multibyte_bytes_is_accepted() {
    assert_that!(Ssid::new(&"é".repeat(16)).map(|s| s.as_str().len())).is_ok_containing(32);
}

#[test]
fn ssid_new_33_bytes_is_too_long() {
    assert_that!(Ssid::new(&"a".repeat(33))).is_err_containing(CredentialError::SsidTooLong);
}

#[test]
fn ssid_new_empty_is_empty_error() {
    assert_that!(Ssid::new("")).is_err_containing(CredentialError::EmptySsid);
}

#[test]
fn ssid_new_with_spaces_is_kept_verbatim() {
    assert_that!(Ssid::new("iPhone de Papa").map(|s| s.as_str().to_owned()))
        .is_ok_containing("iPhone de Papa".to_owned());
}

#[test]
fn ssid_from_bytes_invalid_utf8_is_encoding_error() {
    assert_that!(Ssid::from_bytes(&[0xff, 0x41])).is_err_containing(CredentialError::SsidEncoding);
}
