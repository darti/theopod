//! Fixtures the board bench (`just ink-bench`) shares with host tests.

use crate::classes::{RASTER, Raster};

pub use crate::raster::{bench_strokes, fnv1a};

/// `fnv1a(&rasterise(&bench_strokes()))`, pinned on the host.
pub const BENCH_HASH: u64 = 17_404_413_281_833_781_328;

/// The sidecar probes: per probe, 784 raster bytes then the expected argmax.
const PROBES: &[u8] = include_bytes!("../model/probes.bin");

const RECORD: usize = RASTER * RASTER + 1;

/// Iterates over the sidecar probes as (raster, expected argmax).
pub fn probes() -> impl Iterator<Item = (Raster, usize)> {
    PROBES.as_chunks::<RECORD>().0.iter().filter_map(|record| {
        let (raster, [argmax]) = record.split_last_chunk::<1>()?;
        Some((Raster::try_from(raster).ok()?, usize::from(*argmax)))
    })
}
