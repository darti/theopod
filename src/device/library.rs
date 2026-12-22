//! Mirrors the catalogue for the UI, off the UI loop (t-270, ADR-0040).
//!
//! The UI cannot await storage: its callbacks queue an [`Action`] or set the
//! selection, and this task rebuilds a [`Library`] snapshot through bounded
//! storage commands. The UI reads the snapshot when [`generation`] moves.
use alloc::{boxed::Box, sync::Arc};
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
    cover::{COVER_BYTES, COVER_CHUNK, COVER_CHUNKS, CoverPixels, CoverRead, cover_read_due},
    listing::{Library, MAX_LISTED, Periods},
    runtime::{Command, Reply},
    walk::WalkStatus,
};

use self::pending::check_pending;
pub use self::pending::{cancel_for, cancel_pending, pending, play_when_ready, take_ready};
use self::walks::{Walk, WalkDriver};
use super::{network, player, storage};

/// What the UI asks of the catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Follow the show of this feed, found by a search (t-343); the
    /// outcome is read back with [`followed`], with `round`. Boxed: the
    /// queue's slots stay small.
    Follow {
        feed: Box<heapless::String<256>>,
        /// The caller's search round when the follow was asked: its
        /// outcome tells an older round's follow from a current one.
        round: u32,
    },
    /// Mark this episode played.
    MarkRead(EpisodeId),
    /// Download this episode next (t-463).
    Download(EpisodeId),
    /// Stop following this show, then purge it in background steps
    /// (ADR-0052).
    Unfollow(SubscriptionId),
    /// Erase every episode: delete its audio and mark it read, in
    /// background steps (ADR-0053).
    EraseAll,
    /// Something changed (an episode stopped, a show was selected): list again.
    Refresh,
}

/// What the UI drilled down to (t-286): a show, then a year and a month
/// of it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// The show to list; none lists only the shows.
    pub show: Option<SubscriptionId>,
    /// Year 0 holds the undated episodes; ignored without a show.
    pub year: Option<u16>,
    /// 1..=12, 0 in the undated year; ignored without a year.
    pub month: Option<u8>,
}

/// The mirrored catalogue.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// What `library` was listed for.
    pub selected: Selection,
    pub library: Library,
}

/// A show's decoded cover: [`COVER_BYTES`] of little-endian RGB565 in PSRAM.
pub struct Cover {
    pub show: SubscriptionId,
    pub pixels: CoverPixels<&'static esp_alloc::ExternalMemory>,
}

static ACTIONS: Channel<CriticalSectionRawMutex, Action, 8> = Channel::new();
/// An ended [`Action::Follow`].
pub struct Followed {
    pub feed: Box<heapless::String<256>>,
    /// The follow's `round`.
    pub round: u32,
    /// The show is followed now.
    pub ok: bool,
}
static FOLLOWED: Mutex<CriticalSectionRawMutex, RefCell<heapless::Deque<Followed, 4>>> =
    Mutex::new(RefCell::new(heapless::Deque::new()));
/// Swapped whole: the lock only ever clones or replaces the pointer, so no
/// conversion or free runs with interrupts masked.
static SNAPSHOT: Mutex<CriticalSectionRawMutex, RefCell<Option<Arc<Snapshot>>>> =
    Mutex::new(RefCell::new(None));
/// Bumped after each snapshot or readiness change; 0 until the first one.
static GENERATION: AtomicU32 = AtomicU32::new(0);
/// The show to list; 0 none (ids start at 1). Last writer wins, never
/// dropped like a queued action; an id past `u32::MAX` reads as none.
static SELECTED: AtomicU32 = AtomicU32::new(0);
/// The year and month to list, packed by [`pack_period`]; 0 none.
static SELECTED_PERIOD: AtomicU32 = AtomicU32::new(0);
/// The show whose cover the player shows; 0 none, as [`SELECTED`].
static PLAY_SHOW: AtomicU32 = AtomicU32::new(0);
/// Swapped whole, like [`SNAPSHOT`].
static COVER: Mutex<CriticalSectionRawMutex, RefCell<Option<Arc<Cover>>>> =
    Mutex::new(RefCell::new(None));
