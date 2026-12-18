//! Background walks the mirror task steps: the unfollow purge (ADR-0052)
//! and the erase of every episode (ADR-0053).
use core::sync::atomic::{AtomicU32, Ordering};

use embassy_time::Instant;
use theo_podcasts::{
    runtime::{Command, Reply},
    walk::{StepOutcome, StepReply, WalkState},
};

use super::{POLL, RETRY, storage, storage_ready};

/// Bumped by each unfollow: the purge runs until a `Done` asked after the
/// last bump, and once at boot to resume an interrupted one.
static UNFOLLOWS: AtomicU32 = AtomicU32::new(0);
/// Bumped by each erase request, like [`UNFOLLOWS`].
static ERASES: AtomicU32 = AtomicU32::new(0);

/// A walk of bounded catalogue steps, resumable after a reboot.
#[derive(Clone, Copy)]
pub(super) enum Walk {
    /// Forget the unfollowed shows' episodes (ADR-0052).
    Purge,
    /// Delete every erased episode's audio and mark it read (ADR-0053).
    Erase,
}

impl Walk {
    /// Runs the walk again: a request was committed.
    pub(super) fn request(self) {
        self.requests().fetch_add(1, Ordering::Release);
    }

    fn requests(self) -> &'static AtomicU32 {
        match self {
            Self::Purge => &UNFOLLOWS,
            Self::Erase => &ERASES,
        }
    }

    fn command(self) -> Command {
        match self {
            Self::Purge => Command::PurgeStep,
            Self::Erase => Command::EraseStep,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Purge => "unfollowed shows purge",
            Self::Erase => "episode erase",
        }
    }
}

/// Steps one [`Walk`] until `Done`; `Busy` and failures pause it.
pub(super) struct WalkDriver {
    walk: Walk,
    /// The pacing, decided in `theo_podcasts::walk` (host-tested).
    state: WalkState,
}

impl WalkDriver {
    /// A driver due at boot, to resume a walk a reboot interrupted.
    pub(super) fn new(walk: Walk) -> Self {
        Self {
            walk,
            state: WalkState::default(),
        }
    }

    /// Whether a step is due: a request not yet walked, no pause running,
    /// and storage that lists (no card, no walk either).
    pub(super) fn due(&self) -> bool {
        let requests = self.walk.requests().load(Ordering::Acquire);
        self.state.due(requests, micros(Instant::now().as_micros())) && storage_ready()
    }

    /// One bounded step; an episode playing or downloading pauses the walk
    /// for [`POLL`], a failure for [`RETRY`]. True when the step ended a
    /// walk that changed the catalogue, so the mirror lists again.
    pub(super) async fn step(&mut self) -> bool {
        // Read before asking: a request committed after this step's `Done`
        // bumps it again, so the walk runs once more.
        let asked = self.walk.requests().load(Ordering::Acquire);
        let name = self.walk.name();
        let reply = match storage::command(self.walk.command()).await {
            Ok(Reply::Pending) => StepReply::Pending,
            Ok(Reply::Done) => StepReply::Done,
            Ok(Reply::Busy) => StepReply::Busy,
            Ok(other) => {
                log::debug!("library: {name} step answered {}", other.name());
                StepReply::Failed
            }
            Err(()) => StepReply::Failed,
        };
        let now = micros(Instant::now().as_micros());
        match self.state.record(
            reply,
            asked,
            now,
            micros(POLL.as_micros()),
            micros(RETRY.as_micros()),
        ) {
            StepOutcome::Quiet => false,
            StepOutcome::Ended(steps) => {
                log::info!("library: {name} done in {steps} steps");
                true
            }
            StepOutcome::FirstBusy => {
                log::info!("library: {name} waits for an episode in use");
                false
            }
            StepOutcome::FirstFailure => {
                log::warn!("library: {name} step failed, retrying");
                false
            }
        }
    }
}

/// Embassy ticks (µs, since boot for an instant) as a `core` duration.
fn micros(ticks: u64) -> core::time::Duration {
    core::time::Duration::from_micros(ticks)
}
