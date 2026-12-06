//! Window sizes and control-window zoom from the host display's scale factor.

use slint::PhysicalSize;

/// Largest zoom applied, against absurd values from the windowing system.
const MAX_ZOOM: f32 = 4.0;

/// Zoom for the control window from the native and Slint scale factors.
///
/// `SLINT_SCALE_FACTOR=1` keeps the device window at one pixel per board
/// pixel; the control window scales back by the part of the native factor
/// (2 on Retina) Slint does not apply. Unknown, non-finite or sub-1 results
/// give 1.
#[must_use]
pub fn control_zoom(native: Option<f64>, slint: f32) -> f32 {
    let slint = if slint.is_finite() && slint > 0.0 {
        slint
    } else {
        1.0
    };
    match native {
        #[expect(clippy::cast_possible_truncation, reason = "clamped to 1..=4")]
        Some(factor) if factor.is_finite() => (factor as f32 / slint).clamp(1.0, MAX_ZOOM),
        _ => 1.0,
    }
}

/// Physical size of a `width` x `height` logical window at `scale`.
///
/// Rounded; each side is at least 1 and at most 16384.
#[must_use]
pub fn physical(width: f32, height: f32, scale: f32) -> PhysicalSize {
    PhysicalSize::new(pixels(width * scale), pixels(height * scale))
}

/// Largest side asked of the window system, against absurd sizes.
const MAX_PIXELS: u32 = 16_384;

/// Control-window zoom and size wanted at one tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlFit {
    /// New zoom to set, `None` to keep the current one.
    pub zoom: Option<f32>,
    /// Physical size of the window at the resulting zoom.
    pub size: PhysicalSize,
}

/// Zoom and size of the control window, `base` logical size at zoom 1.
///
/// `native` is unknown until winit has created the window: the zoom then
/// stays `current`. The zoom is only reset when it changes.
#[must_use]
pub fn control_fit(native: Option<f64>, slint: f32, current: f32, base: (f32, f32)) -> ControlFit {
    let wanted = native.map(|_| control_zoom(native, slint));
    let zoom = wanted.filter(|z| (z - current).abs() > f32::EPSILON);
    let applied = wanted.unwrap_or(current);
    ControlFit {
        zoom,
        size: physical(base.0 * applied, base.1 * applied, slint),
    }
}

/// Size to give a window now at `current` that should be `wanted`.
///
/// `None` when it already has it, so a resize is never sent for nothing.
#[must_use]
pub fn resize_to(current: PhysicalSize, wanted: PhysicalSize) -> Option<PhysicalSize> {
    (current != wanted).then_some(wanted)
}

fn pixels(length: f32) -> u32 {
    if length.is_nan() || length < 1.0 {
        return 1;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at least 1 and rounded; `as` saturates, then clamped"
    )]
    (length.round() as u32).min(MAX_PIXELS)
}

#[cfg(test)]
#[path = "zoom_tests.rs"]
mod zoom_tests;
