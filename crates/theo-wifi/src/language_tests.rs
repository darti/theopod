use speculoos::prelude::*;

use super::*;

#[test]
fn language_codes_round_trip() {
    for language in [Language::Fr, Language::En] {
        assert_that!(Language::from_code(language.code())).is_equal_to(Some(language));
    }
    assert_that!(Language::Fr.code()).is_equal_to(0);
    assert_that!(Language::En.code()).is_equal_to(1);
}

#[test]
fn language_unknown_code_is_none() {
    assert_that!(Language::from_code(2)).is_none();
    assert_that!(Language::from_code(255)).is_none();
}
