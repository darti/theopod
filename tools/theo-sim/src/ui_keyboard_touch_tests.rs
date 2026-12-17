//! Where a touch lands on the keyboard (t-380): over the gaps, and in the
//! strip between the bottom row and the screen edge.

use slint::{ComponentHandle, PhysicalSize};
use speculoos::prelude::*;

use super::super::find::tap_at;
use super::super::{LANDSCAPE, PORTRAIT};
use super::Gallery;

/// A tap 1 px above the bottom edge of the window, under `id`'s centre.
fn tap_under(gallery: &Gallery, size: PhysicalSize, id: &str) {
    let r = gallery.rect(id, 0);
    tap_at(
        gallery.window.window(),
        (r.0 + r.2) / 2.0,
        size.height as f32 - 1.0,
    );
}

/// A tap 1 px above the bottom edge, under character key `nth`.
fn tap_under_key(gallery: &Gallery, size: PhysicalSize, nth: usize) {
    let r = gallery.rect("key", nth);
    tap_at(
        gallery.window.window(),
        (r.0 + r.2) / 2.0,
        size.height as f32 - 1.0,
    );
}

fn bottom_taps_hit_the_row(size: PhysicalSize) {
    let gallery = Gallery::new(size);
    // The premise: a strip with nothing drawn under the bottom row.
    let strip = size.height as f32 - gallery.rect("ok", 0).3;
    assert_that!(strip).is_greater_than_or_equal_to(8.0);

    // Letters: space, page (cells 15 to 19; ⇧ and the half key are above).
    tap_under(&gallery, size, "space");
    tap_under(&gallery, size, "page");
    // Digits: `!`, `?` (cells 15, 16), the half key.
    tap_under_key(&gallery, size, 15);
    tap_under_key(&gallery, size, 16);
    tap_under(&gallery, size, "half");
    gallery.key(0);
    // Third symbol sheet: its one-cell space, then page back to a–m.
    tap_under(&gallery, size, "half");
    tap_under(&gallery, size, "space");
    tap_under(&gallery, size, "page");
    gallery.key(0);
    tap_under(&gallery, size, "ok");

    assert_that!(gallery.text()).is_equal_to(" !?' a".to_string());
    assert_that!(gallery.window.get_accepted_count()).is_equal_to(1);
}

// Regression (t-380): the bottom row and the gaps missed taps on the board.
#[test]
fn keyboard_tap_under_each_bottom_key_hits_it_portrait() {
    bottom_taps_hit_the_row(PORTRAIT);
}

// Regression (t-380): the bottom row and the gaps missed taps on the board.
#[test]
fn keyboard_tap_under_each_bottom_key_hits_it_landscape() {
    bottom_taps_hit_the_row(LANDSCAPE);
}

// Regression (t-380): the bottom row and the gaps missed taps on the board.
#[test]
fn keyboard_tap_in_a_gap_hits_the_nearer_key() {
    let gallery = Gallery::new(PORTRAIT);
    let window = gallery.window.window();
    let a = gallery.rect("key", 0);
    let (cx, cy) = ((a.0 + a.2) / 2.0, (a.1 + a.3) / 2.0);
    tap_at(window, a.2 + 1.0, cy);
    tap_at(window, a.2 + 3.0, cy);
    tap_at(window, cx, a.3 + 1.0);
    tap_at(window, cx, a.3 + 3.0);
    assert_that!(gallery.text()).is_equal_to("abaf".to_string());
}

#[test]
fn keyboard_tap_outside_the_grid_types_nothing() {
    let gallery = Gallery::new(PORTRAIT);
    let a = gallery.rect("key", 0);
    tap_at(gallery.window.window(), a.0 - 3.0, (a.1 + a.3) / 2.0);
    assert_that!(gallery.text()).is_equal_to(String::new());
}
