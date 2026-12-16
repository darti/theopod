//! The podcast catalogue sync: one feed walk per subscription.
use super::{
    domain,
    transfer::{Buffers, heapless_url, transfer},
};
use theo_podcasts::{
    catalogue::SubscriptionId,
    network_policy::Purpose,
    runtime::{Command, Reply},
    subscriptions::Subscription,
    worker::Error,
};
/// Sweep steps one sync may take: 16 identities each, so 64 Ki identities,
/// ten times the episode cap (ADR-0031).
const MAX_SWEEP_STEPS: u32 = 4096;
pub(super) async fn synchronize(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
) -> Result<(), Error> {
    let mut after = None;
    loop {
        let subscription = match domain(Command::Subscription(after)).await? {
            Reply::Subscription(subscription) => subscription,
            reply => {
                log::warn!("network: subscription got {}", reply.name());
                return Err(Error::Protocol);
            }
        };
        let Some(subscription) = subscription else {
            return Ok(());
        };
        let (cursor, show) = (after, subscription.id);
        after = Some(show);
        match walk(stack, buffers, subscription).await {
            // The storage owner refuses a removed show's writes (ADR-0052):
            // drop the refused session and go on with the next show. Any
            // other failure keeps its error; the job loop aborts it.
            Err(Error::Protocol) if unfollowed(cursor, show).await => {
                domain(Command::Abort).await?;
                log::info!("podcasts: show {} unfollowed during its sync", show.0);
            }
            result => result?,
        }
    }
}
/// Whether `show`, the subscription after `cursor` when its walk began, is
/// no longer followed; `false` when the catalogue cannot tell.
async fn unfollowed(cursor: Option<SubscriptionId>, show: SubscriptionId) -> bool {
    match domain(Command::Subscription(cursor)).await {
        Ok(Reply::Subscription(next)) => next.is_none_or(|next| next.id != show),
        Ok(reply) => {
            log::warn!("network: subscription got {}", reply.name());
            false
        }
        Err(error) => {
            log::warn!("network: subscription check failed: {error:?}");
            false
        }
    }
}
/// Walks one subscription's feed pages, then sweeps and saves its checkpoint.
async fn walk(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
    subscription: Subscription,
) -> Result<(), Error> {
    let mut url = heapless_url(&subscription.feed)?;
    domain(Command::SyncStart(subscription.id, subscription.feed)).await?;
    loop {
        transfer(stack, &url, Purpose::Feed, buffers).await?;
        // A full walk ends with bounded tombstone-sweep steps before its
        // checkpoint (ADR-0031). Past the cap the sync fails: its
        // checkpoint is not saved, so the next sync sweeps again from
        // where the deletions left off.
        let mut reply = domain(Command::SyncEnd).await?;
        let mut steps = 0;
        while matches!(reply, Reply::Pending) {
            steps += 1;
            if steps > MAX_SWEEP_STEPS {
                log::warn!("podcasts: tombstone sweep exceeded {MAX_SWEEP_STEPS} steps");
                return Err(Error::Protocol);
            }
            reply = domain(Command::SyncEnd).await?;
        }
        match reply {
            Reply::Url(next) => url = next,
            Reply::Synced(progress) => {
                log::info!(
                    "podcasts synchronized: {} entries, {} new",
                    progress.entries,
                    progress.created
                );
                return Ok(());
            }
            reply => {
                log::warn!("network: sync end got {}", reply.name());
                return Err(Error::Protocol);
            }
        }
    }
}
