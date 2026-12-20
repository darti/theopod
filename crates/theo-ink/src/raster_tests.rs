use crate::raster::{bench_strokes, fnv1a, rasterise};
use crate::strokes::{Point, Strokes};
use crate::{RASTER, Raster};
use speculoos::prelude::*;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn line(points: &[Point]) -> Strokes {
    let mut s = Strokes::new();
    for (i, q) in points.iter().enumerate() {
        if i == 0 {
            s.down(*q, 0);
        } else {
            s.moved(*q, i as u64);
        }
    }
    s.up();
    s
}

fn at(r: &Raster, row: usize, col: usize) -> u8 {
    r[row * RASTER + col]
}

fn inked(r: &Raster) -> impl Iterator<Item = (usize, usize)> + '_ {
    (0..RASTER * RASTER)
        .filter(|i| r[*i] > 0)
        .map(|i| (i / RASTER, i % RASTER))
}

#[test]
fn rasterise_empty_is_blank() {
    assert_that!(rasterise(&Strokes::new()).iter().all(|v| *v == 0)).is_true();
}

#[test]
fn rasterise_vertical_line_is_centred() {
    let r = rasterise(&line(&[p(0.3, 0.1), p(0.3, 0.9)]));
    for (row, col) in inked(&r) {
        assert_that!((12..=15).contains(&col)).is_true();
        assert_that!((3..=24).contains(&row)).is_true();
    }
    assert_that!(at(&r, 3, 13)).is_greater_than(0);
    assert_that!(at(&r, 24, 14)).is_greater_than(0);
    for row in 3..=24 {
        let left = i32::from(at(&r, row, 13));
        let right = i32::from(at(&r, row, 14));
        assert_that!((left - right).abs()).is_less_than_or_equal_to(16);
    }
}

#[test]
fn rasterise_horizontal_line_keeps_aspect() {
    let r = rasterise(&line(&[p(0.1, 0.6), p(0.9, 0.6)]));
    let mut rows: std::vec::Vec<usize> = inked(&r).map(|(row, _)| row).collect();
    rows.dedup();
    rows.sort_unstable();
    rows.dedup();
    assert_that!(rows.len()).is_less_than_or_equal_to(3);
    assert_that!(rows.is_empty()).is_false();
}

// Regression (t-400): a tap (one point, zero extent) must draw a dot, wherever it is.
#[test]
fn rasterise_single_point_draws_centred_dot() {
    for tap in [p(0.5, 0.5), p(0.0, 0.0), p(1.0, 1.0)] {
        let mut s = Strokes::new();
        s.down(tap, 0);
        s.up();
        let r = rasterise(&s);
        let centre = (12..=15)
            .flat_map(|row| (12..=15).map(move |col| (row, col)))
            .map(|(row, col)| at(&r, row, col))
            .max()
            .unwrap_or(0);
        assert_that!(centre).is_greater_than_or_equal_to(200);
        for (row, col) in inked(&r) {
            assert_that!((12..=15).contains(&row)).is_true();
            assert_that!((12..=15).contains(&col)).is_true();
        }
    }
}

#[test]
fn rasterise_identical_points_draw_a_dot() {
    let mut s = Strokes::new();
    s.down(p(0.4, 0.4), 0);
    s.up();
    s.down(p(0.4, 0.4), 1);
    s.up();
    let r = rasterise(&s);
    assert_that!(r.iter().copied().max().unwrap_or(0)).is_greater_than_or_equal_to(200);
}

#[test]
fn rasterise_dense_and_sparse_sampling_match() {
    let sparse = rasterise(&line(&[p(0.1, 0.2), p(0.8, 0.7)]));
    let dense: std::vec::Vec<Point> = (0..=100)
        .map(|i| {
            let t = i as f32 / 100.0;
            p(0.1 + 0.7 * t, 0.2 + 0.5 * t)
        })
        .collect();
    let dense = rasterise(&line(&dense));
    for (a, b) in sparse.iter().zip(dense.iter()) {
        assert_that!((i32::from(*a) - i32::from(*b)).abs()).is_less_than_or_equal_to(16);
    }
}

// Regression (t-400): a long stroke is resampled whole, its tail is not cut off.
#[test]
fn rasterise_long_zigzag_keeps_its_tail() {
    let points: std::vec::Vec<Point> = (0..512)
        .map(|i| p(i as f32 / 511.0, if i % 2 == 0 { 0.0 } else { 0.4 }))
        .collect();
    let s = line(&points);
    let r = rasterise(&s);
    // bbox 1.0 x 0.4 maps to 20 x 8 px centred: x0 = 4, y0 = 10.
    for q in &points[510..] {
        let col: usize = 4 + (q.x * 20.0) as usize;
        let row: usize = 10 + (q.y * 20.0) as usize;
        let around = (row.saturating_sub(1)..=row + 1)
            .flat_map(|rr| {
                (col.saturating_sub(1)..=(col + 1).min(RASTER - 1)).map(move |cc| (rr, cc))
            })
            .map(|(rr, cc)| at(&r, rr, cc))
            .max()
            .unwrap_or(0);
        assert_that!(around).is_greater_than(100);
    }
}

#[test]
fn rasterise_fixed_strokes_hash_is_stable() {
    let r = rasterise(&bench_strokes());
    assert_that!(r.iter().filter(|v| **v > 0).count()).is_greater_than(50);
    // Pinned: the board bench (Task 4) must log this same hash.
    assert_that!(fnv1a(&r)).is_equal_to(17_404_413_281_833_781_328);
}

#[test]
fn fnv1a_matches_reference_vectors() {
    assert_that!(fnv1a(b"")).is_equal_to(0xcbf2_9ce4_8422_2325);
    assert_that!(fnv1a(b"a")).is_equal_to(0xaf63_dc4c_8601_ec8c);
}

// Regression (t-403): a small mark (a comma, an apostrophe) was blown up to
// 20 px like a letter, so `,` looked like `/` and `'` like `l` or `1`.
#[test]
fn rasterise_small_mark_keeps_its_size() {
    let r = rasterise(&line(&[p(0.5, 0.4), p(0.5, 0.55)]));
    let rows: std::vec::Vec<usize> = inked(&r)
        .filter(|&(row, col)| at(&r, row, col) > 100)
        .map(|(row, _)| row)
        .collect();
    let height = rows.iter().max().unwrap_or(&0) - rows.iter().min().unwrap_or(&0);
    // 0.15 of the box over the 0.3 floor: half the 20 px fit, centred on row 14.
    assert_that!((9..=11).contains(&height)).is_true();
    let rim = rows.iter().min().unwrap_or(&0) + rows.iter().max().unwrap_or(&0);
    assert_that!((26..=28).contains(&rim)).is_true();
}

#[test]
fn rasterise_mark_at_the_size_floor_fills_the_fit() {
    let r = rasterise(&line(&[p(0.5, 0.2), p(0.5, 0.5)]));
    let rows: std::vec::Vec<usize> = inked(&r)
        .filter(|&(row, col)| at(&r, row, col) > 100)
        .map(|(row, _)| row)
        .collect();
    let height = rows.iter().max().unwrap_or(&0) - rows.iter().min().unwrap_or(&0);
    assert_that!((19..=21).contains(&height)).is_true();
}
