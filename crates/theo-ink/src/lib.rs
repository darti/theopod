//! Handwriting input of the Theo Pod (t-396).
//!
//! Strokes drawn with a finger become a 28x28 raster that an int8 CNN
//! (hand-written kernels, feature `classifier`) scores against 65 classes; the input
//! mode picks which of them can be typed.

#![no_std]
#![deny(missing_docs, unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod bench;
mod classes;
#[cfg(feature = "classifier")]
mod classify;
mod collect;
#[cfg(feature = "classifier")]
mod int8;
pub mod overlay;
mod position;
pub mod raster;
mod recogniser;
mod record;
mod select;
mod session;
pub mod strokes;

pub use classes::{CLASS_COUNT, Class, Mode, RASTER, Raster, Scores};
#[cfg(feature = "classifier")]
pub use classify::{Classification, classify};
pub use collect::Schedule;
pub use raster::rasterise;
pub use recogniser::END_OF_CHAR_MS;
pub use record::{EncodeError, MIN_RECORD_LEN, encode};
pub use select::{Candidates, recognised, select};
pub use session::{Control, Edit, InkSession, ShiftState};
pub use strokes::{Point, Strokes};

#[cfg(test)]
mod bench_tests;
#[cfg(test)]
mod classes_tests;
#[cfg(all(test, feature = "classifier"))]
mod classify_tests;
#[cfg(test)]
mod collect_tests;
#[cfg(all(test, feature = "classifier"))]
mod int8_tests;
#[cfg(all(test, feature = "classifier"))]
mod multiplier;
#[cfg(test)]
mod overlay_glue_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
mod path_tests;
#[cfg(test)]
mod position_tests;
#[cfg(test)]
mod raster_tests;
#[cfg(test)]
mod recogniser_tests;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod select_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod sidecar_tests;
#[cfg(test)]
mod strokes_tests;
