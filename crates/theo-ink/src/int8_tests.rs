use crate::int8::{Conv, Dense, Requant, conv_pool_int8, dense_int8, requantize};
use crate::multiplier::quantize_multiplier;
use speculoos::prelude::*;

/// The requantisation of a real scale, as the build script computes it.
fn requant(scale: f64) -> Requant {
    let (multiplier, shift) = quantize_multiplier(scale);
    Requant { multiplier, shift }
}

#[test]
fn quantize_multiplier_one_is_half_q31_shifted_once() {
    assert_that!(quantize_multiplier(1.0)).is_equal_to((1 << 30, 1));
    assert_that!(quantize_multiplier(0.5)).is_equal_to((1 << 30, 0));
    assert_that!(quantize_multiplier(0.75)).is_equal_to((3 << 29, 0));
    assert_that!(quantize_multiplier(0.0)).is_equal_to((0, 0));
}

#[test]
fn quantize_multiplier_small_scale_has_negative_shift() {
    // 0.001 = 0.512 * 2^-9.
    let (multiplier, shift) = quantize_multiplier(0.001);
    assert_that!(shift).is_equal_to(-9);
    assert_that!(multiplier).is_equal_to(1_099_511_628);
}

#[test]
fn requantize_unit_scale_is_identity() {
    for x in [-70_000, -129, -1, 0, 1, 127, 70_000] {
        assert_that!(requantize(x, requant(1.0))).is_equal_to(x);
    }
}

#[test]
fn requantize_rounds_halves_up_like_gemmlowp() {
    let half = requant(0.5);
    assert_that!(requantize(3, half)).is_equal_to(2);
    assert_that!(requantize(5, half)).is_equal_to(3);
    assert_that!(requantize(-3, half)).is_equal_to(-1);
    assert_that!(requantize(-5, half)).is_equal_to(-2);
    // A right shift rounds the same way: 0.001 * 1500 = 1.5.
    assert_that!(requantize(1500, requant(0.001))).is_equal_to(2);
    assert_that!(requantize(1499, requant(0.001))).is_equal_to(1);
}

#[test]
fn conv2d_int8_matches_reference_case() {
    // 4x4 input, one channel; a 3x3 filter of ones sums each neighbourhood
    // ('same', zero outside). Unit scale, output zero point -128: the conv
    // values are 14 24 30 22 / 33 54 63 45 / 57 90 99 69 / 46 72 78 54,
    // and their 2x2 means 31.25 40 66.25 75 round to 31 40 66 75.
    let input: [u8; 16] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let conv = Conv {
        weights: &[1; 9],
        bias: &[0],
        requant: &[requant(1.0)],
        in_channels: 1,
        output_zero_point: -128,
    };
    let mut output = [0u8; 4];
    conv_pool_int8(&conv, &input, 4, &mut output);

    assert_that!(output).is_equal_to([31, 40, 66, 75]);
}

#[test]
fn conv_pool_int8_relu_clamps_negative_to_zero_point() {
    let input = [10u8; 4];
    let conv = Conv {
        weights: &[-1; 9],
        bias: &[0],
        requant: &[requant(1.0)],
        in_channels: 1,
        output_zero_point: -128,
    };
    let mut output = [9u8; 1];
    conv_pool_int8(&conv, &input, 2, &mut output);

    assert_that!(output).is_equal_to([0]);
}

#[test]
fn conv_pool_int8_odd_side_drops_last_row_and_column() {
    // 3x3 input pools to 1x1 from the top-left 2x2 conv values only: with
    // a centre-only filter those are the inputs 1 2 4 5, mean 3.
    let input: [u8; 9] = [1, 2, 200, 4, 5, 200, 200, 200, 200];
    let mut weights = [0i8; 9];
    weights[4] = 1;
    let conv = Conv {
        weights: &weights,
        bias: &[0],
        requant: &[requant(1.0)],
        in_channels: 1,
        output_zero_point: -128,
    };
    let mut output = [0u8; 1];
    conv_pool_int8(&conv, &input, 3, &mut output);

    assert_that!(output).is_equal_to([3]);
}

#[test]
fn conv_pool_int8_channels_interleave_per_pixel() {
    // Two input channels, two filters: filter 0 reads channel 0 at the
    // centre tap, filter 1 reads channel 1 there, with a bias of 1.
    let input: [u8; 8] = [1, 10, 2, 20, 3, 30, 4, 40];
    let mut weights = [0i8; 36];
    weights[4 * 2] = 1;
    weights[18 + 4 * 2 + 1] = 1;
    let conv = Conv {
        weights: &weights,
        bias: &[0, 1],
        requant: &[requant(1.0), requant(1.0)],
        in_channels: 2,
        output_zero_point: -128,
    };
    let mut output = [0u8; 2];
    conv_pool_int8(&conv, &input, 2, &mut output);

    // Means: (1+2+3+4)/4 = 2.5, which TFLite rounds away from zero in the
    // int8 domain (-125.5 -> -126), so 2; (11+21+31+41)/4 = 26.
    assert_that!(output).is_equal_to([2, 26]);
}

#[test]
fn dense_int8_adds_bias_and_output_zero_point() {
    let dense = Dense {
        weights: &[1, 2, -1, 0, 0, 1],
        bias: &[5, -3],
        requant: requant(1.0),
        output_zero_point: 10,
    };
    let mut output = [0i8; 2];
    dense_int8(&dense, &[3, 4, 5], &mut output);

    // 3 + 8 - 5 + 5 = 11 -> 21; 5 - 3 = 2 -> 12.
    assert_that!(output).is_equal_to([21, 12]);
}

#[test]
fn dense_int8_saturates_to_int8() {
    let dense = Dense {
        weights: &[127, -127],
        bias: &[0, 0],
        requant: requant(1.0),
        output_zero_point: 0,
    };
    let mut output = [0i8; 2];
    dense_int8(&dense, &[255], &mut output);

    assert_that!(output).is_equal_to([127, -128]);
}
