use crate::overlay::{InkRect, Panel, Pending, Turn, paint_segment};
use crate::strokes::{Point, Strokes};
use alloc::vec;
use alloc::vec::Vec;
use speculoos::prelude::*;

const INK: u16 = 0xEFDE;

fn frame(panel: Panel) -> Vec<u8> {
    vec![0; usize::from(panel.width) * usize::from(panel.height) * 2]
}

fn inked(frame: &[u8], panel: Panel) -> Vec<(u16, u16)> {
    let mut pixels = Vec::new();
    for y in 0..panel.height {
        for x in 0..panel.width {
            let at = (usize::from(y) * usize::from(panel.width) + usize::from(x)) * 2;
            if frame[at..at + 2] != [0, 0] {
                pixels.push((x, y));
            }
        }
    }
    pixels
}

fn whole(panel: Panel) -> InkRect {
    let (w, h) = panel.logical_size();
    InkRect {
        x: 0.0,
        y: 0.0,
        width: w,
        height: h,
    }
}

/// A dot at the centre of logical pixel (3, 2), on a panel 10 wide and 20 tall.
fn dot(turn: Turn) -> (Vec<(u16, u16)>, Option<core::ops::Range<u16>>) {
    let panel = Panel {
        width: 10,
        height: 20,
        turn,
    };
    let mut f = frame(panel);
    let rows = paint_segment(
        &mut f,
        panel,
        whole(panel),
        (3.5, 2.5),
        (3.5, 2.5),
        0.5,
        INK,
    );
    (inked(&f, panel), rows)
}

#[test]
fn paint_segment_horizontal_covers_radius_rows() {
    let panel = Panel {
        width: 20,
        height: 20,
        turn: Turn::None,
    };
    let mut f = frame(panel);
    let rows = paint_segment(
        &mut f,
        panel,
        whole(panel),
        (5.0, 10.0),
        (15.0, 10.0),
        2.0,
        INK,
    );
    assert_that!(rows).is_equal_to(Some(8..12));
    let pixels = inked(&f, panel);
    assert_that!(pixels.contains(&(10, 8))).is_true();
    assert_that!(pixels.contains(&(10, 11))).is_true();
    assert_that!(pixels.contains(&(10, 7))).is_false();
    assert_that!(pixels.contains(&(10, 12))).is_false();
}

#[test]
fn paint_segment_writes_colour_big_endian() {
    let panel = Panel {
        width: 10,
        height: 20,
        turn: Turn::None,
    };
    let mut f = frame(panel);
    paint_segment(
        &mut f,
        panel,
        whole(panel),
        (3.5, 2.5),
        (3.5, 2.5),
        0.5,
        INK,
    );
    let at = (2 * 10 + 3) * 2;
    assert_that!(f[at..at + 2].to_vec()).is_equal_to(vec![0xEF, 0xDE]);
}

#[test]
fn paint_segment_unturned_dot_stays_in_place() {
    assert_that!(dot(Turn::None)).is_equal_to((vec![(3, 2)], Some(2..3)));
}

// Slint's `Rotate90` puts logical pixel (x, y) at (logical height - 1 - y, x).
#[test]
fn paint_segment_right_turn_matches_slint() {
    assert_that!(dot(Turn::Right)).is_equal_to((vec![(7, 3)], Some(3..4)));
}

// `Rotate270`: (y, logical width - 1 - x).
#[test]
fn paint_segment_left_turn_matches_slint() {
    assert_that!(dot(Turn::Left)).is_equal_to((vec![(2, 16)], Some(16..17)));
}

// `Rotate180`: (width - 1 - x, height - 1 - y).
#[test]
fn paint_segment_half_turn_matches_slint() {
    assert_that!(dot(Turn::Half)).is_equal_to((vec![(6, 17)], Some(17..18)));
}

#[test]
fn paint_segment_stays_inside_clip() {
    let panel = Panel {
        width: 20,
        height: 20,
        turn: Turn::None,
    };
    let mut f = frame(panel);
    let clip = InkRect {
        x: 4.0,
        y: 4.0,
        width: 8.0,
        height: 8.0,
    };
    let rows = paint_segment(&mut f, panel, clip, (0.0, 6.0), (19.0, 6.0), 1.0, INK);
    assert_that!(rows).is_equal_to(Some(5..7));
    let pixels = inked(&f, panel);
    assert_that!(
        pixels
            .iter()
            .all(|&(x, y)| (4..12).contains(&x) && (4..12).contains(&y))
    )
    .is_true();
    assert_that!(pixels.len()).is_equal_to(16);
}

