use super::*;
use speculoos::prelude::*;

#[test]
fn rotation_request_flips_immediately_without_touch() {
    let mut rotation = Rotation::new();
    assert_that!(rotation.request()).is_equal_to(Some(Orientation::Landscape));
    assert_that!(rotation.orientation()).is_equal_to(Orientation::Landscape);
    assert_that!(rotation.request()).is_equal_to(Some(Orientation::Portrait));
}

#[test]
fn rotation_request_during_touch_waits_for_release() {
    let mut rotation = Rotation::new();
    assert_that!(rotation.pointer(true)).is_none();
    assert_that!(rotation.request()).is_none();
    assert_that!(rotation.orientation()).is_equal_to(Orientation::Portrait);
    assert_that!(rotation.pointer(false)).is_equal_to(Some(Orientation::Landscape));
    assert_that!(rotation.pointer(true)).is_none();
    assert_that!(rotation.pointer(false)).is_none();
}

#[test]
fn rotation_sizes_match_panel() {
    assert_that!(Orientation::Portrait.size()).is_equal_to((368, 448));
    assert_that!(Orientation::Landscape.size()).is_equal_to((448, 368));
}

// Regression (t-209): focus lost mid-press left the pointer down forever, so
// rotation stayed deferred; the focus loss now releases it.
#[test]
fn rotation_pointer_release_after_focus_loss_applies_flip_once() {
    let mut rotation = Rotation::new();
    let _ = rotation.pointer(true);
    assert_that!(rotation.request()).is_none();
    // Focus loss releases the pointer, then the real release may follow.
    assert_that!(rotation.pointer(false)).is_equal_to(Some(Orientation::Landscape));
    assert_that!(rotation.pointer(false)).is_none();
    assert_that!(rotation.request()).is_equal_to(Some(Orientation::Portrait));
}
