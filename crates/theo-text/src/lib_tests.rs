use speculoos::prelude::*;

use super::*;

#[test]
fn accepts_appends_within_limit() {
    assert_that!(accepts("ab", "c", 8, usize::MAX)).is_true();
}

#[test]
fn accepts_at_max_length_refuses() {
    assert_that!(accepts("abcd", "e", 4, usize::MAX)).is_false();
}

#[test]
fn accepts_counts_chars_not_bytes() {
    assert_that!(accepts("éé", "é", 3, usize::MAX)).is_true();
}

#[test]
fn accepts_refuses_an_empty_key() {
    assert_that!(accepts("ab", "", 8, usize::MAX)).is_false();
}

#[test]
fn erase_point_drops_a_whole_accent() {
    assert_that!(erase_point("café")).is_equal_to(3);
}

#[test]
fn erase_point_on_empty_is_zero() {
    assert_that!(erase_point("")).is_equal_to(0);
}

#[test]
fn max_chars_clamps_negative_to_zero() {
    assert_that!(max_chars(-1)).is_equal_to(0);
    assert_that!(max_chars(64)).is_equal_to(64);
}

#[test]
fn accepts_refuses_past_the_byte_capacity() {
    // `heapless::String<3>`: "é" + "é" is 2 chars but 4 bytes.
    assert_that!(accepts("é", "é", 8, 3)).is_false();
    assert_that!(accepts("é", "a", 8, 3)).is_true();
}

#[test]
fn fitting_key_within_limit_is_the_key() {
    assert_that!(fitting_key("ab", "é", 3, usize::MAX)).is_equal_to("é");
}

#[test]
fn fitting_key_past_a_limit_is_empty() {
    assert_that!(fitting_key("abc", "d", 3, usize::MAX)).is_equal_to("");
    assert_that!(fitting_key("ab", "é", 8, 3)).is_equal_to("");
}

#[test]
fn erased_drops_a_whole_accent() {
    assert_that!(erased("café")).is_equal_to("caf");
}

#[test]
fn erased_empty_text_stays_empty() {
    assert_that!(erased("")).is_equal_to("");
}
