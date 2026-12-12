use speculoos::prelude::*;

use crate::span::{GUARD_SKIP, PAINT, Span};

#[test]
fn new_rounds_inward_to_whole_words() {
    let span = Span::new(0x1001, 0x1013).unwrap();
    assert_that!(span.first()).is_equal_to(0x1004);
    assert_that!(span.top()).is_equal_to(0x1010);
    assert_that!(span.size()).is_equal_to(12);
}

#[test]
fn new_without_a_whole_word_is_none() {
    assert_that!(Span::new(0x1001, 0x1007)).is_none();
    assert_that!(Span::new(0x1010, 0x1010)).is_none();
    assert_that!(Span::new(0x1010, 0x1000)).is_none();
}

#[test]
fn new_near_address_end_is_none() {
    assert_that!(Span::new(usize::MAX - 1, usize::MAX)).is_none();
}

#[test]
fn of_stack_skips_the_guard_bytes() {
    let span = Span::of_stack(0x4000, 0x8000).unwrap();
    assert_that!(span.first()).is_equal_to(0x4000 + GUARD_SKIP);
    assert_that!(span.top()).is_equal_to(0x8000);
}

#[test]
fn of_stack_rounds_an_unaligned_stack_inward() {
    let span = Span::of_stack(0x4001, 0x8003).unwrap();
    assert_that!(span.first()).is_equal_to(0x4104);
    assert_that!(span.top()).is_equal_to(0x8000);
}

#[test]
fn of_stack_one_word_above_its_guard_is_one_word() {
    let span = Span::of_stack(0x4000, 0x4000 + GUARD_SKIP + 4).unwrap();
    assert_that!(span.size()).is_equal_to(4);
}

#[test]
fn of_stack_near_address_end_is_none() {
    assert_that!(Span::of_stack(usize::MAX - 10, usize::MAX)).is_none();
}

#[test]
fn of_stack_smaller_than_its_guard_is_none() {
    assert_that!(Span::of_stack(0x4000, 0x4000 + GUARD_SKIP)).is_none();
}

#[test]
fn below_keeps_first_and_lowers_top() {
    let span = Span::of_stack(0x4000, 0x8000).unwrap();
    let low = span.below(0x6002).unwrap();
    assert_that!(low.first()).is_equal_to(span.first());
    assert_that!(low.top()).is_equal_to(0x6000);
}

#[test]
fn below_above_top_is_the_whole_span() {
    let span = Span::of_stack(0x4000, 0x8000).unwrap();
    assert_that!(span.below(0x9000)).is_equal_to(Some(span));
}

#[test]
fn below_first_is_none() {
    let span = Span::of_stack(0x4000, 0x8000).unwrap();
    assert_that!(span.below(span.first())).is_none();
}

#[test]
fn below_under_first_is_none() {
    let span = Span::of_stack(0x4000, 0x8000).unwrap();
    assert_that!(span.below(0x4000)).is_none();
}

#[test]
fn contains_is_half_open() {
    let span = Span::new(0x1000, 0x1010).unwrap();
    assert_that!(span.contains(0x1000)).is_true();
    assert_that!(span.contains(0x100f)).is_true();
    assert_that!(span.contains(0x1010)).is_false();
    assert_that!(span.contains(0x0fff)).is_false();
}

#[test]
fn paint_fills_the_span_and_nothing_else() {
    const BASE: usize = 0x1000;
    let mut memory = [0u32; 8];
    let span = Span::new(BASE + 4, BASE + 28).unwrap();
    span.paint(|at, word| memory[(at - BASE) / 4] = word);
    assert_that!(memory).is_equal_to([0, PAINT, PAINT, PAINT, PAINT, PAINT, PAINT, 0]);
}

#[test]
fn paint_then_scan_uses_nothing() {
    const BASE: usize = 0x1000;
    let mut memory = [0u32; 8];
    let span = Span::new(BASE, BASE + 32).unwrap();
    span.paint(|at, word| memory[(at - BASE) / 4] = word);
    let mut water = crate::HighWater::new(span);
    assert_that!(water.scan(|at| memory[(at - BASE) / 4]).used).is_equal_to(0);
}
