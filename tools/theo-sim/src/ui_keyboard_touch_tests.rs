//! Where a touch lands on the keyboard (t-380, t-390): the touch areas
//! partition the grid, and the bottom row reaches the screen edge.

use i_slint_backend_testing::ElementHandle;
use slint::{ComponentHandle, PhysicalSize};
use speculoos::prelude::*;

use super::super::find::tap_at;
use super::super::{LANDSCAPE, PORTRAIT};
use super::{Gallery, rect};

type Rect = (f32, f32, f32, f32);

/// The touch areas of the twelve grid keys (the eye's is narrower).
fn grid_touches(gallery: &Gallery) -> Vec<Rect> {
    ElementHandle::find_by_element_id(&gallery.window, "KeyCap::touch")
        .map(|e| rect(&e))
        .filter(|r| r.2 - r.0 >= 100.0)
        .collect()
}

fn contains(r: Rect, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.2 - 0.01 && b.0 < a.2 - 0.01 && a.1 < b.3 - 0.01 && b.1 < a.3 - 0.01
}

// Regression (t-390): the space bar caught the taps meant for the row
// below. No two touch areas overlap, and no point of the keyboard is in
// none.
fn touch_areas_partition_the_keyboard(size: PhysicalSize) {
    let gallery = Gallery::new(size);
    let touches = grid_touches(&gallery);
    assert_that!(touches.len()).is_equal_to(12);
    for (i, a) in touches.iter().enumerate() {
        for b in &touches[i + 1..] {
            assert_that!(overlaps(*a, *b)).is_false();
        }
    }
    let left = touches.iter().map(|r| r.0).fold(f32::MAX, f32::min);
    let right = touches.iter().map(|r| r.2).fold(0.0, f32::max);
    let top = touches.iter().map(|r| r.1).fold(f32::MAX, f32::min);
    let bottom = touches.iter().map(|r| r.3).fold(0.0, f32::max);
    assert_that!(left).is_less_than_or_equal_to(0.0);
    assert_that!(right).is_greater_than_or_equal_to(size.width as f32);
    let mut y = top + 0.5;
    while y < bottom {
        let mut x = 0.5;
        while x < size.width as f32 {
            let hits = touches.iter().filter(|r| contains(**r, x, y)).count();
            assert_that!(hits)
                .named(&format!("hits at {x},{y}"))
                .is_equal_to(1);
            x += 3.0;
        }
        y += 3.0;
    }
}

#[test]
fn keyboard_touch_areas_partition_the_keyboard_portrait() {
    touch_areas_partition_the_keyboard(PORTRAIT);
}

#[test]
fn keyboard_touch_areas_partition_the_keyboard_landscape() {
    touch_areas_partition_the_keyboard(LANDSCAPE);
}

// Regression (t-390): the space bar's lower edge, not the row below's top.
#[test]
fn keyboard_space_does_not_catch_the_row_below() {
    let gallery = Gallery::new(PORTRAIT);
    let space = gallery.rect("cell", 8);
    let x = (space.0 + space.2) / 2.0;
    // Just below the gap's middle: the row below (⇧).
    gallery.tap_xy(x, space.3 + 3.0);
    assert_that!(gallery.text()).is_equal_to(String::new());
    // Just above it: still the space bar.
    gallery.tap_xy(x, space.3 + 1.0);
    assert_that!(gallery.text()).is_equal_to(" ".to_owned());
}

fn bottom_taps_hit_the_bottom_row(size: PhysicalSize) {
    let gallery = Gallery::new(size);
    let ok = gallery.rect("ok", 0);
    let strip = size.height as f32 - ok.3;
    assert_that!(strip).is_greater_than_or_equal_to(8.0);
    tap_at(
        gallery.window.window(),
        (ok.0 + ok.2) / 2.0,
        size.height as f32 - 1.0,
    );
    gallery.wait(30);
    assert_that!(gallery.window.get_accepted_count()).is_equal_to(1);
}

#[test]
fn keyboard_bottom_strip_hits_the_row_portrait() {
    bottom_taps_hit_the_bottom_row(PORTRAIT);
}

#[test]
fn keyboard_bottom_strip_hits_the_row_landscape() {
    bottom_taps_hit_the_bottom_row(LANDSCAPE);
}
