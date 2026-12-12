use std::{cell::Cell, vec, vec::Vec};

use embassy_futures::block_on;
use speculoos::prelude::*;

use crate::attempts::attempts;

/// Runs `attempts(count, ..)` over `results`, returning its outcome and the
/// attempt numbers it passed.
fn run(count: u8, results: &[bool]) -> (bool, Vec<u8>) {
    let seen = Cell::new(Vec::new());
    let ok = block_on(attempts(count, |attempt| {
        let mut list = seen.take();
        list.push(attempt);
        let result = results[usize::from(attempt) - 1];
        seen.set(list);
        async move { result }
    }));
    (ok, seen.take())
}

#[test]
fn attempts_first_success_stops_at_once() {
    assert_that!(run(2, &[true, true])).is_equal_to((true, vec![1]));
}

// Regression (t-325): one codec power-on timeout ended playback; the second
// attempt must run and its success count.
#[test]
fn attempts_failure_then_success_succeeds() {
    assert_that!(run(2, &[false, true])).is_equal_to((true, vec![1, 2]));
}

#[test]
fn attempts_every_failure_fails_after_count() {
    assert_that!(run(3, &[false, false, false])).is_equal_to((false, vec![1, 2, 3]));
}

#[test]
fn attempts_zero_count_fails_without_trying() {
    assert_that!(run(0, &[])).is_equal_to((false, vec![]));
}
