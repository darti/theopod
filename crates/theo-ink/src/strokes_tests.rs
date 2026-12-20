use crate::strokes::{MAX_POINTS, MAX_STROKES, Point, Strokes};
use speculoos::prelude::*;
use std::vec::Vec;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn collect(s: &Strokes) -> Vec<Vec<Point>> {
    s.strokes().map(<[Point]>::to_vec).collect()
}

#[test]
fn strokes_down_moved_up_records_one_stroke() {
    let mut s = Strokes::new();
    s.down(p(0.1, 0.1), 1000);
    s.moved(p(0.2, 0.2), 1010);
    s.moved(p(0.3, 0.4), 1025);
    s.up();
    assert_that!(collect(&s)).is_equal_to(std::vec![std::vec![
        p(0.1, 0.1),
        p(0.2, 0.2),
        p(0.3, 0.4)
    ]]);
    let times: Vec<Vec<u32>> = s.times().map(<[u32]>::to_vec).collect();
    assert_that!(times).is_equal_to(std::vec![std::vec![0, 10, 25]]);
    assert_that!(s.is_empty()).is_false();
}

fn long_stroke(count: usize) -> Strokes {
    let mut s = Strokes::new();
    for i in 0..count {
        let t = i as f32 / 1000.0;
        let q = p(t, if i % 2 == 0 { 0.0 } else { 0.5 });
        if i == 0 {
            s.down(q, 0);
        } else {
            s.moved(q, i as u64);
        }
    }
    s.up();
    s
}

// Regression (t-400): capacity is a hard bound, extra points are dropped.
#[test]
fn strokes_511_512_513_points_keep_first_512() {
    for (count, kept) in [(511, 511), (512, 512), (513, 512)] {
        let s = long_stroke(count);
        let points = collect(&s).concat();
        assert_that!(points.len()).is_equal_to(kept);
        assert_that!(points[kept - 1]).is_equal_to(p(
            (kept - 1) as f32 / 1000.0,
            if (kept - 1) % 2 == 0 { 0.0 } else { 0.5 },
        ));
    }
    assert_that!(MAX_POINTS).is_equal_to(512);
}

// Regression (t-400): a ninth stroke is ignored, not wrapped.
#[test]
fn strokes_8_strokes_kept_9th_ignored() {
    let mut s = Strokes::new();
    for i in 0..9 {
        let x = i as f32 / 10.0;
        s.down(p(x, 0.0), 0);
        s.moved(p(x, 1.0), 1);
        s.up();
    }
    let all = collect(&s);
    assert_that!(all.len()).is_equal_to(MAX_STROKES);
    assert_that!(all[7]).is_equal_to(std::vec![p(0.7, 0.0), p(0.7, 1.0)]);
}

#[test]
fn strokes_moves_after_ignored_down_are_dropped() {
    let mut s = Strokes::new();
    for _ in 0..MAX_STROKES {
        s.down(p(0.5, 0.5), 0);
        s.up();
    }
    s.down(p(0.1, 0.1), 0);
    s.moved(p(0.9, 0.9), 1);
    s.moved(p(0.8, 0.2), 2);
    s.up();
    s.moved(p(0.3, 0.3), 3);
    assert_that!(collect(&s).concat()).is_equal_to(std::vec![p(0.5, 0.5); MAX_STROKES]);
}

#[test]
fn strokes_out_of_box_point_is_clamped() {
    let mut s = Strokes::new();
    s.down(p(-0.5, 1.5), 0);
    s.moved(p(1.5, -0.5), 1);
    assert_that!(collect(&s)).is_equal_to(std::vec![std::vec![p(0.0, 1.0), p(1.0, 0.0)]]);
}

// Regression (t-400): NaN or infinite touch coordinates never reach the raster.
#[test]
fn strokes_non_finite_point_is_dropped() {
    let mut s = Strokes::new();
    s.down(p(f32::NAN, 0.5), 0);
    s.moved(p(0.5, 0.5), 1);
    s.up();
    s.down(p(0.2, 0.2), 2);
    s.moved(p(f32::INFINITY, 0.3), 3);
    s.moved(p(0.3, f32::NEG_INFINITY), 4);
    s.moved(p(0.4, 0.4), 5);
    s.up();
    let all = collect(&s).concat();
    assert_that!(all.iter().all(|q| q.x.is_finite() && q.y.is_finite())).is_true();
    assert_that!(all).is_equal_to(std::vec![p(0.2, 0.2), p(0.4, 0.4)]);
}

#[test]
fn strokes_close_points_are_decimated() {
    let mut s = Strokes::new();
    s.down(p(0.5, 0.5), 0);
    s.moved(p(0.502, 0.502), 1);
    s.moved(p(0.51, 0.5), 2);
    assert_that!(collect(&s)).is_equal_to(std::vec![std::vec![p(0.5, 0.5), p(0.51, 0.5)]]);
}

#[test]
fn strokes_clear_overwrites_points() {
    let mut s = long_stroke(100);
    s.clear();
    assert_that!(s.is_empty()).is_true();
    assert_that!(s.bounds()).is_none();
    assert_that!(s.raw_points().iter().all(|q| *q == p(0.0, 0.0))).is_true();
    assert_that!(s.raw_times().iter().all(|t| *t == 0)).is_true();
}

#[test]
fn strokes_bounds_cover_every_stroke() {
    let mut s = Strokes::new();
    s.down(p(0.2, 0.3), 0);
    s.moved(p(0.4, 0.1), 1);
    s.up();
    s.down(p(0.7, 0.9), 2);
    assert_that!(s.bounds()).is_equal_to(Some((p(0.2, 0.1), p(0.7, 0.9))));
}
