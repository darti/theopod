//! Erasing every episode's audio (ADR-0053).
//!
//! [`Catalogue::erase_all`] records, in one commit, the episode ids to visit:
//! every id allocated so far. Each step then visits up to
//! [`MAX_SCAN_RECORDS`] episodes from a cursor and rewrites up to
//! [`ERASE_EPISODES`] of them in one commit: marked read, audio `Reclaimed`
//! (or `Missing` when it was not downloaded yet), so none is downloaded
//! again. An episode with audio goes alone, its unlink in the same batch,
//! driven by `crate::erase::erase_step`. The cursor survives a reboot.
use super::{
    AudioState, Catalogue, EpisodeId, EpisodeState, Error, MAX_SCAN_RECORDS, View, db_error,
    decode, index::holds_media,
};
use crate::tables::{COUNTERS, EPISODES, ERASE_END, ERASE_NEXT};
use redb::ReadableTable;

/// Episodes rewritten per erase step; one with audio is rewritten alone.
/// Each dirties its own leaves in the show, prune and eviction indexes. At
/// the scale target over 4 shows on a cold cache, 2 cost up to 460 sector
/// commands of the 500, 4 cost 676 (`erase_steps_stay_within_the_io_budget`,
/// t-381).
pub(crate) const ERASE_EPISODES: usize = 2;

/// The episodes of one erase step.
pub(crate) type Erased = heapless::Vec<EpisodeId, ERASE_EPISODES>;

/// The next erase step.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Erase {
    /// No erase is in progress.
    Done,
    /// The next episode to rewrite holds audio that is in use.
    Busy,
    /// Rewrite `episodes` (possibly none: the cursor still moves), after
    /// unlinking the audio of `media` (one of them, then alone), and move
    /// the cursor to `next`.
    Step {
        episodes: Erased,
        media: Option<EpisodeId>,
        next: u64,
    },
}

/// Whether an episode in `state` must be rewritten by the erase.
fn needs_erase(state: EpisodeState) -> bool {
    !state.read || state.audio == AudioState::Queued || holds_media(state.audio)
}

/// The state an erased episode is left in: read, without audio.
///
/// Deliberately outside `valid_transition`: `Available` goes straight to
/// `Reclaimed`, its file unlinked in the same batch, as the reclaim's two
/// steps would; setting `read` keeps the codec's invariant (no unread
/// `Deleting` or `Reclaimed`).
fn erased(state: &mut EpisodeState) {
    state.read = true;
    state.audio = match state.audio {
        AudioState::Available | AudioState::Deleting => AudioState::Reclaimed,
        AudioState::Queued | AudioState::Downloading => AudioState::Missing,
        other => other,
    };
}

impl Catalogue {
    /// Erase every episode imported so far, in steps (ADR-0053).
    ///
    /// One commit records the ids to visit; a new request restarts the walk
    /// and covers the episodes imported since. Nothing to commit before the
    /// first import.
    pub fn erase_all(&mut self) -> Result<(), Error> {
        self.begin()?;
        let result = self.erase_all_inner();
        self.finish(result)
    }

    fn erase_all_inner(&mut self) -> Result<(), Error> {
        // Episode ids start at 1; `next` is the first id not allocated.
        let end = self.next;
        if end <= 1 {
            return Ok(());
        }
        let tx = self.write()?;
        let mut counters = tx.open_table(COUNTERS).map_err(db_error)?;
        counters.insert(ERASE_NEXT, 1).map_err(db_error)?;
        counters.insert(ERASE_END, end).map_err(db_error)?;
        drop(counters);
        self.done()
    }

    /// Whether an erase in progress will visit episode `id`: it must not
    /// be downloaded meanwhile.
    pub(crate) fn erasing(&mut self, id: EpisodeId) -> Result<bool, Error> {
        self.begin()?;
        let result = self.erase_covers(id);
        self.finish(result)
    }

    /// `InvalidState` when an erase in progress will visit episode `id`;
    /// call it inside an operation.
    pub(super) fn ensure_not_erasing(&self, id: EpisodeId) -> Result<(), Error> {
        if self.erase_covers(id)? {
            Err(Error::InvalidState)
        } else {
            Ok(())
        }
    }

    fn erase_covers(&self, id: EpisodeId) -> Result<bool, Error> {
        Ok(self
            .erase_bounds()?
            .is_some_and(|(next, end)| (next..end).contains(&id.0)))
    }

    /// The cursor and end of the erase in progress, if any.
    ///
    /// A lone counter, which only corruption leaves (both are written in
    /// one commit), is no erase: failing would disable every download, and
    /// a new request writes both again.
    fn erase_bounds(&self) -> Result<Option<(u64, u64)>, Error> {
        let view = self.view()?;
        match (
            view.number(COUNTERS, ERASE_NEXT)?,
            view.number(COUNTERS, ERASE_END)?,
        ) {
            (Some(next), Some(end)) => Ok(Some((next, end))),
            _ => Ok(None),
        }
    }

