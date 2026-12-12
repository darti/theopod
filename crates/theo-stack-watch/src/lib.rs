//! Stack paint geometry and high-water tracking (t-328, t-330).
//!
//! Pure and `no_std`: the firmware paints a stack with [`PAINT`] and reads
//! its words back through a closure, so the logic here never touches memory.
//!
//! - [`Span`], [`PAINT`], [`GUARD_SKIP`]: which words of a stack are painted.
//! - [`HighWater`], [`Mark`]: deepest use found so far and when to report it.

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod high_water;
mod span;

pub use high_water::{HighWater, Mark};
pub use span::{GUARD_SKIP, PAINT, Span};

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod high_water_tests;
#[cfg(test)]
mod span_tests;
