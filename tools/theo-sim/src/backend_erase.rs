//! Erasing every episode (t-383, ADR-0053): the fake catalogue forgets the
//! audio at once, where the firmware erases in background steps; its
//! status shows `Erasing` a few seconds, so the banner can be seen (t-394).

use super::{Backend, Download, Playback};

/// How long the fake erase shows as running.
pub(super) const ERASE_SECONDS: u64 = 3;

/// Where the erase of every episode stands (`Pod.erase-state`, t-394).
/// Named after the contract's `EraseState`: theo-sim does not depend on
/// `theo_podcasts::walk::WalkStatus`, the firmware's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EraseStatus {
    /// None requested, or finished.
    #[default]
    Idle,
    /// Running.
    Erasing,
    /// Refused: no card.
    Failed,
}

/// The fake erase: its status, and the seconds left while running.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EraseRun {
    status: EraseStatus,
    left_s: u64,
}

impl EraseRun {
    /// A run from now, or restarted.
    fn start() -> Self {
        Self {
            status: EraseStatus::Erasing,
            left_s: ERASE_SECONDS,
        }
    }

    /// A request refused.
    fn fail(&mut self) {
        self.status = EraseStatus::Failed;
    }

    /// One simulated second.
    pub(super) fn step(&mut self) {
        if self.status == EraseStatus::Erasing {
            self.left_s = self.left_s.saturating_sub(1);
            if self.left_s == 0 {
                self.status = EraseStatus::Idle;
            }
        }
    }
}

impl Backend {
    /// Stops playback, then marks every episode read and without audio.
    ///
    /// Mirrors `erased` (theo-podcasts catalogue_erase.rs) as the contract
    /// shows it: a downloaded, downloading or queued episode lists as
    /// queued and read, so it never downloads again; a failed one stays
    /// failed. Shows, positions and the Wake playlist stay. Without a card
    /// it fails and changes nothing; again while running, it restarts.
    pub fn erase_all(&mut self) {
        if !self.storage_ready() {
            self.erase.fail();
            return;
        }
        self.erase = EraseRun::start();
        self.current = None;
        self.playback = Playback::Stopped;
        for e in &mut self.episodes {
            e.played = true;
            if e.download != Download::Failed {
                e.download = Download::Queued;
            }
        }
    }

    /// Where the erase of every episode stands.
    #[must_use]
    pub fn erase_status(&self) -> EraseStatus {
        self.erase.status
    }
}

#[cfg(test)]
#[path = "backend_erase_tests.rs"]
mod backend_erase_tests;
