//! When a background walk of bounded steps runs (ADR-0052, ADR-0053).
//!
//! The unfollow purge and the erase of every episode are walks: a request
//! commits, then the owner repeats a step until it answers done. The
//! firmware counts requests in an atomic and keeps a [`WalkState`] per walk;
//! this module decides from both when the next step is due, so the pacing
//! is tested on the host. Times are offsets from any fixed origin (boot).
use core::time::Duration;

/// What one step of a walk answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepReply {
    /// One bounded step made: send it again.
    Pending,
    /// Nothing left to do.
    Done,
    /// The next item is in use (playing or downloading).
    Busy,
    /// The step failed, or answered something else.
    Failed,
}

/// What the driver should do after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    /// Nothing to report.
    Quiet,
    /// The walk ended after this many `Pending` steps: the catalogue
    /// changed, so the mirror lists again and logs it.
    Ended(u32),
    /// The first `Busy` in a row: log that the walk waits (an episode
    /// playing holds it until playback ends).
    FirstBusy,
    /// The first failure in a row: log it (later ones stay quiet).
    FirstFailure,
}

/// One walk's progress as its driver sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WalkState {
    /// The request count when the last `Done` was asked; `None` until the
    /// first, so a walk interrupted by a reboot resumes.
    done_at: Option<u32>,
    /// No step before this time after `Busy` or a failure, unless the
    /// request count moves past the value it holds: a new request.
    paused: Option<(Duration, u32)>,
    /// `Pending` steps since the last `Done`.
    steps: u32,
    /// The last step answered `Busy`.
    busy: bool,
    /// The last step failed.
    failing: bool,
}

impl WalkState {
    /// Whether a step is due at `now` with `requests` committed so far.
    #[must_use]
    pub fn due(&self, requests: u32, now: Duration) -> bool {
        self.done_at != Some(requests)
            && self
                .paused
                .is_none_or(|(until, at)| at != requests || now >= until)
    }

    /// Records the `reply` to a step asked with `asked` requests at `now`.
    ///
    /// The caller reads `asked` before sending the step: a request
    /// committed after its `Done` bumps the count, so the walk runs once
    /// more. `Busy` pauses for `busy`, a failure for `retry`. Each
    /// `Pending` commits, so `Ended` (at least one `Pending` since the
    /// last `Done`) is how a walk that changed the catalogue ends.
    pub fn record(
        &mut self,
        reply: StepReply,
        asked: u32,
        now: Duration,
        busy: Duration,
        retry: Duration,
    ) -> StepOutcome {
        self.paused = None;
        let first_busy = !self.busy;
        let first_failure = !self.failing;
        self.busy = reply == StepReply::Busy;
        self.failing = reply == StepReply::Failed;
        match reply {
            StepReply::Pending => {
                self.steps = self.steps.saturating_add(1);
                StepOutcome::Quiet
            }
            StepReply::Done => {
                self.done_at = Some(asked);
                match core::mem::take(&mut self.steps) {
                    0 => StepOutcome::Quiet,
                    steps => StepOutcome::Ended(steps),
                }
            }
            StepReply::Busy => {
                self.paused = Some((now.saturating_add(busy), asked));
                if first_busy {
                    StepOutcome::FirstBusy
                } else {
                    StepOutcome::Quiet
                }
            }
            StepReply::Failed => {
                self.paused = Some((now.saturating_add(retry), asked));
                if first_failure {
                    StepOutcome::FirstFailure
                } else {
                    StepOutcome::Quiet
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "walk_tests.rs"]
mod tests;
