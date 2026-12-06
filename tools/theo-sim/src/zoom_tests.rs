use super::*;
use speculoos::prelude::*;

// Regression (t-242): with SLINT_SCALE_FACTOR=1 the control window was drawn
// at half size on Retina displays.
#[test]
fn zoom_control_zoom_retina_factor_doubles() {
    assert_that!(control_zoom(Some(2.0), 1.0)).is_equal_to(2.0);
}

#[test]
fn zoom_control_zoom_fractional_factor_is_kept() {
    assert_that!(control_zoom(Some(1.5), 1.0)).is_equal_to(1.5);
}

#[test]
fn zoom_control_zoom_factor_already_applied_by_slint_is_one() {
    assert_that!(control_zoom(Some(2.0), 2.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_unknown_factor_is_one() {
    assert_that!(control_zoom(None, 1.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_bounds_are_kept() {
    assert_that!(control_zoom(Some(1.0), 1.0)).is_equal_to(1.0);
    assert_that!(control_zoom(Some(4.0), 1.0)).is_equal_to(4.0);
}

#[test]
fn zoom_control_zoom_sub_one_factor_is_one() {
    assert_that!(control_zoom(Some(0.5), 1.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_negative_factor_is_one() {
    assert_that!(control_zoom(Some(-2.0), 1.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_huge_factor_is_four() {
    assert_that!(control_zoom(Some(9.0), 1.0)).is_equal_to(4.0);
}

#[test]
fn zoom_control_zoom_nan_factor_is_one() {
    assert_that!(control_zoom(Some(f64::NAN), 1.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_infinite_factor_is_one() {
    assert_that!(control_zoom(Some(f64::INFINITY), 1.0)).is_equal_to(1.0);
}

#[test]
fn zoom_control_zoom_degenerate_slint_factor_is_ignored() {
    assert_that!(control_zoom(Some(2.0), 0.0)).is_equal_to(2.0);
}

#[test]
fn zoom_physical_logical_size_is_rounded() {
    assert_that!(physical(840.0, 519.6, 1.0)).is_equal_to(PhysicalSize::new(840, 520));
}

#[test]
fn zoom_physical_slint_factor_scales() {
    assert_that!(physical(420.0, 260.0, 2.0)).is_equal_to(PhysicalSize::new(840, 520));
}

#[test]
fn zoom_physical_degenerate_size_is_one_pixel() {
    assert_that!(physical(0.0, f32::NAN, 1.0)).is_equal_to(PhysicalSize::new(1, 1));
}

#[test]
fn zoom_control_zoom_nan_negative_or_infinite_slint_factor_is_ignored() {
    for slint in [f32::NAN, -2.0, f32::INFINITY, f32::NEG_INFINITY] {
        assert_that!(control_zoom(Some(2.0), slint)).is_equal_to(2.0);
    }
}

#[test]
fn zoom_control_zoom_fractional_factor_already_applied_by_slint_is_one() {
    assert_that!(control_zoom(Some(1.5), 1.5)).is_equal_to(1.0);
}

#[test]
fn zoom_physical_huge_size_is_clamped() {
    assert_that!(physical(1e12, f32::INFINITY, 1.0)).is_equal_to(PhysicalSize::new(16_384, 16_384));
}

#[test]
fn zoom_physical_negative_or_sub_pixel_size_is_one_pixel() {
    assert_that!(physical(-5.0, 0.4, 1.0)).is_equal_to(PhysicalSize::new(1, 1));
    assert_that!(physical(f32::NEG_INFINITY, 0.6, 1.0)).is_equal_to(PhysicalSize::new(1, 1));
}

#[test]
fn zoom_physical_one_and_a_half_pixels_round_up() {
    assert_that!(physical(1.0, 1.5, 1.0)).is_equal_to(PhysicalSize::new(1, 2));
}

#[test]
fn zoom_physical_degenerate_scale_is_one_pixel() {
    assert_that!(physical(420.0, 260.0, 0.0)).is_equal_to(PhysicalSize::new(1, 1));
    assert_that!(physical(420.0, 260.0, f32::NAN)).is_equal_to(PhysicalSize::new(1, 1));
}

// Regression (t-242): with SLINT_SCALE_FACTOR=1 on Retina, the control
// window opened at half size, then each live reload doubled its height. The
// simulator applies `control_fit` at every tick (`fit_windows`, main.rs);
// that wiring needs a live window and was checked by hand.
#[test]
fn zoom_control_fit_retina_doubles_zoom_and_size() {
    let fit = control_fit(Some(2.0), 1.0, 1.0, (420.0, 260.0));
    assert_that!(fit).is_equal_to(ControlFit {
        zoom: Some(2.0),
        size: PhysicalSize::new(840, 520),
    });
}

#[test]
fn zoom_control_fit_unchanged_zoom_is_not_reset() {
    let fit = control_fit(Some(2.0), 1.0, 2.0, (420.0, 260.0));
    assert_that!(fit).is_equal_to(ControlFit {
        zoom: None,
        size: PhysicalSize::new(840, 520),
    });
}

#[test]
fn zoom_control_fit_unknown_native_factor_keeps_current_zoom() {
    let fit = control_fit(None, 1.0, 2.0, (420.0, 260.0));
    assert_that!(fit).is_equal_to(ControlFit {
        zoom: None,
        size: PhysicalSize::new(840, 520),
    });
}

#[test]
fn zoom_control_fit_slint_factor_scales_size_not_zoom() {
    let fit = control_fit(Some(2.0), 2.0, 1.0, (420.0, 260.0));
    assert_that!(fit).is_equal_to(ControlFit {
        zoom: None,
        size: PhysicalSize::new(840, 520),
    });
}

#[test]
fn zoom_resize_to_doubled_window_is_restored() {
    let wanted = PhysicalSize::new(840, 520);
    assert_that!(resize_to(PhysicalSize::new(1280, 1040), wanted)).is_equal_to(Some(wanted));
}

#[test]
fn zoom_resize_to_window_at_size_is_left_alone() {
    let wanted = PhysicalSize::new(840, 520);
    assert_that!(resize_to(wanted, wanted)).is_none();
}
