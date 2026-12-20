//! Show search on the feed host, served by the network task (t-343).
//!
//! - [`request`]: a non-blocking push from the UI or the setup task; the
//!   latest query wins.
//! - [`answer`]: the latest [`Answer`], shared for the 250 ms UI tick.
//!
//! A pending query cuts the running catalogue job (its bounded network
//! waits fail as `Error::Network`, see [`super::job::aborted`]); the job
//! loop serves it, then runs the job again without a backoff. A cut
//! download resumes only under ADR-0029's rules, else restarts; a cut sync
//! starts over; a cut cover pass ends. Other errors keep their backoff,
//! which a search only interrupts (ADR-0059). Queries are not secret:
//! logged at `info`.
use alloc::sync::Arc;
use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

use allocator_api2::vec::Vec;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_time::{Duration, with_timeout};
use heapless::String;
use theo_podcasts::{
    network_policy::Purpose,
    runtime::{Command, Reply},
    search::{self, Answer, MAX_QUERY_BYTES, Phase, SEARCH_MAX_BODY},
    worker::Error,
};

use super::{
    LINK_UP, WAKE, domain, has_time, job,
    transfer::{Buffers, transfer},
};

/// Bound of the request and its body; STOP and a newer query end it early.
const SEARCH_BOUND: Duration = Duration::from_secs(20);

/// The query waiting for the network task, with its ticket.
static PENDING: Mutex<CriticalSectionRawMutex, RefCell<Option<(u32, String<MAX_QUERY_BYTES>)>>> =
    Mutex::new(RefCell::new(None));
/// [`PENDING`] holds a query: read by every cut check, without a lock;
/// written only under [`PENDING`]'s lock.
static WAITING: AtomicBool = AtomicBool::new(false);
static TICKETS: AtomicU32 = AtomicU32::new(0);
/// Swapped whole, like the library snapshot: the lock only clones or
/// replaces the pointer.
static ANSWER: Mutex<CriticalSectionRawMutex, RefCell<Option<Arc<Answer>>>> =
    Mutex::new(RefCell::new(None));

/// Queues `query` (trimmed, 1 to 64 bytes) for the network task and cuts
/// the running job; its ticket. A newer query replaces a pending one.
/// Never blocks; `None` for a query the feed host is not asked.
pub fn request(query: &str) -> Option<u32> {
    let query = query.trim();
    search::query_url(query).ok()?;
    let query = String::try_from(query).ok()?;
    // Ticket, query and flag change under one lock: a `take` on the other
    // core sees all three or none, and tickets follow the latest-wins order.
    let ticket = PENDING.lock(|pending| {
        let ticket = TICKETS.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        *pending.borrow_mut() = Some((ticket, query));
        WAITING.store(true, Ordering::Release);
        ticket
    });
    job::cut();
    WAKE.signal(());
    Some(ticket)
}

/// The latest answer; `None` before the first one.
pub fn answer() -> Option<Arc<Answer>> {
    ANSWER.lock(|answer| answer.borrow().clone())
}

/// A query waits for the network task.
pub fn pending() -> bool {
    WAITING.load(Ordering::Acquire)
}

/// The waiting query, with its ticket.
pub(super) fn take() -> Option<(u32, String<MAX_QUERY_BYTES>)> {
    // Under the lock of `request`: a query stored meanwhile keeps its flag.
    PENDING.lock(|pending| {
        WAITING.store(false, Ordering::Release);
        pending.borrow_mut().take()
    })
}

/// Answers a waiting query at once: the catalogue cannot serve it.
///
/// Without DHCP the pod is offline; with it but no trusted time, it says
/// so; otherwise the card is missing, so the search fails.
pub(super) fn refuse() {
    let Some((ticket, query)) = take() else {
        return;
    };
    let phase = if !LINK_UP.load(Ordering::Acquire) {
        Phase::Offline
    } else if !has_time() {
        Phase::NoTime
    } else {
        Phase::Failed
    };
    log::info!("search \"{query}\": {phase:?}, not sent");
    publish(refused(ticket, phase));
}

