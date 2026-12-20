//! The int8 CNN of `model/ink.tflite`, run by the kernels of `int8`.
//!
//! `build.rs` bakes the model's weights and scales into constants (t-411).

use crate::classes::{CLASS_COUNT, RASTER, Raster, Scores};
use crate::int8::{Conv, Dense, Requant, conv_pool_int8, conv_pool_rows, dense_int8};

include!(concat!(env!("OUT_DIR"), "/model.rs"));

const _: &[u8] = include_bytes!("../model/ink.tflite");

/// Activations after each convolution and pooling: 14x14x16, 7x7x32, 3x3x48.
const POOL1: usize = 14 * 14 * 16;
const POOL2: usize = 7 * 7 * 32;
const POOL3: usize = 3 * 3 * 48;

/// Scores a raster against every class (logits: only their order matters).
pub fn classify(raster: &Raster) -> Scores {
    // The input's scale is 1/255 and its zero point -128: the raster is
    // already `q - zero_point`.
    let mut pool1 = [0u8; POOL1];
    let mut pool2 = [0u8; POOL2];
    let mut pool3 = [0u8; POOL3];
    conv_pool_int8(&CONV1, raster, RASTER, &mut pool1);
    conv_pool_int8(&CONV2, &pool1, RASTER / 2, &mut pool2);
    conv_pool_int8(&CONV3, &pool2, RASTER / 4, &mut pool3);
    let mut logits = [0i8; CLASS_COUNT];
    dense_int8(&DENSE, &pool3, &mut logits);
    scores_of(&logits)
}

/// Real scores of the int8 logits.
fn scores_of(logits: &[i8; CLASS_COUNT]) -> Scores {
    let mut scores = [0.0; CLASS_COUNT];
    for (score, &q) in scores.iter_mut().zip(logits.iter()) {
        // Exact: |q - zero point| < 256.
        *score = (i32::from(q) - OUTPUT_ZERO_POINT) as f32 * OUTPUT_SCALE;
    }
    scores
}

/// Pooled rows of each convolution: one step each, then one for the dense.
const ROWS: [usize; 3] = [RASTER / 2, RASTER / 4, RASTER / 8];

/// A classification run one slice at a time (t-417).
///
/// [`classify`] takes tens of milliseconds on the board; each
/// [`Classification::step`] computes one pooled row of one layer (or the
/// dense layer), so a caller can yield between steps.
pub struct Classification {
    raster: Raster,
    pool1: [u8; POOL1],
    pool2: [u8; POOL2],
    pool3: [u8; POOL3],
    /// Steps taken so far.
    done: usize,
    scores: Option<Scores>,
}

impl Classification {
    /// Steps to the scores: one per pooled row, plus the dense layer.
    pub const STEPS: usize = ROWS[0] + ROWS[1] + ROWS[2] + 1;

    /// Starts classifying `raster`.
    pub fn new(raster: &Raster) -> Self {
        Self {
            raster: *raster,
            pool1: [0; POOL1],
            pool2: [0; POOL2],
            pool3: [0; POOL3],
            done: 0,
            scores: None,
        }
    }

    /// The raster being classified.
    pub fn raster(&self) -> &Raster {
        &self.raster
    }

    /// Runs the next slice; the scores once the last one ran (and after).
    pub fn step(&mut self) -> Option<Scores> {
        if self.scores.is_some() {
            return self.scores;
        }
        let step = self.done;
        self.done += 1;
        let [one, two, three] = ROWS;
        if step < one {
            conv_pool_rows(
                &CONV1,
                &self.raster,
                RASTER,
                &mut self.pool1,
                step..step + 1,
            );
        } else if step < one + two {
            let r = step - one;
            conv_pool_rows(&CONV2, &self.pool1, RASTER / 2, &mut self.pool2, r..r + 1);
        } else if step < one + two + three {
            let r = step - one - two;
            conv_pool_rows(&CONV3, &self.pool2, RASTER / 4, &mut self.pool3, r..r + 1);
        } else {
            let mut logits = [0i8; CLASS_COUNT];
            dense_int8(&DENSE, &self.pool3, &mut logits);
            self.scores = Some(scores_of(&logits));
        }
        self.scores
    }
}
