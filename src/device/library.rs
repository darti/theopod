//! Mirrors the catalogue for the UI, off the UI loop (t-270, ADR-0040).
//!
//! The UI cannot await storage: its callbacks queue an [`Action`] or set the
//! selection, and this task rebuilds a [`Library`] snapshot through bounded
//! storage commands. The UI reads the snapshot when [`generation`] moves.
use alloc::sync::Arc;
use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

use embassy_executor::Spawner;
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    channel::Channel,
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use theo_podcasts::{
    catalogue::{EpisodeId, SubscriptionId},
    listing::{Library, LibraryBuilder},
    runtime::{Command, Reply},
};

use super::{network, player, storage};

/// What the UI asks of the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Mark this episode played.
    MarkRead(EpisodeId),
    /// Something changed (an episode stopped, a show was selected): list again.
    Refresh,
}

/// The mirrored catalogue.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// The show whose episodes `library` lists.
    pub selected: Option<SubscriptionId>,
    pub library: Library,
}

static ACTIONS: Channel<CriticalSectionRawMutex, Action, 8> = Channel::new();
/// Swapped whole: the lock only ever clones or replaces the pointer, so no
/// conversion or free runs with interrupts masked.
static SNAPSHOT: Mutex<CriticalSectionRawMutex, RefCell<Option<Arc<Snapshot>>>> =
    Mutex::new(RefCell::new(None));
/// Bumped after each snapshot or readiness change; 0 until the first one.
static GENERATION: AtomicU32 = AtomicU32::new(0);
/// The show to list; 0 none (ids start at 1). Last writer wins, never
/// dropped like a queued action; an id past `u32::MAX` reads as none.
static SELECTED: AtomicU32 = AtomicU32::new(0);
/// False once listing failed twice in a row; true again on success.
static STORAGE_READY: AtomicBool = AtomicBool::new(true);

/// Re-lists at least this often, for downloads progressing.
const PERIOD: Duration = Duration::from_secs(30);
/// Longer while an episode plays: each listing takes storage turns.
const PERIOD_PLAYING: Duration = Duration::from_secs(120);
/// How often the selection and the network link are checked for a change.
const POLL: Duration = Duration::from_secs(2);
/// Retry delay after a failed listing.
const RETRY: Duration = Duration::from_secs(5);
/// Pause between storage commands, leaving turns to the player.
const GAP: Duration = Duration::from_millis(5);

/// Queues `action`; false when the queue is full (the UI drops it).
pub fn send(action: Action) -> bool {
    ACTIONS.try_send(action).is_ok()
}

/// Lists `show`'s episodes from now on; the next poll picks it up even when
/// the wake-up is dropped.
pub fn select(show: Option<SubscriptionId>) {
    SELECTED.store(encode(show), Ordering::Release);
    let _ = send(Action::Refresh);
}

fn encode(show: Option<SubscriptionId>) -> u32 {
    show.and_then(|id| u32::try_from(id.0).ok()).unwrap_or(0)
}

fn selected() -> Option<SubscriptionId> {
    let id = SELECTED.load(Ordering::Acquire);
    (id != 0).then_some(SubscriptionId(u64::from(id)))
}

/// Changes each time [`read`] or [`storage_ready`] would see something new.
pub fn generation() -> u32 {
    GENERATION.load(Ordering::Acquire)
}

/// False once storage failed to list twice in a row.
pub fn storage_ready() -> bool {
    STORAGE_READY.load(Ordering::Acquire)
}

/// The latest snapshot; `None` before the first listing.
pub fn read() -> Option<Arc<Snapshot>> {
    SNAPSHOT.lock(|cell| cell.borrow().clone())
}

/// Starts the mirror task.
pub fn spawn(spawner: Spawner) {
    spawner.spawn(run().expect("library mirror once"));
}

#[embassy_executor::task]
async fn run() {
    let mut listed_for = None;
    let mut failures = 0u32;
    let mut link = network::link();
    let mut listed_at: Option<Instant> = None;
    loop {
        let mut due = listed_at.is_none_or(|at| {
            let period = if player::status().episode.is_some() {
                PERIOD_PLAYING
            } else {
                PERIOD
            };
            at.elapsed() >= if failures > 0 { RETRY } else { period }
        });
        if !due {
            if let Ok(action) = with_timeout(POLL, ACTIONS.receive()).await {
                due = true;
                act(action).await;
            }
            let now = network::link();
            due |= now != link;
            link = now;
        }
        // Coalesce a burst into one listing.
        while let Ok(action) = ACTIONS.try_receive() {
            due = true;
            act(action).await;
        }
        let selected = selected();
        due |= listed_for != Some(selected);
        if !due {
            continue;
        }
        listed_at = Some(Instant::now());
        match list(selected).await {
            Ok(library) => {
                failures = 0;
                listed_for = Some(selected);
                let old = SNAPSHOT.lock(|cell| {
                    cell.borrow_mut()
                        .replace(Arc::new(Snapshot { selected, library }))
                });
                drop(old);
                STORAGE_READY.store(true, Ordering::Release);
                GENERATION.fetch_add(1, Ordering::Release);
            }
            Err(()) => {
                failures = failures.saturating_add(1);
                log::warn!("library: listing failed ({failures} in a row)");
                // Only the change to not ready is news to the UI.
                if failures >= 2 && STORAGE_READY.swap(false, Ordering::AcqRel) {
                    GENERATION.fetch_add(1, Ordering::Release);
                }
            }
        }
    }
}

async fn act(action: Action) {
    match action {
        Action::MarkRead(id) => {
            if network::mark_read(id).await.is_err() {
                log::warn!("library: episode {} not marked read", id.0);
            }
        }
        Action::Refresh => {}
    }
}

/// Lists every show, then every episode page.
async fn list(selected: Option<SubscriptionId>) -> Result<Library, ()> {
    let mut builder = LibraryBuilder::new(selected);
    let mut after = None;
    loop {
        let Reply::Subscription(next) = storage::command(Command::Subscription(after)).await?
        else {
            return Err(());
        };
        let Some(subscription) = next else {
            break;
        };
        builder.show(&subscription);
        after = Some(subscription.id);
        Timer::after(GAP).await;
    }
    let mut after = None;
    loop {
        let Reply::Episodes(page) = storage::command(Command::Episodes(after)).await? else {
            return Err(());
        };
        for row in page.rows {
            builder.episode(row);
        }
        if !page.has_more || page.resume_after == after {
            break;
        }
        after = page.resume_after;
        Timer::after(GAP).await;
    }
    Ok(builder.finish())
}
