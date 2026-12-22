//! Lire on an episode not downloaded yet: downloaded next, then played
//! (t-474, ADR-0067).
//!
//! The UI asks with [`play_when_ready`]; once the library task has applied
//! the download request ([`arm`]), each turn reads the episode's state and,
//! once downloaded, hands it back through [`take_ready`]. Kept in RAM only:
//! a restart forgets it.
use core::cell::Cell;

use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_time::{Duration, Instant};
use theo_podcasts::{
    catalogue::{AudioState, EpisodeId},
    runtime::{Command, Reply},
};

use super::{Action, send};
use crate::device::storage;

/// How long Lire waits for a download: a window episode that keeps failing
/// stays lined up (ADR-0066), and must not start hours later.
const MAX_WAIT: Duration = Duration::from_secs(30 * 60);

/// One Lire waiting for its download.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Wait {
    id: EpisodeId,
    /// Whether its download request was applied: before, the episode reads
    /// as not lined up and must not end the wait.
    armed: bool,
    since: Instant,
}

/// The episode Lire waits for.
static PENDING: Mutex<CriticalSectionRawMutex, Cell<Option<Wait>>> = Mutex::new(Cell::new(None));
/// The waited episode, now downloaded: `pod.rs` plays it.
static READY: Mutex<CriticalSectionRawMutex, Cell<Option<EpisodeId>>> = Mutex::new(Cell::new(None));

/// Downloads `id` next and plays it once downloaded, replacing any
/// earlier wait; false when the download request was dropped.
pub fn play_when_ready(id: EpisodeId) -> bool {
    let wait = Wait {
        id,
        armed: false,
        since: Instant::now(),
    };
    PENDING.lock(|p| p.set(Some(wait)));
    READY.lock(|r| r.set(None));
    let sent = send(Action::Download(id));
    if !sent {
        cancel_pending();
    }
    sent
}

/// Forgets the waited episode (another one plays, or it was marked played).
pub fn cancel_pending() {
    PENDING.lock(|p| p.set(None));
    READY.lock(|r| r.set(None));
}

/// Marks the download request for `id` applied, so the wait may end.
pub(super) fn arm(id: EpisodeId) {
    PENDING.lock(|p| {
        if let Some(wait) = p.get().filter(|w| w.id == id) {
            p.set(Some(Wait {
                armed: true,
                ..wait
            }));
        }
    });
}

/// The episode Lire waits for.
pub fn pending() -> Option<EpisodeId> {
    PENDING.lock(Cell::get).map(|w| w.id)
}

/// Forgets the wait if it is for `id`, even once downloaded.
pub fn cancel_for(id: EpisodeId) {
    let waits = pending() == Some(id) || READY.lock(Cell::get) == Some(id);
    if waits {
        cancel_pending();
    }
}

/// The waited episode once downloaded, taken once.
pub fn take_ready() -> Option<EpisodeId> {
    READY.lock(Cell::take)
}

/// Reads the waited episode's state: downloaded, it becomes ready; read,
/// gone, no longer lined up (a failed download) or past [`MAX_WAIT`], the
/// wait ends. True when
/// the wait ended (the listing changed).
pub(super) async fn check_pending() -> bool {
    // Not armed yet: the episode reads as not lined up until its
    // download request is applied (t-474).
    let Some(wait) = PENDING.lock(Cell::get).filter(|w| w.armed) else {
        return false;
    };
    let id = wait.id;
    let Ok(Reply::EpisodeState(state)) = storage::command(Command::EpisodeState(id)).await else {
        // Storage busy or failing: asked again next turn.
        return false;
    };
    let ready = match state.map(|h| (h.state.read, h.state.audio, h.lined_up)) {
        Some((false, AudioState::Available, _)) => true,
        // A failed download drops back off the line-up (ADR-0066): no
        // longer heading for the pod.
        Some((false, AudioState::Downloading, _) | (false, AudioState::Queued, true))
            if wait.since.elapsed() < MAX_WAIT =>
        {
            return false;
        }
        _ => false,
    };
    // Only if still the waited one: the UI may have asked for another.
    PENDING.lock(|p| {
        if p.get() == Some(wait) {
            p.set(None);
            if ready {
                READY.lock(|r| r.set(Some(id)));
            }
        }
    });
    if !ready {
        log::info!("library: episode {} no longer heading for the pod", id.0);
    }
    true
}
