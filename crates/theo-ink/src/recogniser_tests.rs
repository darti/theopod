use crate::recogniser::{END_OF_CHAR_MS, Recogniser};
use crate::strokes::Point;
use crate::{CLASS_COUNT, Class, Mode, Raster, Scores};
use core::cell::RefCell;
use speculoos::prelude::*;
use std::vec::Vec;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// A classifier that records each raster's ink count and always answers `best`.
fn fake(best: Class, seen: &RefCell<Vec<usize>>) -> impl Fn(&Raster) -> Scores + '_ {
    move |raster: &Raster| {
        seen.borrow_mut()
            .push(raster.iter().filter(|v| **v > 0).count());
        let mut scores = [0.0; CLASS_COUNT];
        scores[best.index()] = 1.0;
        scores
    }
}

fn stroke<C: Fn(&Raster) -> Scores>(r: &mut Recogniser<C>, from: Point, to: Point, t: u64) {
    r.down(from, t);
    r.moved(to, t + 10);
    r.up(t + 20);
}

#[test]
fn poll_at_599_ms_after_up_is_none() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    assert_that!(r.poll(20 + END_OF_CHAR_MS - 1, Mode::Letters)).is_none();
    assert_that!(seen.borrow().len()).is_equal_to(0);
}

#[test]
fn poll_at_600_ms_after_up_returns_once() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    let first = r.poll(20 + END_OF_CHAR_MS, Mode::Letters);
    assert_that!(first.map(|c| c.best[0])).is_equal_to(Some("a"));
    assert_that!(r.poll(20 + END_OF_CHAR_MS + 1, Mode::Letters)).is_none();
}

#[test]
fn poll_without_strokes_is_none() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    assert_that!(r.poll(10_000, Mode::Letters)).is_none();
}

#[test]
fn poll_while_touch_down_is_none() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    r.down(p(0.5, 0.1), 100);
    assert_that!(r.poll(5_000, Mode::Letters)).is_none();
}

// Regression (t-401): a clock that goes backwards never fires the pause.
#[test]
fn poll_clock_backwards_is_none() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 10_000);
    assert_that!(r.poll(5, Mode::Letters)).is_none();
}

// Regression (t-401): a second stroke inside the pause belongs to the same character.
#[test]
fn second_stroke_at_599_ms_joins_character() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::T, &seen));
    stroke(&mut r, p(0.5, 0.1), p(0.5, 0.9), 0);
    stroke(&mut r, p(0.2, 0.3), p(0.8, 0.3), 20 + END_OF_CHAR_MS - 1);
    let t = r.poll(2_000, Mode::Letters);
    assert_that!(t.map(|c| c.best[0])).is_equal_to(Some("t"));
    assert_that!(seen.borrow().len()).is_equal_to(1);
    assert_that!(r.last().strokes().count()).is_equal_to(2);
}

#[test]
fn second_stroke_at_600_ms_starts_new_character() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::L, &seen));
    stroke(&mut r, p(0.5, 0.1), p(0.5, 0.9), 0);
    stroke(&mut r, p(0.2, 0.3), p(0.8, 0.3), 20 + END_OF_CHAR_MS);
    let first = r.poll(20 + END_OF_CHAR_MS + 30, Mode::Letters);
    assert_that!(first.is_some()).is_true();
    assert_that!(r.last().strokes().count()).is_equal_to(1);
    assert_that!(r.current().strokes().count()).is_equal_to(1);
    let second = r.poll(3_000, Mode::Letters);
    assert_that!(second.is_some()).is_true();
    assert_that!(seen.borrow().len()).is_equal_to(2);
}

#[test]
fn poll_moves_strokes_to_last() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    r.poll(1_000, Mode::Letters);
    assert_that!(r.current().is_empty()).is_true();
    assert_that!(r.last().strokes().count()).is_equal_to(1);
    assert_that!(r.is_pending()).is_false();
}

#[test]
fn flush_recognises_pending_character() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::B, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    assert_that!(r.is_pending()).is_true();
    let b = r.flush(Mode::Letters);
    assert_that!(b.map(|c| c.best[0])).is_equal_to(Some("b"));
    assert_that!(r.is_pending()).is_false();
    assert_that!(r.flush(Mode::Letters)).is_none();
}

#[test]
fn discard_drops_pending_character() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    r.discard();
    assert_that!(r.is_pending()).is_false();
    assert_that!(r.poll(5_000, Mode::Letters)).is_none();
    assert_that!(seen.borrow().len()).is_equal_to(0);
}

#[test]
fn clear_forgets_current_and_last() {
    let seen = RefCell::new(Vec::new());
    let mut r = Recogniser::new(fake(Class::A, &seen));
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 0);
    r.poll(1_000, Mode::Letters);
    stroke(&mut r, p(0.2, 0.2), p(0.8, 0.8), 2_000);
    r.clear();
    assert_that!(r.last().is_empty()).is_true();
    assert_that!(r.current().is_empty()).is_true();
}