/// Bumped after each cover change; 0 until the first one.
static COVER_GENERATION: AtomicU32 = AtomicU32::new(0);
/// False once listing failed twice in a row; true again on success.
static STORAGE_READY: AtomicBool = AtomicBool::new(true);
/// True once the show index is complete; it stays so until reboot, so later
/// listings skip asking (ADR-0041).
static INDEXED: AtomicBool = AtomicBool::new(false);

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
/// Pause between purge or erase steps while an episode plays: each step
/// may take hundreds of sector commands (ADR-0052, ADR-0053).
const STEP_GAP_PLAYING: Duration = Duration::from_millis(100);
/// Most episode pages one listing reads; stale index entries can leave a
/// page short or empty (ADR-0041).
const MAX_EPISODE_PAGES: u32 = 16;
/// Most period pages one listing reads: 5,000 episodes in one show take 3
/// (ADR-0042).
const MAX_PERIOD_PAGES: u32 = 8;

/// Queues `action`; false when the queue is full (the UI drops it).
pub fn send(action: Action) -> bool {
    ACTIONS.try_send(action).is_ok()
}

/// The oldest ended [`Action::Follow`] not read yet.
pub fn followed() -> Option<Followed> {
    FOLLOWED.lock(|done| done.borrow_mut().pop_front())
}

/// Forgets the unfollowed shows' episodes from now on, one step per turn of
/// the mirror task (ADR-0052).
pub fn purge() {
    Walk::Purge.request();
    let _ = send(Action::Refresh);
}

/// Deletes the erased episodes' audio from now on, one step per turn of the
/// mirror task (ADR-0053).
pub fn erase() {
    Walk::Erase.request();
    let _ = send(Action::Refresh);
}

/// Where the erase of every episode stands, for the UI (t-394). Running
/// without a card shows failing: no step runs until it is back.
#[must_use]
pub fn erase_status() -> WalkStatus {
    match walks::erase_status() {
        WalkStatus::Running if !storage_ready() => WalkStatus::Failing,
        status => status,
    }
}

/// Shows an erase request that was lost or refused as failing (t-394).
pub fn erase_failed() {
    walks::erase_failed();
}

/// Lists `selection` from now on; the next poll picks it up even when the
/// wake-up is dropped.
pub fn select(selection: Selection) {
    // Period first: a listing between the stores pairs the old show with
    // the new period, which the UI discards as not its selection.
    SELECTED_PERIOD.store(
        pack_period(selection.year, selection.month),
        Ordering::Release,
    );
    let show = selection.show.and_then(|id| u32::try_from(id.0).ok());
    SELECTED.store(show.unwrap_or(0), Ordering::Release);
    let _ = send(Action::Refresh);
}

/// Bit 31: a year in bits 8..24; bit 30: a month in bits 0..8.
fn pack_period(year: Option<u16>, month: Option<u8>) -> u32 {
    let Some(year) = year else {
        return 0;
    };
    let month = month.map_or(0, |m| (1 << 30) | u32::from(m));
    (1 << 31) | (u32::from(year) << 8) | month
}

/// The player shows `show`'s cover from now on; the mirror task loads it at
/// its next poll. `None` clears it.
pub fn play_show(show: Option<SubscriptionId>) {
    let id = show.and_then(|id| u32::try_from(id.0).ok());
    PLAY_SHOW.store(id.unwrap_or(0), Ordering::Release);
}

/// The show last given to [`play_show`]; `None` when cleared.
pub fn playing_show() -> Option<SubscriptionId> {
    let id = PLAY_SHOW.load(Ordering::Acquire);
    (id != 0).then_some(SubscriptionId(u64::from(id)))
}

/// The cover of the show last given to [`play_show`]; `None` while loading or
/// when it has none.
pub fn cover() -> Option<Arc<Cover>> {
    COVER.lock(|cell| cell.borrow().clone())
}

fn cover_published() -> bool {
    COVER.lock(|cell| cell.borrow().is_some())
}

/// Changes each time [`cover`] would return something new.
pub fn cover_generation() -> u32 {
    COVER_GENERATION.load(Ordering::Acquire)
}

