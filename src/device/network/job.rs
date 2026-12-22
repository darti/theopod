//! Catalogue jobs the radio cuts before a scan, a connect or a disconnect.
//!
//! esp-radio serves one operation at a time; a job's bounded network waits
//! (DNS, connect, handshake, request, response head, body reads) fail as
//! `Error::Network` while the radio holds the cut (t-342). A pending show
//! search, or a show just followed (t-480), cuts the job the same way
//! (t-343): the job loop serves it next.
//! Storage requests are not cut. A cut download keeps its partial only
//! under the resume rules (ADR-0029); a cut sync starts over.
use core::{
    future::{Future, poll_fn},
    sync::atomic::{AtomicBool, Ordering},
    task::Poll,
};
use embassy_sync::waitqueue::AtomicWaker;
use embassy_time::{Duration, with_timeout};

use super::{WAKE, search, sync};
use crate::device::flash_busy;

/// Bound of the wait for an aborted job to end.
const JOB_END: Duration = Duration::from_secs(10);
static JOB_WAKER: AtomicWaker = AtomicWaker::new();
/// Raised by the radio: the job's network waits fail as `Error::Network`.
static ABORT: AtomicBool = AtomicBool::new(false);
static ABORT_WAKER: AtomicWaker = AtomicWaker::new();

/// Marks a catalogue job running until dropped.
pub(super) struct Job;

impl Job {
    pub(super) fn start() -> Self {
        flash_busy::set_job(true);
        Self
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        flash_busy::set_job(false);
        JOB_WAKER.wake();
    }
}

/// Whether the running job is cut: by the radio, a show search, or a
/// just-followed show's first walk.
pub(super) fn cut_raised() -> bool {
    ABORT.load(Ordering::Acquire) || search::pending() || sync::cutting()
}

/// Resolves once the radio aborts the running job, or while a show search
/// or a just-followed show's first walk waits for the job loop (t-480).
pub(super) fn aborted() -> impl Future<Output = ()> {
    poll_fn(|cx| {
        ABORT_WAKER.register(cx.waker());
        if cut_raised() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
}

/// Wakes the running job's network waits to check [`aborted`] again.
pub(super) fn cut() {
    ABORT_WAKER.wake();
}

/// Keeps the catalogue job cut for one radio action.
pub(super) struct Abort {
    /// A job was running and waits for `WAKE` to resume.
    cut: bool,
}

impl Drop for Abort {
    fn drop(&mut self) {
        ABORT.store(false, Ordering::Release);
        if self.cut {
            WAKE.signal(());
        }
    }
}

/// Cuts the running job and keeps new ones failing until dropped.
///
/// A cut job fails as an ordinary network error, so a download keeps its
/// partial and resumes (ADR-0029) once the guard drops and wakes it.
pub(super) async fn abort_job() -> Abort {
    ABORT.store(true, Ordering::Release);
    ABORT_WAKER.wake();
    let cut = flash_busy::job();
    if cut {
        let ended = poll_fn(|cx| {
            JOB_WAKER.register(cx.waker());
            if flash_busy::job() {
                Poll::Pending
            } else {
                Poll::Ready(())
            }
        });
        if with_timeout(JOB_END, ended).await.is_err() {
            log::warn!(
                "wifi: job still running {} s after its abort",
                JOB_END.as_secs()
            );
        }
    }
    Abort { cut }
}
