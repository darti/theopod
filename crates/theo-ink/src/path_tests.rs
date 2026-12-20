use crate::session::InkSession;
use crate::strokes::Point;
use crate::{CLASS_COUNT, END_OF_CHAR_MS, Raster, Scores};
use speculoos::prelude::*;
use std::vec;
use std::vec::Vec;

fn none(_: &Raster) -> Scores {
    [0.0; CLASS_COUNT]
}

#[test]
fn path_one_stroke_commands() {
    let mut s = InkSession::new(none);
    s.set_box(200.0, 100.0);
    s.down(Point { x: 0.1, y: 0.2 }, 0);
    s.moved(Point { x: 0.5, y: 0.5 }, 10);
    s.moved(Point { x: 0.9, y: 0.8 }, 20);
    s.up(30);
    assert_that!(s.path()).is_equal_to("M 20 20 L 21 20 L 100 50 L 180 80");
}

#[test]
fn path_single_point_is_segment() {
    let mut s = InkSession::new(none);
    s.set_box(100.0, 100.0);
    s.down(Point { x: 0.5, y: 0.5 }, 0);
    s.up(10);
    s.down(Point { x: 0.2, y: 0.3 }, 100);
    s.up(110);
    assert_that!(s.path()).is_equal_to("M 50 50 L 51 50 M 20 30 L 21 30");
}

#[test]
fn ink_is_the_current_character() {
    let mut s = InkSession::new(none);
    s.down(Point { x: 0.1, y: 0.2 }, 0);
    s.moved(Point { x: 0.5, y: 0.5 }, 10);
    let points: Vec<usize> = s.ink().strokes().map(<[Point]>::len).collect();
    assert_that!(points).is_equal_to(vec![2]);
}

#[test]
fn character_same_across_strokes() {
    let mut s = InkSession::new(none);
    s.down(Point { x: 0.1, y: 0.2 }, 0);
    let first = s.character();
    s.up(10);
    s.down(Point { x: 0.5, y: 0.5 }, 100);
    assert_that!(s.character()).is_equal_to(first);
}

// Regression (t-430): the ink overlay must learn that the box was cleared,
// even when the new character's path is as long as the old one.
#[test]
fn character_changes_once_recognised() {
    let mut s = InkSession::new(none);
    s.down(Point { x: 0.1, y: 0.2 }, 0);
    s.up(10);
    let first = s.character();
    s.poll(10 + END_OF_CHAR_MS + 1, &mut |_| true);
    assert_that!(s.character()).is_not_equal_to(first);
}

// Regression (t-430): the box is cleared once, when the character is
// recognised; clearing it again on the next touch cost a full redraw.
#[test]
fn character_kept_by_the_first_stroke_after_recognition() {
    let mut s = InkSession::new(none);
    s.down(Point { x: 0.1, y: 0.2 }, 0);
    s.up(10);
    s.poll(10 + END_OF_CHAR_MS + 1, &mut |_| true);
    let cleared = s.character();
    s.down(Point { x: 0.5, y: 0.5 }, 2000);
    assert_that!(s.character()).is_equal_to(cleared);
    assert_that!(s.path().is_empty()).is_false();
}
