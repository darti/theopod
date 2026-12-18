//! Erasing every episode (t-383, ADR-0053): the fake catalogue forgets the
//! audio at once, where the firmware erases in background steps.

use super::{Backend, Download, Playback};

impl Backend {
    /// Stops playback, then marks every episode read and without audio.
    ///
    /// Mirrors `erased` (theo-podcasts catalogue_erase.rs) as the contract
    /// shows it: a downloaded, downloading or queued episode lists as
    /// queued and read, so it never downloads again; a failed one stays
    /// failed. Shows, positions and the Wake playlist stay.
    pub fn erase_all(&mut self) {
        self.current = None;
        self.playback = Playback::Stopped;
        for e in &mut self.episodes {
            e.played = true;
            if e.download != Download::Failed {
                e.download = Download::Queued;
            }
        }
    }
}

#[cfg(test)]
#[path = "backend_erase_tests.rs"]
mod backend_erase_tests;
