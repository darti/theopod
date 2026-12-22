//! Shows just followed, walked before any other network job (ADR-0068).
use heapless::Deque;

use crate::catalogue::SubscriptionId;

/// Shows that may wait for their first walk at once; past it a follow falls
/// back to a full sync.
pub const MAX_FIRST_WALKS: usize = 4;

/// Failed first walks of one show before it waits for the full sync.
pub const MAX_FIRST_ATTEMPTS: u8 = 3;

/// What [`FirstWalks::push`] did with a show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queued {
    /// Queued: the running job is cut unless it is a first walk.
    New,
    /// Already waiting or walking: nothing changes.
    Already,
    /// The queue is full: the caller asks for a full sync.
    Full,
}

/// How a first walk ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// The show got its title and episodes.
    Walked,
    /// Cut by a search or the radio: it starts over, uncounted.
    Cut,
    /// Failed on its own.
    Failed,
}

/// What [`FirstWalks::settle`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Walked, or the show was not the one walking: nothing to do.
    Done,
    /// Failed: the show stays first, after the job loop's backoff.
    Retry,
    /// Failed [`MAX_FIRST_ATTEMPTS`] times: dropped, the full sync walks it.
    Dropped,
}

/// The queue of first walks and the cut it raises on the running job.
///
/// A show is walked oldest first, one at a time; a failing show leaves the
/// queue after [`MAX_FIRST_ATTEMPTS`] so it never blocks downloads and the
/// full sync. The cut lasts until the job loop takes it back
/// ([`FirstWalks::take_cut`]), so it never outlives the job it cut.
#[derive(Debug, Default)]
pub struct FirstWalks {
    queue: Deque<SubscriptionId, MAX_FIRST_WALKS>,
    failures: u8,
    walking: bool,
    cut: bool,
}

impl FirstWalks {
    pub const fn new() -> Self {
        Self {
            queue: Deque::new(),
            failures: 0,
            walking: false,
            cut: false,
        }
    }

    /// Queues `show`'s first walk; cuts the running job unless it is a
    /// first walk, which the next one then follows.
    pub fn push(&mut self, show: SubscriptionId) -> Queued {
        if self.queue.iter().any(|&queued| queued == show) {
            return Queued::Already;
        }
        if self.queue.push_back(show).is_err() {
            return Queued::Full;
        }
        self.cut |= !self.walking;
        Queued::New
    }

    /// Starts the oldest waiting show's walk, if any.
    pub fn start(&mut self) -> Option<SubscriptionId> {
        let show = self.queue.front().copied();
        self.walking = show.is_some();
        show
    }

    /// Ends `show`'s walk: it leaves the queue once walked, or after
    /// [`MAX_FIRST_ATTEMPTS`] failures.
    pub fn settle(&mut self, show: SubscriptionId, walk: Walk) -> Settled {
        self.walking = false;
        if self.queue.front() != Some(&show) {
            return Settled::Done;
        }
        if walk == Walk::Cut {
            return Settled::Retry;
        }
        if walk == Walk::Failed {
            self.failures += 1;
            if self.failures < MAX_FIRST_ATTEMPTS {
                return Settled::Retry;
            }
        }
        self.queue.pop_front();
        let failed = self.failures >= MAX_FIRST_ATTEMPTS;
        self.failures = 0;
        if failed {
            Settled::Dropped
        } else {
            Settled::Done
        }
    }

    /// Whether a show waits for its first walk.
    pub fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Whether the running job is cut for a first walk.
    pub fn cutting(&self) -> bool {
        self.cut
    }

    /// Takes the cut back once the cut job has ended; whether it was raised.
    pub fn take_cut(&mut self) -> bool {
        core::mem::take(&mut self.cut)
    }
}

#[cfg(test)]
#[path = "first_walks_tests.rs"]
mod tests;