    /// Plan the next erase step; writes nothing. `active` tells whether an
    /// episode's audio is in use (leased, or downloading).
    pub(crate) fn erase_plan(
        &mut self,
        active: impl Fn(EpisodeId) -> bool,
    ) -> Result<Erase, Error> {
        self.begin()?;
        let result = self.erase_plan_inner(active);
        self.finish(result)
    }

    fn erase_plan_inner(&self, active: impl Fn(EpisodeId) -> bool) -> Result<Erase, Error> {
        let Some((cursor, end)) = self.erase_bounds()? else {
            return Ok(Erase::Done);
        };
        let view = self.view()?;
        match &view {
            View::Read(tx) => plan(
                &tx.open_table(EPISODES).map_err(db_error)?,
                &view,
                (cursor, end),
                active,
            ),
            View::Write(tx) => plan(
                &tx.open_table(EPISODES).map_err(db_error)?,
                &view,
                (cursor, end),
                active,
            ),
        }
    }

    /// Rewrite `episodes` read and without audio, then move the cursor to
    /// `next`, ending the erase once it passes the last id; one commit (or
    /// the open batch). Unit records are the media store's: unlink first.
    ///
    /// `InvalidState`, before any write, without an erase in progress or
    /// for a step not planned from the current cursor.
    pub(crate) fn erase(
        &mut self,
        episodes: &Erased,
        next: u64,
        scratch: &mut [u8],
    ) -> Result<(), Error> {
        self.check(scratch)?;
        self.begin()?;
        let result = self.erase_inner(episodes, next, scratch);
        self.finish(result)
    }

    fn erase_inner(
        &mut self,
        episodes: &Erased,
        next: u64,
        scratch: &mut [u8],
    ) -> Result<(), Error> {
        let Some((cursor, end)) = self.erase_bounds()? else {
            return Err(Error::InvalidState);
        };
        // The cursor only moves forward, over the episodes it passes.
        if next < cursor || episodes.iter().any(|id| !(cursor..next).contains(&id.0)) {
            return Err(Error::InvalidState);
        }
        for &id in episodes {
            self.rewrite_state(id, scratch, |state| {
                erased(state);
                Ok(())
            })?;
        }
        let tx = self.write()?;
        let mut counters = tx.open_table(COUNTERS).map_err(db_error)?;
        if next >= end {
            counters.remove(ERASE_NEXT).map_err(db_error)?;
            counters.remove(ERASE_END).map_err(db_error)?;
        } else {
            counters.insert(ERASE_NEXT, next).map_err(db_error)?;
        }
        drop(counters);
        self.done()
    }
}

/// The next step of the walk over `cursor..end`, reading `episodes`.
///
/// Skipped: records that no longer decode (left as they are, audio
/// included), episodes that need nothing, and those of an unfollowed show,
/// which the purge forgets with their files (ADR-0052).
fn plan(
    episodes: &impl ReadableTable<u64, &'static [u8]>,
    view: &View<'_>,
    (cursor, end): (u64, u64),
    active: impl Fn(EpisodeId) -> bool,
) -> Result<Erase, Error> {
    let mut rewritten = Erased::new();
    let mut media = None;
    // The last show looked up, and whether it was unfollowed.
    let mut removed: Option<(u64, bool)> = None;
    // With the range exhausted, the walk ends (also for a cursor that
    // corruption moved past the end).
    let end = end.max(cursor);
    let mut next = end;
    for entry in episodes
        .range(cursor..end)
        .map_err(db_error)?
        .take(MAX_SCAN_RECORDS)
    {
        let (key, value) = entry.map_err(db_error)?;
        let id = EpisodeId(key.value());
        let Some(episode) = decode(value.value()) else {
            next = id.0.saturating_add(1);
            continue;
        };
        let state = episode.state;
        let sub = episode.subscription.0;
        let gone = match removed {
            Some((seen, gone)) if seen == sub => gone,
            _ => {
                let gone = view.removed(sub)?;
                removed = Some((sub, gone));
                gone
            }
        };
        if gone || !needs_erase(state) {
            next = id.0.saturating_add(1);
            continue;
        }
        let held = holds_media(state.audio);
        if held && (active(id) || !rewritten.is_empty()) {
            if rewritten.is_empty() {
                return Ok(Erase::Busy);
            }
            // Alone, in a step of its own.
            next = id.0;
            break;
        }
        // Room: the loop stops once full.
        let _ = rewritten.push(id);
        next = id.0.saturating_add(1);
        if held {
            media = Some(id);
            break;
        }
        if rewritten.is_full() {
            break;
        }
    }
    Ok(Erase::Step {
        episodes: rewritten,
        media,
        next,
    })
}
