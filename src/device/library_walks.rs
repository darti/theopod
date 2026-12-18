//! Background walks the mirror task steps: the unfollow purge (ADR-0052)
//! and the erase of every episode (ADR-0053).
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use embassy_time::Instant;
use theo_podcasts::{
    runtime::{Command, Reply},
    walk::{StepOutcome, StepReply, WalkState, WalkStatus},
};

use super::{POLL, RETRY, storage, storage_ready};

/// Bumped by each unfollow: the purge runs until a `Done` asked after the
/// last bump, and once at boot to resume an interrupted one.
static UNFOLLOWS: AtomicU32 = AtomicU32::new(0);
/// Bumped by each erase request, like [`UNFOLLOWS`].
static ERASES: AtomicU32 = AtomicU32::new(0);

/// The erase's [`WalkStatus`] shown by the UI (t-394), as a byte:
/// `Idle` until a request, or a step resuming an interrupted erase.
///
/// Written by requests and by the driver's steps: each writer stores, then
/// reads (or bumps) `ERASES`, all `SeqCst`, so the last store reflects the
/// last request (see [`Walk::request`] and `WalkDriver::publish`).
static ERASE_STATUS: AtomicU8 = AtomicU8::new(WalkStatus::Idle.to_u8());

/// Where the erase of every episode stands (t-394).
pub(super) fn erase_status() -> WalkStatus {
    WalkStatus::from_u8(ERASE_STATUS.load(Ordering::SeqCst)).unwrap_or(WalkStatus::Failing)
}

/// An erase request was lost (queue full) or refused: failing until the
/// next request. An erase already running stays running: it erases what
/// the lost request would have.
pub(super) fn erase_failed() {
    // Err: already running or failing, both kept.
    let _ = ERASE_STATUS.compare_exchange(
        WalkStatus::Idle.to_u8(),
        WalkStatus::Failing.to_u8(),
        Ordering::SeqCst,
        Ordering::SeqCst,
    );
}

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
        self.requests().fetch_add(1, Ordering::SeqCst);
        if matches!(self, Self::Erase) {
            // After the bump: a step publishing for the previous request
            // either stores before this (its recheck missed the bump) or
            // sees the bump and publishes `Running` itself.
            ERASE_STATUS.store(WalkStatus::Running.to_u8(), Ordering::SeqCst);
        }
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
        let outcome = self.state.record(
            reply,
            asked,
            now,
            micros(POLL.as_micros()),
            micros(RETRY.as_micros()),
        );
        if matches!(self.walk, Walk::Erase) {
            self.publish();
        }
        match outcome {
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

    /// Publishes the erase's status. A request committed meanwhile is seen
    /// on the recheck (one more turn per request, so bounded), or stores
    /// its `Running` after this.
    fn publish(&self) {
        let requests = self.walk.requests();
        let mut seen = requests.load(Ordering::SeqCst);
        loop {
            ERASE_STATUS.store(self.state.status(seen).to_u8(), Ordering::SeqCst);
            let now = requests.load(Ordering::SeqCst);
            if now == seen {
                break;
            }
            seen = now;
        }
    }
}

/// Embassy ticks (µs, since boot for an instant) as a `core` duration.
fn micros(ticks: u64) -> core::time::Duration {
    core::time::Duration::from_micros(ticks)
}
