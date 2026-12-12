use core::cell::Cell;

use speculoos::prelude::*;

use crate::high_water::{HighWater, Mark};
use crate::span::{PAINT, Span};

const BASE: usize = 0x1000;
const WORDS: usize = 16;

/// A painted 64 B stack with `written` deepest words written from the top.
fn stack(written: usize) -> [u32; WORDS] {
    let mut words = [PAINT; WORDS];
    for word in &mut words[WORDS - written..] {
        *word = 0;
    }
    words
}

fn span() -> Span {
    Span::new(BASE, BASE + WORDS * 4).unwrap()
}

fn reader(words: &[u32]) -> impl FnMut(usize) -> u32 + '_ {
    |at| words[(at - BASE) / 4]
}

#[test]
fn scan_untouched_stack_uses_nothing() {
    let mut water = HighWater::new(span());
    let mark = water.scan(reader(&stack(0)));
    assert_that!(mark).is_equal_to(Mark { used: 0, size: 64 });
    assert_that!(mark.margin()).is_equal_to(64);
    assert_that!(mark.exhausted()).is_false();
}

#[test]
fn scan_counts_bytes_down_to_deepest_written_word() {
    let mut water = HighWater::new(span());
    assert_that!(water.scan(reader(&stack(3))).used).is_equal_to(12);
}

#[test]
fn scan_ignores_paint_valued_words_above_deepest() {
    let mut words = stack(5);
    words[WORDS - 2] = PAINT;
    let mut water = HighWater::new(span());
    assert_that!(water.scan(reader(&words)).used).is_equal_to(20);
}

#[test]
fn scan_fully_written_stack_is_exhausted() {
    let mut water = HighWater::new(span());
    let mark = water.scan(reader(&stack(WORDS)));
    assert_that!(mark.used).is_equal_to(64);
    assert_that!(mark.margin()).is_equal_to(0);
    assert_that!(mark.exhausted()).is_true();
}

#[test]
fn scan_never_lowers_the_mark() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(6)));
    // A repaint (another feature) must not hide the depth already seen.
    assert_that!(water.scan(reader(&stack(2))).used).is_equal_to(24);
}

#[test]
fn scan_reads_only_below_the_previous_mark() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(4)));
    // Repainted: the old scan would read on up to the top.
    let words = stack(0);
    let reads = Cell::new(0);
    let highest = Cell::new(0);
    water.scan(|at| {
        reads.set(reads.get() + 1);
        highest.set(highest.get().max(at));
        words[(at - BASE) / 4]
    });
    assert_that!(reads.get()).is_equal_to(WORDS - 4);
    assert_that!(highest.get()).is_less_than(BASE + (WORDS - 4) * 4);
}

#[test]
fn scan_finds_a_write_below_a_painted_gap() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(4)));
    // A deeper frame left the words between its bottom and the mark
    // unwritten: only a scan from the lowest word finds it.
    let mut words = stack(4);
    words[2] = 0;
    assert_that!(water.scan(reader(&words)).used).is_equal_to((WORDS - 2) * 4);
}

#[test]
fn mark_before_any_scan_is_zero() {
    let water = HighWater::new(span());
    assert_that!(water.mark()).is_equal_to(Mark { used: 0, size: 64 });
}

#[test]
fn margin_of_an_overfull_mark_is_zero() {
    assert_that!(Mark { used: 80, size: 64 }.margin()).is_equal_to(0);
}

#[test]
fn growth_reports_only_new_depth() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(2)));
    assert_that!(water.growth()).is_equal_to(Some(Mark { used: 8, size: 64 }));
    assert_that!(water.growth()).is_none();
    water.scan(reader(&stack(3)));
    assert_that!(water.growth()).is_equal_to(Some(Mark { used: 12, size: 64 }));
}

#[test]
fn growth_of_untouched_stack_is_none() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(0)));
    assert_that!(water.growth()).is_none();
}

#[test]
fn step_without_growth_is_still_reported() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(2)));
    assert_that!(water.step()).is_equal_to(Mark { used: 8, size: 64 });
    assert_that!(water.step()).is_equal_to(Mark { used: 8, size: 64 });
}

#[test]
fn step_on_an_untouched_stack_is_reported() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(0)));
    assert_that!(water.step()).is_equal_to(Mark { used: 0, size: 64 });
}

#[test]
fn step_report_silences_the_same_growth() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(2)));
    water.step();
    assert_that!(water.growth()).is_none();
}

#[test]
fn growth_after_exhaustion_is_reported_once() {
    let mut water = HighWater::new(span());
    water.scan(reader(&stack(WORDS)));
    assert_that!(water.growth().map(|mark| mark.exhausted())).is_equal_to(Some(true));
    water.scan(reader(&stack(WORDS)));
    assert_that!(water.growth()).is_none();
}