fn selected() -> Selection {
    let id = SELECTED.load(Ordering::Acquire);
    let period = SELECTED_PERIOD.load(Ordering::Acquire);
    let year = (period & 1 << 31 != 0).then_some((period >> 8) as u16);
    let month = (period & 1 << 30 != 0).then_some(period as u8);
    Selection {
        show: (id != 0).then_some(SubscriptionId(u64::from(id))),
        year,
        month,
    }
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
    let mut index_steps = 0u32;
    let mut covered: Option<(CoverRead, Instant)> = None;
    let mut checked_at: Option<Instant> = None;
    let mut purge_walk = WalkDriver::new(Walk::Purge);
    let mut erase_walk = WalkDriver::new(Walk::Erase);
    loop {
        let purging = purge_walk.due();
        let erasing = !purging && erase_walk.due();
        let stepping = purging || erasing;
        let mut due = listed_at.is_none_or(|at| {
            let period = if player::status().episode.is_some() {
                PERIOD_PLAYING
            } else {
                PERIOD
            };
            at.elapsed() >= if failures > 0 { RETRY } else { period }
        });
        if !due {
            // A purge or erase step per turn: wait only the gap it leaves
            // the player.
            let wait = match (stepping, player::status().episode.is_some()) {
                (false, _) => POLL,
                (true, false) => GAP,
                (true, true) => STEP_GAP_PLAYING,
            };
            if let Ok(action) = with_timeout(wait, ACTIONS.receive()).await {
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
        // Lire's episode: ready once downloaded (t-474), read every POLL
        // at most, not every purge or erase turn.
        if checked_at.is_none_or(|at| at.elapsed() >= POLL) {
            checked_at = Some(Instant::now());
            due |= check_pending().await;
        }
        let playing = playing_show();
        let cover_due = cover_read_due(
            playing,
            covered.map(|(read, _)| read),
            covered.map_or(core::time::Duration::ZERO, |(_, at)| {
                core::time::Duration::from_micros(at.elapsed().as_micros())
            }),
            core::time::Duration::from_micros(PERIOD.as_micros()),
        );
        if cover_due {
            // A failed read is tried again at the next turn of this loop; a
            // missing cover at the `PERIOD` cadence (the fetch may store it).
            if let Ok(cover) = load_cover(playing).await {
                let found = playing.is_none() || cover.is_some();
                covered = Some((
                    CoverRead {
                        show: playing,
                        found,
                    },
                    Instant::now(),
                ));
                let changed = (found && playing.is_some()) || cover_published();
                let old = COVER.lock(|cell| cell.replace(cover));
                drop(old);
                if changed {
                    COVER_GENERATION.fetch_add(1, Ordering::Release);
                }
            }
        }
        // One walk per turn, the purge first: it forgets episodes the
        // erase would otherwise rewrite. A paused walk (busy, failing) is
        // not due, so it yields the turn. A walk that ends lists again.
        if purging {
            due |= purge_walk.step().await;
        } else if erasing {
            due |= erase_walk.step().await;
        }
        let selected = selected();
        due |= listed_for != Some(selected);
        if !due {
            continue;
        }
        listed_at = Some(Instant::now());
        let listed = match list(selected).await {
            // A migrated catalogue fills its show index first, one step per
            // turn so queued actions run between steps (ADR-0041). `act` is
            // awaited only in this loop: nested in `list` it would grow this
            // task's static future and shrink core0's main stack.
            Ok(None) => {
                index_steps += 1;
                listed_at = None;
                Timer::after(GAP).await;
                continue;
            }
            Ok(Some(library)) => {
                if index_steps > 0 {
                    log::info!("library: show index filled in {index_steps} steps");
                    index_steps = 0;
                }
                Ok(library)
            }
            Err(()) => Err(()),
        };
        match listed {
            Ok(library) => {
                failures = 0;
                listed_for = Some(selected);
                let snapshot = Snapshot {
                    selected,
                    library: *library,
                };
                let old = SNAPSHOT.lock(|cell| cell.borrow_mut().replace(Arc::new(snapshot)));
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
        Action::Follow { feed, round } => {
            // `follow` triggers the sync that lists the show.
            let ok = crate::podcasts::follow((*feed).clone()).await.is_ok();
            if !ok {
                log::warn!("library: show of {feed} not followed");
            }
            // A refused outcome is freed outside the lock.
            let refused =
                FOLLOWED.lock(|done| done.borrow_mut().push_back(Followed { feed, round, ok }));
            if refused.is_err() {
                log::warn!("library: follow outcome dropped, none read");
            }
        }
        Action::MarkRead(id) => {
            if network::mark_read(id).await.is_err() {
                log::warn!("library: episode {} not marked read", id.0);
            }
        }
        Action::Download(id) => {
            if network::want(id).await.is_err() {
                log::warn!("library: episode {} not wanted", id.0);
            }
            // Applied or refused: the wait may now end (t-474).
            pending::arm(id);
        }
        Action::Unfollow(show) => {
            // `unfollow` wakes the purge, which lists again.
            if crate::podcasts::unfollow(show).await.is_err() {
                log::warn!("library: show {} not unfollowed", show.0);
            }
        }
        Action::EraseAll => {
            // `erase_all` wakes the erase walk, which lists again.
            if crate::podcasts::erase_all().await.is_err() {
                log::warn!("library: erase of every episode not requested");
                erase_failed();
            }
        }
        Action::Refresh => {}
    }
}

/// Lists the shows, then the selected show's periods and the selected
/// month's newest episodes, from the show index (ADR-0041, ADR-0042);
/// `None` after one step filling that index. Boxed so this task's static
/// future stays small.
async fn list(selected: Selection) -> Result<Option<Box<Library>>, ()> {
    if !INDEXED.load(Ordering::Acquire) {
        match storage::command(Command::IndexShows).await? {
            Reply::Pending => return Ok(None),
            Reply::Done => {
                INDEXED.store(true, Ordering::Release);
                // Before the backfill no window could be walked.
                network::jobs_changed();
            }
            _ => return Err(()),
        }
    }
    let mut library = Box::new(Library::default());
    let mut after = None;
    while library.shows.len() < MAX_LISTED {
        let Reply::Shows(page) = storage::command(Command::Shows(after)).await? else {
            return Err(());
        };
        let Some(last) = page.rows.last() else {
            break;
        };
        after = Some(last.id);
        let more = page.has_more;
        library.shows.extend(page.rows);
        if !more {
            break;
        }
        Timer::after(GAP).await;
    }
    library.shows.truncate(MAX_LISTED);
    let Some(show) = selected.show else {
        return Ok(Some(library));
    };
    library.periods = Periods::asking(selected.year);
    let periods = &mut library.periods;
    let mut before = None;
    for _ in 0..MAX_PERIOD_PAGES {
        let Reply::Periods(page) = storage::command(Command::Periods { show, before }).await?
        else {
            return Err(());
        };
        periods.add(&page);
        before = page.resume;
        if before.is_none() {
            break;
        }
        Timer::after(GAP).await;
    }
    let complete = before.is_none();
    if !complete {
        log::warn!(
            "library: show {} periods past {MAX_PERIOD_PAGES} pages",
            show.0
        );
    }
    periods.resolve(selected.month, complete);
    let Some(month) = periods.selected() else {
        return Ok(Some(library));
    };
    let mut before = None;
    for _ in 0..MAX_EPISODE_PAGES {
        let Reply::ShowEpisodes(page) = storage::command(Command::ShowEpisodes {
            show,
            period: Some(month),
            before,
        })
        .await?
        else {
            return Err(());
        };
        if page.skipped > 0 {
            log::warn!(
                "library: {} stale index entries skipped in show {}",
                page.skipped,
                show.0
            );
        }
        library.episodes.extend(page.rows);
        before = page.resume;
        if before.is_none() || library.episodes.len() >= MAX_LISTED {
            break;
        }
        Timer::after(GAP).await;
    }
    library.episodes.truncate(MAX_LISTED);
    // Only the rows' marks: failing, they read off the pod, the list stays.
    match storage::command(Command::LinedUp(show)).await {
        Ok(Reply::LinedUp(lined_up)) => library.lined_up = lined_up,
        _ => log::warn!("library: line-up of show {} not read", show.0),
    }
    Ok(Some(library))
}

/// Reads `show`'s cover; `Ok(None)` when it has none (or a torn one), `Err`
/// when storage failed.
async fn load_cover(show: Option<SubscriptionId>) -> Result<Option<Arc<Cover>>, ()> {
    let Some(show) = show else {
        return Ok(None);
    };
    let mut pixels = allocator_api2::vec::Vec::new_in(&esp_alloc::ExternalMemory);
    pixels.try_reserve_exact(COVER_BYTES).map_err(|_| ())?;
    for index in 0..COVER_CHUNKS {
        let index = u8::try_from(index).map_err(|_| ())?;
        let request = read_cover_request(show, index)?;
        match storage::command_boxed(request).await? {
            Reply::CoverChunk(Some(chunk)) if chunk.len() <= COVER_CHUNK => {
                pixels.extend_from_slice(&chunk);
            }
            Reply::CoverChunk(_) => return Ok(None),
            _ => return Err(()),
        }
        Timer::after(GAP).await;
    }
    if pixels.len() != COVER_BYTES {
        log::warn!(
            "library: cover of show {} is {} bytes",
            show.0,
            pixels.len()
        );
        return Ok(None);
    }
    Ok(Some(Arc::new(Cover {
        show,
        pixels: CoverPixels(pixels),
    })))
}

/// Not inlined: the `Command` stays off the mirror task's future.
#[inline(never)]
fn read_cover_request(show: SubscriptionId, index: u8) -> Result<super::sd::PodcastRequest, ()> {
    storage::boxed(Command::ReadCover { show, index })
}

#[path = "library_pending.rs"]
mod pending;
#[path = "library_walks.rs"]
mod walks;
