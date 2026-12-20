//! Int8 kernels for the handwriting CNN, rounding as TFLite's reference
//! kernels do (t-411, ADR-0057).
//!
//! Activations are kept as `q - zero_point`: after a ReLU that is
//! `0..=255`, so a `u8`, and the padding of a 'same' convolution is 0.
//! Weights are symmetric (zero point 0), as TFLite exports them.

use core::ops::Range;

/// The largest `3 * 3 * in_channels` a convolution may have.
const MAX_TAPS: usize = 9 * 64;

/// A real scale as a Q31 multiplier and a power-of-two shift.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Requant {
    /// Q31 multiplier, in `[2^30, 2^31)` (or 0).
    pub multiplier: i32,
    /// Power-of-two exponent: left if positive, right if negative.
    pub shift: i32,
}

/// A 3x3 'same' convolution (stride 1) with a fused ReLU.
pub(crate) struct Conv<'a> {
    /// `[out][3][3][in]`.
    pub weights: &'a [i8],
    /// One per output channel, in the accumulator's scale.
    pub bias: &'a [i32],
    /// One per output channel: input scale * weight scale / output scale.
    pub requant: &'a [Requant],
    /// Channels of each input pixel.
    pub in_channels: usize,
    /// Zero point of the output (and of the pooling after it).
    pub output_zero_point: i32,
}

/// A fully connected layer without activation.
pub(crate) struct Dense<'a> {
    /// `[out][in]`.
    pub weights: &'a [i8],
    /// One per output, in the accumulator's scale.
    pub bias: &'a [i32],
    /// Input scale * weight scale / output scale.
    pub requant: Requant,
    /// Zero point of the output.
    pub output_zero_point: i32,
}

/// Multiplies `x` by a fixed-point scale (`MultiplyByQuantizedMultiplier`).
pub(crate) fn requantize(x: i32, requant: Requant) -> i32 {
    let left = requant.shift.max(0);
    let right = -requant.shift.min(0);
    rounding_divide_by_pot(
        doubling_high_mul(x.saturating_mul(1 << left), requant.multiplier),
        right,
    )
}

/// gemmlowp's `SaturatingRoundingDoublingHighMul`.
fn doubling_high_mul(a: i32, b: i32) -> i32 {
    if a == i32::MIN && b == i32::MIN {
        return i32::MAX;
    }
    let ab = i64::from(a) * i64::from(b);
    let nudge = if ab >= 0 { 1 << 30 } else { 1 - (1 << 30) };
    // Truncates towards zero, as C++ does; always within i32.
    i32::try_from((ab + nudge) / (1 << 31)).unwrap_or(i32::MAX)
}

/// gemmlowp's `RoundingDivideByPOT`.
fn rounding_divide_by_pot(x: i32, exponent: i32) -> i32 {
    let mask = (1i32 << exponent) - 1;
    let remainder = x & mask;
    let threshold = (mask >> 1) + i32::from(x < 0);
    (x >> exponent) + i32::from(remainder > threshold)
}

/// Convolves `input` (`side` x `side` x `in_channels`), then averages 2x2
/// blocks ('valid', stride 2) into `output` (`side / 2` squared x out).
pub(crate) fn conv_pool_int8(conv: &Conv<'_>, input: &[u8], side: usize, output: &mut [u8]) {
    conv_pool_rows(conv, input, side, output, 0..side / 2);
}

/// [`conv_pool_int8`] for the pooled rows `rows` only; the rest of `output`
/// is left as it is.
///
/// Fused so that only a pooled pixel's four convolutions are ever held;
/// an odd last row and column, which the pooling drops, are not computed.
/// The four share each weight load, which halves the work per MAC.
pub(crate) fn conv_pool_rows(
    conv: &Conv<'_>,
    input: &[u8],
    side: usize,
    output: &mut [u8],
    rows: Range<usize>,
) {
    let channels = conv.bias.len();
    let taps = 9 * conv.in_channels;
    let half = side / 2;
    let zero = conv.output_zero_point;
    // ReLU: nothing below the real zero.
    let low = zero.max(-128);
    let mut patches = [[0u8; MAX_TAPS]; 4];
    let pixels = output.chunks_exact_mut(channels).take(half * half);
    for (pixel, out) in pixels
        .enumerate()
        .skip(rows.start * half)
        .take(rows.len() * half)
    {
        let (py, px) = (pixel / half, pixel % half);
        for (patch, (dy, dx)) in patches.iter_mut().zip([(0, 0), (0, 1), (1, 0), (1, 1)]) {
            let at = (2 * py + dy, 2 * px + dx);
            gather(input, side, conv.in_channels, at, &mut patch[..taps]);
        }
        let [a, b, c, d] = &patches;
        let (a, b, c, d) = (&a[..taps], &b[..taps], &c[..taps], &d[..taps]);
        let filters = conv.weights.chunks_exact(taps);
        for (((value, filter), &bias), &requant) in
            out.iter_mut().zip(filters).zip(conv.bias).zip(conv.requant)
        {
            let mut acc = [bias; 4];
            for ((((&w, &a), &b), &c), &d) in filter.iter().zip(a).zip(b).zip(c).zip(d) {
                let w = i32::from(w);
                acc[0] += i32::from(a) * w;
                acc[1] += i32::from(b) * w;
                acc[2] += i32::from(c) * w;
                acc[3] += i32::from(d) * w;
            }
            let sum: i32 = acc
                .iter()
                .map(|&acc| (requantize(acc, requant) + zero).clamp(low, 127))
                .sum();
            // TFLite's average: halves round away from zero.
            let mean = if sum > 0 {
                (sum + 2) / 4
            } else {
                (sum - 2) / 4
            };
            *value = u8::try_from(mean.clamp(low, 127) - zero).unwrap_or(0);
        }
    }
}

/// Copies the 3x3 neighbourhood of `(y, x)` into `patch`, zero outside.
fn gather(input: &[u8], side: usize, channels: usize, (y, x): (usize, usize), patch: &mut [u8]) {
    for (tap, dst) in patch.chunks_exact_mut(channels).enumerate() {
        let (sy, sx) = ((y + tap / 3).wrapping_sub(1), (x + tap % 3).wrapping_sub(1));
        if sy < side && sx < side {
            let at = (sy * side + sx) * channels;
            dst.copy_from_slice(&input[at..at + channels]);
        } else {
            dst.fill(0);
        }
    }
}

/// Sums `a[i] * w[i]`.
fn dot(a: &[u8], w: &[i8]) -> i32 {
    a.iter()
        .zip(w)
        .map(|(&a, &w)| i32::from(a) * i32::from(w))
        .sum()
}

/// Applies `dense` to `input`, writing one int8 per output.
pub(crate) fn dense_int8(dense: &Dense<'_>, input: &[u8], output: &mut [i8]) {
    let rows = dense.weights.chunks_exact(input.len());
    for ((out, row), &bias) in output.iter_mut().zip(rows).zip(dense.bias) {
        let acc = bias + dot(input, row);
        let q = requantize(acc, dense.requant) + dense.output_zero_point;
        *out = i8::try_from(q.clamp(-128, 127)).unwrap_or(0);
    }
}
