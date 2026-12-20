use crate::overlay::{InkOverlay, InkRect, Panel, Turn};
use crate::strokes::{Point, Strokes};
use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;
use speculoos::prelude::*;

const INK: u16 = 0xEFDE;
const PANEL: Panel = Panel {
    width: 40,
    height: 60,
    turn: Turn::None,
};
const BOX: InkRect = InkRect {
    x: 10.0,
    y: 10.0,
    width: 20.0,
    height: 20.0,
};

fn frame() -> Vec<u8> {
    vec![0; 40 * 60 * 2]
}

fn inked(frame: &[u8], x: usize, y: usize) -> bool {
    frame[(y * 40 + x) * 2] != 0
}

/// A finger down at the centre of the box.
fn centre() -> Strokes {
    let mut s = Strokes::new();
    s.down(Point { x: 0.5, y: 0.5 }, 0);
    s
}

fn overlay() -> InkOverlay {
    let mut o = InkOverlay::new(INK, 3.0);
    o.set_box(BOX);
    o
}

#[test]
fn rows_of_box_follow_the_turn() {
    let rect = InkRect {
        x: 2.0,
        y: 5.0,
        width: 3.0,
        height: 4.0,
    };
    let rows = |turn| {
        Panel {
            width: 10,
            height: 20,
            turn,
        }
        .rows(rect)
    };
    assert_that!(rows(Turn::None)).is_equal_to(5..9);
    // Physical rows are logical columns.
    assert_that!(rows(Turn::Right)).is_equal_to(2..5);
    assert_that!(rows(Turn::Half)).is_equal_to(11..15);
    assert_that!(rows(Turn::Left)).is_equal_to(15..18);
}

#[test]
fn ink_overlay_without_box_paints_nothing() {
    let mut o = InkOverlay::new(INK, 3.0);
    let mut f = frame();
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[])).is_none();
}

#[test]
fn ink_overlay_paints_the_dot_in_the_box() {
    let mut o = overlay();
    let mut f = frame();
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[])).is_equal_to(Some(17..23));
    assert_that!(inked(&f, 20, 20)).is_true();
}

#[test]
fn ink_overlay_paints_each_point_once() {
    let mut o = overlay();
    let mut f = frame();
    o.paint(&centre(), &mut f, PANEL, &[]);
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[])).is_none();
}

// Slint redrew the box over the overlay: what is not in the path yet comes back.
#[test]
fn ink_overlay_repaints_after_box_redrawn() {
    let mut o = overlay();
    let mut f = frame();
    o.paint(&centre(), &mut f, PANEL, &[]);
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[Range { start: 25, end: 30 }]))
        .is_equal_to(Some(17..23));
}

#[test]
fn ink_overlay_ignores_redraws_elsewhere() {
    let mut o = overlay();
    let mut f = frame();
    o.paint(&centre(), &mut f, PANEL, &[]);
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[Range { start: 40, end: 60 }])).is_none();
}

// Regression (t-430): after a turn the box is elsewhere on the panel.
#[test]
fn ink_overlay_stops_after_a_turn() {
    let mut o = overlay();
    let mut f = frame();
    o.paint(&centre(), &mut f, PANEL, &[]);
    let turned = Panel {
        width: 40,
        height: 60,
        turn: Turn::Half,
    };
    let mut s = centre();
    s.moved(Point { x: 0.9, y: 0.9 }, 10);
    assert_that!(o.paint(&s, &mut f, turned, &[])).is_none();
}

#[test]
fn ink_overlay_sync_holds_the_path_while_drawing() {
    let mut o = overlay();
    assert_that!(o.sync(&centre(), 0, true)).is_false();
}

// Regression (t-430): pushing the path on lift made Slint redraw the whole
// box (~70 ms), which blinked and shifted the ink.
#[test]
fn ink_overlay_sync_holds_the_path_once_lifted() {
    let mut o = overlay();
    assert_that!(o.sync(&centre(), 0, false)).is_false();
}

#[test]
fn ink_overlay_sync_pushes_once_lifted_without_box() {
    let mut o = InkOverlay::new(INK, 3.0);
    assert_that!(o.sync(&centre(), 0, false)).is_true();
}

#[test]
fn ink_overlay_sync_pushes_once_lifted_after_a_turn() {
    let mut o = overlay();
    let mut f = frame();
    let turned = Panel {
        width: 40,
        height: 60,
        turn: Turn::Half,
    };
    o.paint(&centre(), &mut f, PANEL, &[]);
    o.paint(&centre(), &mut f, turned, &[]);
    assert_that!(o.sync(&centre(), 0, false)).is_true();
}

#[test]
fn ink_overlay_sync_pushes_a_new_character_while_drawing() {
    let mut o = overlay();
    assert_that!(o.sync(&centre(), 1, true)).is_true();
}

#[test]
fn ink_overlay_pushed_points_are_not_painted() {
    let mut o = InkOverlay::new(INK, 3.0);
    let mut f = frame();
    o.sync(&centre(), 0, false);
    o.set_box(BOX);
    assert_that!(o.paint(&centre(), &mut f, PANEL, &[Range { start: 0, end: 60 }])).is_none();
}
