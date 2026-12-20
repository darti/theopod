//! Whether a flash write would stall core 1's work (t-441).
//!
//! A write parks core 1 (`multicore_auto_park`): playback would stall, a
//! catalogue job would lose time. The settings owner and the radio read
//! [`busy`] (the settings owner reads [`job`] alone at sleep); the catalogue
//! job sets [`set_job`]. Depends only on `player`, so neither `settings` nor
//! `network` depends on the other for it.

use core::sync::atomic::{AtomicBool, Ordering};

/// A catalogue job (sync, covers or download) is running.
static JOB: AtomicBool = AtomicBool::new(false);

/// Records whether a catalogue job runs. A flag, not a count: one job at a
/// time (the network task's job loop).
pub(crate) fn set_job(running: bool) {
    JOB.store(running, Ordering::Release);
}

/// Whether a catalogue job is running.
pub(crate) fn job() -> bool {
    JOB.load(Ordering::Acquire)
}

/// Whether a flash write would stall playback or a job.
pub(crate) fn busy() -> bool {
    playing() || job()
}

/// Whether an episode plays: a write would stall its audio, not break it.
#[cfg(not(feature = "audio-bench"))]
fn playing() -> bool {
    super::player::status().episode.is_some()
}

/// No player in the audio bench.
#[cfg(feature = "audio-bench")]
fn playing() -> bool {
    false
}