/// An answer without hits. Not inlined: its 8 KB temporary stays out of
/// the job loop's frame, on the network task's deepest chain.
#[inline(never)]
fn refused(ticket: u32, phase: Phase) -> Arc<Answer> {
    Arc::new(Answer {
        ticket,
        outcome: Err(phase),
    })
}

fn publish(answer: Arc<Answer>) {
    let old = ANSWER.lock(|cell| cell.borrow_mut().replace(answer));
    // Freed outside the lock.
    drop(old);
}

/// Serves one query between catalogue jobs and publishes its answer.
///
/// `Err` only for [`Error::Stopped`]; every other failure is the answer's.
pub(super) async fn serve(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
    ticket: u32,
    query: String<MAX_QUERY_BYTES>,
) -> Result<(), Error> {
    log::info!("search \"{query}\": sent");
    // Seen by the radio: it waits for the search to end before a scan.
    let running = job::Job::start();
    let result = find(stack, buffers, ticket, &query).await;
    drop(running);
    // The 16 KB body buffer is held only for the search.
    buffers.cover = Vec::new_in(&esp_alloc::ExternalMemory);
    let stopped = matches!(result, Err(Error::Stopped));
    let answer = result.unwrap_or_else(|error| {
        log::info!("search \"{query}\": failed: {error:?}");
        // `Trust` also covers a rejected certificate: only a missing time
        // is worth the « pas d'heure » hint.
        let phase = if matches!(error, Error::Trust) && !has_time() {
            Phase::NoTime
        } else {
            Phase::Failed
        };
        refused(ticket, phase)
    });
    if let Ok(hits) = &answer.outcome {
        log::info!("search \"{query}\": {} show(s)", hits.len());
    }
    publish(answer);
    if stopped { Err(Error::Stopped) } else { Ok(()) }
}

/// Fetches and reads the answer, then marks the shows already followed.
async fn find(
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
    ticket: u32,
    query: &str,
) -> Result<Arc<Answer>, Error> {
    let url = search::query_url(query).map_err(|_| Error::Protocol)?;
    if buffers.cover.capacity() < SEARCH_MAX_BODY {
        buffers
            .cover
            .try_reserve_exact(SEARCH_MAX_BODY)
            .map_err(|_| Error::Network)?;
    }
    // Not `timed`: an async layer would store the transfer future twice
    // (see `super::bounded`). A search transfer makes no storage request,
    // so the timeout may drop it anywhere.
    with_timeout(
        SEARCH_BOUND,
        transfer(stack, &url, Purpose::Search, buffers),
    )
    .await
    .map_err(|_| Error::Network)??;
    let mut answer = parsed(ticket, &buffers.cover)?;
    mark_followed(&mut answer).await?;
    Ok(answer)
}

/// The answer of `body`, boxed at once: the hits (8 KB) never live in the
/// network future. Not inlined: nor in the job loop's frame.
#[inline(never)]
fn parsed(ticket: u32, body: &[u8]) -> Result<Arc<Answer>, Error> {
    let hits = search::parse(body).map_err(|error| {
        log::warn!("search: answer refused: {error:?}");
        Error::Protocol
    })?;
    Ok(Arc::new(Answer {
        ticket,
        outcome: Ok(hits),
    }))
}

/// Sets `followed` on each hit whose show the catalogue follows, walking
/// its subscriptions (matched on the show UUID).
async fn mark_followed(answer: &mut Arc<Answer>) -> Result<(), Error> {
    let Some(Answer {
        outcome: Ok(hits), ..
    }) = Arc::get_mut(answer)
    else {
        return Ok(());
    };
    if hits.is_empty() {
        return Ok(());
    }
    let mut after = None;
    loop {
        let subscription = match domain(Command::Subscription(after)).await? {
            Reply::Subscription(subscription) => subscription,
            reply => {
                log::warn!("search: subscription got {}", reply.name());
                return Err(Error::Protocol);
            }
        };
        let Some(subscription) = subscription else {
            return Ok(());
        };
        after = Some(subscription.id);
        let Some(show) = search::show_of(&subscription.feed) else {
            continue;
        };
        for hit in hits.iter_mut() {
            if search::show_of(&hit.feed) == Some(show) {
                hit.followed = true;
            }
        }
    }
}
