use crate::Mode;
use crate::collect::Schedule;
use speculoos::prelude::*;
use std::collections::BTreeMap;
use std::vec::Vec;

fn drain(writer: u8) -> Vec<&'static str> {
    let mut s = Schedule::new(writer);
    core::iter::from_fn(|| s.next()).collect()
}

#[test]
fn schedule_yields_each_character_three_times() {
    let all = drain(1);
    let mut counts = BTreeMap::new();
    for c in &all {
        *counts.entry(*c).or_insert(0) += 1;
    }
    assert_that!(counts.len()).is_equal_to(68);
    assert_that!(counts.values().all(|n| *n == 3)).is_true();
    let mut s = Schedule::new(1);
    s.next();
    assert_that!(s.progress()).is_equal_to((1, 204));
}

#[test]
fn schedule_is_seeded_by_writer() {
    assert_that!(drain(1)).is_equal_to(drain(1));
    assert_that!(drain(1) != drain(2)).is_true();
    assert_that!(drain(0).len()).is_equal_to(204);
}

#[test]
fn schedule_back_asks_the_previous_character_again() {
    // Regression (t-436): a slipped finger records a wrong character; the
    // writer redoes it instead of leaving it in the set.
    let mut s = Schedule::new(4);
    let first = s.next();
    let second = s.next();
    assert_that!(s.back()).is_equal_to(first);
    assert_that!(s.progress()).is_equal_to((1, 204));
    assert_that!(s.next()).is_equal_to(second);
    assert_that!(s.back()).is_equal_to(first);
    assert_that!(s.back()).is_none();
    assert_that!(s.progress()).is_equal_to((1, 204));
}

#[test]
fn schedule_back_after_the_end_redoes_the_last_character() {
    let all = drain(4);
    let mut s = Schedule::new(4);
    while s.next().is_some() {}
    assert_that!(s.back()).is_equal_to(all.last().copied());
    assert_that!(s.next()).is_none();
    assert_that!(s.progress()).is_equal_to((204, 204));
}

const CONFUSED: &str = "t i j l f n m u h k z v 4 9 3 7 e a x c g y o ( < { | \\ , ) \" ' - _ ; !";

fn drain_confusions(writer: u8) -> Vec<&'static str> {
    let mut s = Schedule::confusions(writer);
    core::iter::from_fn(|| s.next()).collect()
}

#[test]
fn confusions_schedule_yields_each_confused_character_three_times() {
    let all = drain_confusions(2);
    let mut counts = BTreeMap::new();
    for c in &all {
        *counts.entry(*c).or_insert(0) += 1;
    }
    let expected: Vec<&str> = CONFUSED.split(' ').collect();
    assert_that!(counts.len()).is_equal_to(expected.len());
    assert_that!(expected.iter().all(|c| counts.get(c) == Some(&3))).is_true();
    let mut s = Schedule::confusions(2);
    s.next();
    assert_that!(s.progress()).is_equal_to((1, 108));
}

#[test]
fn confusions_schedule_is_seeded_by_writer() {
    assert_that!(drain_confusions(2)).is_equal_to(drain_confusions(2));
    assert_that!(drain_confusions(2) != drain_confusions(4)).is_true();
}

// Regression (t-457): a confused character no mode types would always read
// as missed, since `recognised` ranks only within the target's mode.
#[test]
fn confusions_schedule_asks_only_typable_characters() {
    let untypable: Vec<&str> = drain_confusions(2)
        .into_iter()
        .filter(|c| Mode::of(c).is_none())
        .collect();
    assert_that!(untypable).is_empty();
}
