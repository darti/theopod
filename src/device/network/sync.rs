//! The podcast catalogue sync over the board's transport: every followed
//! show, or a show just followed first and alone (t-480).
use core::cell::RefCell;

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use theo_podcasts::{
    catalogue::SubscriptionId,
    first_walks::{FirstWalks, Queued, Settled, Walk},
    network_policy::Purpose,
    runtime::{Command, Reply},
    sync::Depth,
    sync_walk::{self, SyncIo, SyncNote},
    worker::Error,
};

use super::{
    domain, job,
    transfer::{Buffers, transfer},
};

/// Shows just followed, waiting for their first walk (ADR-0068).
static FIRST: Mutex<CriticalSectionRawMutex, RefCell<FirstWalks>> =
    Mutex::new(RefCell::new(FirstWalks::new()));

fn first_walks<R>(f: impl FnOnce(&mut FirstWalks) -> R) -> R {
    FIRST.lock(|walks| f(&mut walks.borrow_mut()))
}

/// Queues `show`'s first walk ahead of any other job.
pub(super) fn first(show: SubscriptionId) -> Queued {
    first_walks(|walks| walks.push(show))
}

/// Whether the running job is cut for a first walk.
pub(super) fn cutting() -> bool {
    first_walks(|walks| walks.cutting())
}

/// Takes the cut back once the job it cut has ended.
pub(super) fn take_cut() {
    first_walks(FirstWalks::take_cut);
}

/// Whether a show just followed waits for its first walk.
pub(super) fn first_waiting() -> bool {
    first_walks(|walks| walks.waiting())
}

/// Walks the oldest show waiting for its first walk. A show failing
/// [`theo_podcasts::first_walks::MAX_FIRST_ATTEMPTS`] times is left to the
/// full sync, which this then asks for.
pub(super) async fn synchronize_first(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
) -> Result<(), Error> {
    let Some(show) = first_walks(FirstWalks::start) else {
        return Ok(());
    };
    let result = sync_walk::synchronize_show(&mut FeedIo { stack, buffers }, show).await;
    let walk = match result {
        Ok(()) => Walk::Walked,
        Err(Error::Network) if job::cut_raised() => Walk::Cut,
        Err(_) => Walk::Failed,
    };
    if first_walks(|walks| walks.settle(show, walk)) == Settled::Dropped {
        log::warn!("podcasts: show {} left to the full sync", show.0);
        super::sync();
    }
    result
}

/// Walks every followed show, in follow order, at `depth`.
pub(super) async fn synchronize(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
    depth: Depth,
) -> Result<(), Error> {
    log::info!("podcasts: sync, {depth:?} walk");
    sync_walk::synchronize(&mut FeedIo { stack, buffers }, depth).await
}

/// The board's storage owner and feed transport.
struct FeedIo<'a, 'b> {
    stack: embassy_net::Stack<'a>,
    buffers: &'b mut Buffers,
}

impl SyncIo for FeedIo<'_, '_> {
    // Not `async`: `domain` boxes the command at once, so the walk's future
    // and frame never hold its 4 KiB (network task stack, `frame-check`).
    fn command(&mut self, command: Command) -> impl Future<Output = Result<Reply, Error>> {
        domain(command)
    }
    async fn transfer(&mut self, url: &str) -> Result<(), Error> {
        transfer(self.stack, url, Purpose::Feed, self.buffers).await
    }
    fn note(&mut self, note: SyncNote) {
        match note {
            SyncNote::Synced(progress) => log::info!(
                "podcasts synchronized: {} entries, {} new",
                progress.entries,
                progress.created
            ),
            SyncNote::Unfollowed(show) => {
                log::info!("podcasts: show {} unfollowed during its sync", show.0);
            }
            SyncNote::Unexpected { request, reply } => {
                log::warn!("network: {request} got {reply}");
            }
            SyncNote::SweepCapped => log::warn!(
                "podcasts: tombstone sweep exceeded {} steps",
                sync_walk::MAX_SWEEP_STEPS
            ),
            SyncNote::CheckFailed(error) => {
                log::warn!("podcasts: subscription check failed: {error:?}");
            }
        }
    }
}
