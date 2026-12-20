//! TFLite's fixed-point form of a real scale (`QuantizeMultiplier`), shared
//! by the build script, which bakes the model's scales, and the tests.

/// Splits `scale` into a Q31 multiplier and a power-of-two shift.
///
/// `scale = multiplier / 2^31 * 2^shift`, with `multiplier` in
/// `[2^30, 2^31)`; zero, subnormal and tiny scales give `(0, 0)`.
pub fn quantize_multiplier(scale: f64) -> (i32, i32) {
    const EXPONENT: u64 = 0x7ff << 52;
    let bits = scale.to_bits();
    let exponent = ((bits & EXPONENT) >> 52) as i32;
    if scale <= 0.0 || exponent == 0 {
        return (0, 0);
    }
    // frexp: scale = fraction * 2^shift with fraction in [0.5, 1).
    let fraction = f64::from_bits((bits & !EXPONENT) | (1022 << 52));
    let mut shift = exponent - 1022;
    // Positive, so truncating after adding a half rounds to nearest.
    let mut fixed = (fraction * f64::from(1u32 << 31) + 0.5) as i64;
    if fixed == 1 << 31 {
        fixed /= 2;
        shift += 1;
    }
    if shift < -31 {
        return (0, 0);
    }
    (fixed as i32, shift)
}
