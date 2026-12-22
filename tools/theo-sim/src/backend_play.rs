//! Lire on an episode not downloaded yet, and the line-up (t-474).
//!
//! Mirrors the firmware: `Backend::play` wants such an episode and remembers
//! it; it plays once downloaded. The line-up mirrors `Command::LinedUp`.
use super::{Backend, Download};

impl Backend {
    /// The episode Lire waits for, until it plays (t-474).
    #[must_use]
    pub fn play_pending(&self) -> Option<u32> {
        self.play_pending
    }

    /// Whether `episode` is lined up for download: in its show's window or
    /// asked for (`Command::LinedUp`).
    #[must_use]
    pub fn lined_up(&self, episode: u32) -> bool {
        self.wanted.contains(&episode)
            || self
                .episode(episode)
                .is_some_and(|e| self.window(e.show_id).iter().any(|w| w.id == episode))
    }

    /// Plays the pending episode once downloaded; drops it once it cannot
    /// be (played, failed, gone).
    pub(super) fn step_play_pending(&mut self) {
        let Some(id) = self.play_pending else {
            return;
        };
        match self.episode(id).map(|e| (e.played, e.download)) {
            Some((false, Download::Downloaded)) => self.play(id),
            Some((false, Download::Queued | Download::Downloading(_))) => {}
            _ => self.play_pending = None,
        }
    }
}