#[test]
fn paint_segment_outside_clip_paints_nothing() {
    let panel = Panel {
        width: 20,
        height: 20,
        turn: Turn::None,
    };
    let mut f = frame(panel);
    let clip = InkRect {
        x: 0.0,
        y: 0.0,
        width: 5.0,
        height: 5.0,
    };
    let rows = paint_segment(&mut f, panel, clip, (10.0, 10.0), (15.0, 15.0), 2.0, INK);
    assert_that!(rows).is_none();
    assert_that!(inked(&f, panel)).is_empty();
}

#[test]
fn paint_segment_short_frame_paints_nothing() {
    let panel = Panel {
        width: 20,
        height: 20,
        turn: Turn::None,
    };
    let mut f = vec![0u8; 10];
    let rows = paint_segment(
        &mut f,
        panel,
        whole(panel),
        (1.0, 1.0),
        (5.0, 5.0),
        2.0,
        INK,
    );
    assert_that!(rows).is_none();
}

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Segments `pending` hands out, as (from, to) pairs.
fn take(pending: &mut Pending, strokes: &Strokes) -> Vec<(Point, Point)> {
    let mut out = Vec::new();
    pending.take(strokes, |a, b| out.push((a, b)));
    out
}

#[test]
fn pending_first_point_is_a_dot_then_segments() {
    let mut s = Strokes::new();
    let mut pending = Pending::default();
    s.down(p(0.1, 0.1), 0);
    assert_that!(take(&mut pending, &s)).is_equal_to(vec![(p(0.1, 0.1), p(0.1, 0.1))]);
    s.moved(p(0.5, 0.5), 10);
    s.moved(p(0.9, 0.9), 20);
    assert_that!(take(&mut pending, &s))
        .is_equal_to(vec![(p(0.1, 0.1), p(0.5, 0.5)), (p(0.5, 0.5), p(0.9, 0.9))]);
    assert_that!(take(&mut pending, &s)).is_empty();
}

#[test]
fn pending_new_stroke_starts_with_a_dot() {
    let mut s = Strokes::new();
    let mut pending = Pending::default();
    s.down(p(0.1, 0.1), 0);
    s.up();
    take(&mut pending, &s);
    s.down(p(0.6, 0.6), 100);
    assert_that!(take(&mut pending, &s)).is_equal_to(vec![(p(0.6, 0.6), p(0.6, 0.6))]);
}

#[test]
fn pending_commit_skips_points_in_the_path() {
    let mut s = Strokes::new();
    let mut pending = Pending::default();
    s.down(p(0.1, 0.1), 0);
    s.moved(p(0.5, 0.5), 10);
    pending.commit(&s);
    s.moved(p(0.9, 0.9), 20);
    assert_that!(take(&mut pending, &s)).is_equal_to(vec![(p(0.5, 0.5), p(0.9, 0.9))]);
}

#[test]
fn pending_repaint_hands_out_everything_uncommitted_again() {
    let mut s = Strokes::new();
    let mut pending = Pending::default();
    s.down(p(0.1, 0.1), 0);
    pending.commit(&s);
    s.moved(p(0.5, 0.5), 10);
    take(&mut pending, &s);
    pending.repaint();
    assert_that!(take(&mut pending, &s)).is_equal_to(vec![(p(0.1, 0.1), p(0.5, 0.5))]);
}

// Regression (t-430): a cleared character must not leave the painter past
// the end of the new one.
#[test]
fn pending_after_clear_starts_over() {
    let mut s = Strokes::new();
    let mut pending = Pending::default();
    s.down(p(0.1, 0.1), 0);
    s.moved(p(0.5, 0.5), 10);
    take(&mut pending, &s);
    s.clear();
    s.down(p(0.7, 0.7), 100);
    assert_that!(take(&mut pending, &s)).is_equal_to(vec![(p(0.7, 0.7), p(0.7, 0.7))]);
}
