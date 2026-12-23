//! Transport-independent catalogue sync: one feed walk per subscription.
use crate::{
    catalogue::{MAX_URL_BYTES, SubscriptionId},
    runtime::{Command, Reply},
    subscriptions::Subscription,
    sync::{Depth, Progress},
    worker::Error,
};
use heapless::String;
use theo_storage::future::apart;

/// Sweep steps one walk may take: 16 identities each, so 64 Ki identities,
/// ten times the episode cap (ADR-0031).
pub const MAX_SWEEP_STEPS: u32 = 4096;

/// The storage owner and the feed transport, as one sync sees them.
///
/// Implement this trait to run the walk over a real or a fake transport.
#[expect(
    async_fn_in_trait,
    reason = "single-threaded embassy executor: the futures never need Send"
)]
pub trait SyncIo {
    /// Sends `command` to the storage owner and returns its reply.
    ///
    /// An implementation should box the command before its first await
    /// (it is about 4 KiB): the walk's future then never holds it.
    async fn command(&mut self, command: Command) -> Result<Reply, Error>;
    /// Fetches `url` and feeds its body to the open sync session.
    async fn transfer(&mut self, url: &str) -> Result<(), Error>;
    /// Reports what the walk met, for the log.
    fn note(&mut self, note: SyncNote);
}

/// What a sync reports along the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncNote {
    /// One show walked to its checkpoint.
    Synced(Progress),
    /// The show was unfollowed during its walk, which was dropped.
    Unfollowed(SubscriptionId),
    /// The owner answered `request` with `reply`.
    Unexpected {
        request: &'static str,
        reply: &'static str,
    },
    /// The tombstone sweep passed [`MAX_SWEEP_STEPS`].
    SweepCapped,
    /// Whether a show is still followed could not be checked.
    CheckFailed(Error),
}

/// Walks every followed show, in follow order, at `depth` (ADR-0071).
pub async fn synchronize<I: SyncIo>(io: &mut I, depth: Depth) -> Result<(), Error> {
    let mut after = None;
    while let Some(subscription) = apart(subscription(io, after)).await? {
        let show = subscription.id;
        walk_followed(io, after, subscription, depth).await?;
        after = Some(show);
    }
    Ok(())
}

/// Walks `show` alone: a show just followed gets its title and episodes
/// without waiting for the others (t-480). A show no longer followed is
/// skipped. A first walk is always [`Depth::Full`].
pub async fn synchronize_show<I: SyncIo>(io: &mut I, show: SubscriptionId) -> Result<(), Error> {
    let cursor = show.0.checked_sub(1).map(SubscriptionId);
    match apart(subscription(io, cursor)).await? {
        Some(subscription) if subscription.id == show => {
            walk_followed(io, cursor, subscription, Depth::Full).await
        }
        _ => Ok(()),
    }
}

/// The subscription after `after`.
async fn subscription<I: SyncIo>(
    io: &mut I,
    after: Option<SubscriptionId>,
) -> Result<Option<Subscription>, Error> {
    match io.command(Command::Subscription(after)).await? {
        Reply::Subscription(subscription) => Ok(subscription),
        reply => {
            io.note(SyncNote::Unexpected {
                request: "subscription",
                reply: reply.name(),
            });
            Err(Error::Protocol)
        }
    }
}

/// Walks `subscription`, the one after `cursor`; a show unfollowed during
/// its walk is dropped without failing the sync.
async fn walk_followed<I: SyncIo>(
    io: &mut I,
    cursor: Option<SubscriptionId>,
    subscription: Subscription,
    depth: Depth,
) -> Result<(), Error> {
    let show = subscription.id;
    match walk(io, subscription, depth).await {
        // The storage owner refuses a removed show's writes (ADR-0052):
        // drop the refused session and go on. Any other failure keeps its
        // error; the job loop aborts it.
        Err(Error::Protocol) if apart(unfollowed(io, cursor, show)).await => {
            apart(async { io.command(Command::Abort).await }).await?;
            io.note(SyncNote::Unfollowed(show));
            Ok(())
        }
        result => result,
    }
}

/// Whether `show`, the subscription after `cursor` when its walk began, is
/// no longer followed; `false` when the catalogue cannot tell.
async fn unfollowed<I: SyncIo>(
    io: &mut I,
    cursor: Option<SubscriptionId>,
    show: SubscriptionId,
) -> bool {
    match subscription(io, cursor).await {
        Ok(next) => next.is_none_or(|next| next.id != show),
        Err(error) => {
            io.note(SyncNote::CheckFailed(error));
            false
        }
    }
}

/// Walks one subscription's feed pages, then sweeps and saves its checkpoint.
///
/// Its storage requests, and their commands, are polled apart: the
/// transfer, the deepest path of the network task's stack, keeps this frame
/// small.
async fn walk<I: SyncIo>(
    io: &mut I,
    subscription: Subscription,
    depth: Depth,
) -> Result<(), Error> {
    let mut url: String<MAX_URL_BYTES> = subscription
        .feed
        .as_str()
        .try_into()
        .map_err(|_| Error::Protocol)?;
    let (show, feed) = (subscription.id, subscription.feed);
    apart(async { io.command(Command::SyncStart(show, feed, depth)).await }).await?;
    loop {
        io.transfer(&url).await?;
        match apart(end_page(io)).await? {
            Some(next) => url = next,
            None => return Ok(()),
        }
    }
}

/// Ends a fetched page: the next page's URL, or `None` once the show is
/// synced. A full walk ends with bounded tombstone-sweep steps before its
/// checkpoint (ADR-0031). Past the cap the sync fails: its checkpoint is not
/// saved, so the next sync sweeps again from where the deletions left off.
async fn end_page<I: SyncIo>(io: &mut I) -> Result<Option<String<MAX_URL_BYTES>>, Error> {
    let mut reply = io.command(Command::SyncEnd).await?;
    let mut steps = 0;
    while matches!(reply, Reply::Pending) {
        steps += 1;
        if steps > MAX_SWEEP_STEPS {
            io.note(SyncNote::SweepCapped);
            return Err(Error::Protocol);
        }
        reply = io.command(Command::SyncEnd).await?;
    }
    match reply {
        Reply::Url(next) => Ok(Some(next)),
        Reply::Synced(progress) => {
            io.note(SyncNote::Synced(progress));
            Ok(None)
        }
        reply => {
            io.note(SyncNote::Unexpected {
                request: "sync end",
                reply: reply.name(),
            });
            Err(Error::Protocol)
        }
    }
}

#[cfg(test)]
#[path = "sync_walk_tests.rs"]
mod tests;
