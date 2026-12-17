use speculoos::prelude::*;

use crate::paused::PausedSeek;

fn at(position_s: u32, duration_s: u32) -> PausedSeek {
    PausedSeek::new(position_s, duration_s)
}

// Regression (t-277): seeks while paused move the shown position and add up
// into the shift the resume applies.
#[test]
fn seek_by_accumulates_the_shift() {
    let mut seek = at(100, 600);
    seek.seek_by(30);
    seek.seek_by(-10);

    assert_that!(seek.position_s()).is_equal_to(120);
    assert_that!(seek.shift_s()).is_equal_to(20);
}

// Regression (t-277): the shift counts only what the clamp let through.
#[test]
fn seek_by_clamps_at_the_start_and_the_end() {
    let mut seek = at(20, 600);
    seek.seek_by(-30);
    assert_that!(seek.position_s()).is_equal_to(0);
    assert_that!(seek.shift_s()).is_equal_to(-20);

    seek.seek_by(1_000);
    assert_that!(seek.position_s()).is_equal_to(600);
    assert_that!(seek.shift_s()).is_equal_to(580);
}

// Regression (t-277): paused before the first frame, the length is unknown.
#[test]
fn seek_by_is_ignored_while_the_length_is_unknown() {
    let mut seek = at(0, 0);
    seek.seek_by(30);

    assert_that!(seek.position_s()).is_equal_to(0);
    assert_that!(seek.shift_s()).is_equal_to(0);
}

// The shift saturates: a guard, not a supported case (68 years of seeks).
#[test]
fn seek_by_extreme_deltas_stay_in_range() {
    let mut seek = at(u32::MAX, u32::MAX);
    seek.seek_by(i32::MIN);
    seek.seek_by(i32::MIN);
    seek.seek_by(i32::MIN);

    assert_that!(seek.position_s()).is_equal_to(0);
    assert_that!(seek.shift_s()).is_equal_to(i32::MIN);
}

// Regression (t-313): a position past the end made a zero seek shift back.
#[test]
fn new_clamps_a_position_past_the_end() {
    let mut seek = at(700, 600);
    assert_that!(seek.position_s()).is_equal_to(600);

    seek.seek_by(0);
    assert_that!(seek.position_s()).is_equal_to(600);
    assert_that!(seek.shift_s()).is_equal_to(0);
}

#[test]
fn new_keeps_the_position_while_the_length_is_unknown() {
    let seek = at(50, 0);

    assert_that!(seek.position_s()).is_equal_to(50);
    assert_that!(seek.shift_s()).is_equal_to(0);
}
