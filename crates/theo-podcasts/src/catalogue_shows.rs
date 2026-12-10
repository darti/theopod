//! Show index: each show's episodes by date and its unplayed count (t-289,
//! ADR-0041).
//!
//! The UI lists the selected show's newest episodes and every show's
//! unplayed count. Scanning the whole catalogue for that took minutes on the
//! card, so `SHOW_EPISODES` and `SHOW_UNPLAYED` keep both, written in the
//! transaction of every episode write. A schema 4 catalogue gains them empty
//! on open, and [`Catalogue::index_shows`] fills them in bounded steps:
//! episodes at or past the `SHOW_INDEXED` cursor are left to that backfill,
//! so each episode is counted exactly once.
use super::{
    Catalogue, Episode, EpisodeId, EpisodeState, Error, MAX_RECORD_BYTES, MAX_SCAN_BYTES,
    MAX_SCAN_RECORDS, SubscriptionId, db_error, decode, number,
};
use crate::subscriptions::{Subscription, subscription_after};
use crate::tables::{
    COUNTERS, EPISODES, SCHEMA, SCHEMA_KEY, SHOW_EPISODES, SHOW_INDEXED, SHOW_UNPLAYED,
    SUBSCRIPTIONS, SYNC,
};
use core::ops::Bound;
use redb::{ReadableDatabase, ReadableTable, Table, WriteTransaction};

/// A `SHOW_EPISODES` key: show, dated (1) or not (0), date, id.
type ShowKey = (u64, u8, i64, u64);

/// `SHOW_INDEXED` once every episode is in the index.
pub(super) const INDEXED: u64 = u64::MAX;

/// Most episodes read per backfill step, each step one commit. With the
/// [`MAX_SCAN_BYTES`] cap it is bounded like a scan page plus one commit
/// (`show_scale_tests`).
pub(super) const STEP: usize = 32;

/// Most index entries one show page examines, listed or skipped: a run of
/// stale entries cannot stretch a request past its budget.
pub(super) const MAX_VISITED: usize = 2 * MAX_SCAN_RECORDS;

/// Where a show's newest-first listing resumes: the publication date and id
/// of the last episode examined.
pub type ShowCursor = (Option<i64>, EpisodeId);

/// The episode's state and publication date, as the index sees it.
pub(super) type Indexed = (EpisodeState, Option<i64>);

/// The outcome of one show page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShowScan {
    /// Where the next page starts; `None` once the show is listed.
    pub resume: Option<ShowCursor>,
    /// Index entries skipped: episode gone, unreadable or not this show's.
    /// Never expected; the caller logs them.
    pub skipped: u32,
}

fn show_key(subscription: SubscriptionId, id: EpisodeId, published: Option<i64>) -> ShowKey {
    (
        subscription.0,
        u8::from(published.is_some()),
        published.unwrap_or(0),
        id.0,
    )
}

fn cursor((_, dated, date, id): ShowKey) -> ShowCursor {
    ((dated != 0).then_some(date), EpisodeId(id))
}

/// `value` decoded into `scratch` when it is a readable record of `id`.
fn readable<'a>(scratch: &'a mut [u8], id: u64, value: &[u8]) -> Option<Episode<'a>> {
    let buf = scratch
        .get_mut(..value.len())
        .filter(|_| value.len() <= MAX_RECORD_BYTES)?;
    buf.copy_from_slice(value);
    decode(buf).filter(|episode| episode.id.0 == id)
}

/// Keep the show index in step with an episode write (`new`) or deletion
/// (`None`), in its transaction. Episodes the backfill has not reached yet
/// are left to it.
pub(super) fn reindex(
    tx: &WriteTransaction,
    subscription: SubscriptionId,
    id: EpisodeId,
    old: Option<Indexed>,
    new: Option<Indexed>,
) -> Result<(), Error> {
    let indexed =
        number(&tx.open_table(COUNTERS).map_err(db_error)?, SHOW_INDEXED)?.ok_or(Error::Corrupt)?;
    if id.0 >= indexed {
        return Ok(());
    }
    let old_key = old.map(|(_, published)| show_key(subscription, id, published));
    let new_key = new.map(|(_, published)| show_key(subscription, id, published));
    if old_key != new_key {
        let mut table = tx.open_table(SHOW_EPISODES).map_err(db_error)?;
        if let Some(key) = old_key {
            table.remove(key).map_err(db_error)?;
        }
        if let Some(key) = new_key {
            table.insert(key, ()).map_err(db_error)?;
        }
    }
    let unplayed = |episode: Option<Indexed>| episode.is_some_and(|(state, _)| !state.read);
    match (unplayed(old), unplayed(new)) {
        (false, true) => count(tx, subscription, true),
        (true, false) => count(tx, subscription, false),
        _ => Ok(()),
    }
}

/// Count one unplayed episode of `subscription` in or out.
fn count(tx: &WriteTransaction, subscription: SubscriptionId, add: bool) -> Result<(), Error> {
    let mut counts = tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
    let (up, down) = if add { (1, 0) } else { (0, 1) };
    adjust(&mut counts, subscription.0, up, down)
}

/// Add `up` then take `down` from `subscription`'s unplayed count.
/// Self-healing like the size counts (ADR-0032): never below 0.
fn adjust(
    counts: &mut Table<'_, u64, u64>,
    subscription: u64,
    up: u64,
    down: u64,
) -> Result<(), Error> {
    let old = number(counts, subscription)?.unwrap_or(0);
    let new = old
        .checked_add(up)
        .ok_or(Error::Corrupt)?
        .saturating_sub(down);
    if new == old {
        return Ok(());
    }
    if new == 0 {
        counts.remove(subscription).map_err(db_error)?;
    } else {
        counts.insert(subscription, new).map_err(db_error)?;
    }
    Ok(())
}

/// Add the show index to a schema 4 catalogue, empty, for the backfill to
/// fill (ADR-0041).
pub(super) fn migrate(catalogue: &Catalogue) -> Result<(), Error> {
    let mut tx = catalogue.db.begin_write().map_err(db_error)?;
    tx.set_quick_repair(true);
    tx.open_table(SHOW_EPISODES).map_err(db_error)?;
    tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
    {
        let mut counters = tx.open_table(COUNTERS).map_err(db_error)?;
        counters.insert(SHOW_INDEXED, 0).map_err(db_error)?;
        counters.insert(SCHEMA_KEY, SCHEMA).map_err(db_error)?;
    }
    tx.commit().map_err(db_error)
}

impl Catalogue {
    /// One bounded step of the show index backfill: at most [`STEP`]
    /// episodes and [`MAX_SCAN_BYTES`], one commit. True once every episode
    /// is indexed; that call reads nothing. Refused inside a batch, which
    /// could still drop the step after it reported completion.
    pub fn index_shows(&mut self, scratch: &mut [u8]) -> Result<bool, Error> {
        if self.shows_indexed {
            return Ok(true);
        }
        if self.batch {
            return Err(Error::InvalidState);
        }
        self.check(scratch)?;
        self.begin()?;
        let result = self.index_step(scratch);
        self.finish(result)
    }

    fn index_step(&mut self, scratch: &mut [u8]) -> Result<bool, Error> {
        let tx = self.write()?;
        let from = number(&tx.open_table(COUNTERS).map_err(db_error)?, SHOW_INDEXED)?
            .ok_or(Error::Corrupt)?;
        let mut keys = heapless::Vec::<ShowKey, STEP>::new();
        // Unplayed episodes found per show: one count update each.
        let mut unplayed = heapless::Vec::<(u64, u64), STEP>::new();
        let (mut examined, mut bytes, mut last, mut more) = (0, 0, None, false);
        {
            let table = tx.open_table(EPISODES).map_err(db_error)?;
            for entry in table.range(from..).map_err(db_error)? {
                let (id, value) = entry.map_err(db_error)?;
                let (id, value) = (id.value(), value.value());
                if examined == STEP || (examined > 0 && bytes + value.len() > MAX_SCAN_BYTES) {
                    more = true;
                    break;
                }
                examined += 1;
                bytes += value.len();
                last = Some(id);
                // An unreadable record is passed over, never indexed: one bad
                // record must not stall the backfill on every boot.
                let Some(Episode {
                    state,
                    metadata,
                    subscription,
                    ..
                }) = readable(scratch, id, value)
                else {
                    continue;
                };
                // Cannot fail: at most `STEP` entries are examined.
                let _ = keys.push(show_key(subscription, EpisodeId(id), metadata.published));
                if !state.read {
                    match unplayed
                        .iter_mut()
                        .find(|(show, _)| *show == subscription.0)
                    {
                        Some((_, n)) => *n += 1,
                        None => {
                            let _ = unplayed.push((subscription.0, 1));
                        }
                    }
                }
            }
        }
        let next = match last {
            Some(id) if more => id.checked_add(1).ok_or(Error::Corrupt)?,
            _ => INDEXED,
        };
        // Episodes below the cursor are kept indexed by `reindex` from now on.
        tx.open_table(COUNTERS)
            .map_err(db_error)?
            .insert(SHOW_INDEXED, next)
            .map_err(db_error)?;
        {
            let mut index = tx.open_table(SHOW_EPISODES).map_err(db_error)?;
            for key in keys {
                index.insert(key, ()).map_err(db_error)?;
            }
        }
        {
            let mut counts = tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
            for (show, n) in unplayed {
                adjust(&mut counts, show, n, 0)?;
            }
        }
        self.done()?;
        // `done` committed: `index_shows` refuses to run inside a batch.
        self.shows_indexed = next == INDEXED;
        Ok(self.shows_indexed)
    }

    /// Unplayed episodes of `subscription`. `InvalidState` until the show
    /// index is complete.
    pub fn unplayed(&mut self, subscription: SubscriptionId) -> Result<u64, Error> {
        if !self.shows_indexed {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = (|| {
            let tx = self.db.begin_read().map_err(db_error)?;
            let counts = tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
            Ok(number(&counts, subscription.0)?.unwrap_or(0))
        })();
        self.finish(result)
    }

    /// Up to `max` shows followed after `after` (from the first when
    /// `None`), each with its unplayed count, in one read transaction. True
    /// when more follow. `InvalidState` until the show index is complete.
    pub fn shows(
        &mut self,
        after: Option<SubscriptionId>,
        max: usize,
        emit: impl FnMut(Subscription, u64),
    ) -> Result<bool, Error> {
        if !self.shows_indexed {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.shows_inner(after, max, emit);
        self.finish(result)
    }

    fn shows_inner(
        &self,
        mut after: Option<SubscriptionId>,
        max: usize,
        mut emit: impl FnMut(Subscription, u64),
    ) -> Result<bool, Error> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let subscriptions = tx.open_table(SUBSCRIPTIONS).map_err(db_error)?;
        let sync = tx.open_table(SYNC).map_err(db_error)?;
        let counts = tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
        let mut listed = 0;
        while let Some(subscription) = subscription_after(&subscriptions, &sync, after)? {
            if listed == max {
                return Ok(true);
            }
            let unplayed = number(&counts, subscription.id.0)?.unwrap_or(0);
            after = Some(subscription.id);
            emit(subscription, unplayed);
            listed += 1;
        }
        Ok(false)
    }

    /// The episodes of `subscription` older than `before` (from the newest
    /// when `None`), newest first: publication date, then import order;
    /// undated ones last. One bounded page, like [`Self::scan`], that
    /// examines at most [`MAX_VISITED`] index entries. `InvalidState` until
    /// the show index is complete.
    pub fn show_episodes(
        &mut self,
        subscription: SubscriptionId,
        before: Option<ShowCursor>,
        scratch: &mut [u8],
        emit: impl for<'record> FnMut(Episode<'record>),
    ) -> Result<ShowScan, Error> {
        if !self.shows_indexed {
            return Err(Error::InvalidState);
        }
        self.check(scratch)?;
        self.begin()?;
        let result = self.show_episodes_inner(subscription, before, scratch, emit);
        self.finish(result)
    }

    fn show_episodes_inner(
        &self,
        subscription: SubscriptionId,
        before: Option<ShowCursor>,
        scratch: &mut [u8],
        mut emit: impl for<'record> FnMut(Episode<'record>),
    ) -> Result<ShowScan, Error> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let index = tx.open_table(SHOW_EPISODES).map_err(db_error)?;
        let episodes = tx.open_table(EPISODES).map_err(db_error)?;
        let lower = Bound::Included((subscription.0, 0, i64::MIN, 0));
        let upper = match before {
            Some((published, id)) => Bound::Excluded(show_key(subscription, id, published)),
            None => Bound::Included((subscription.0, u8::MAX, i64::MAX, u64::MAX)),
        };
        let mut scan = ShowScan::default();
        let (mut visited, mut records, mut bytes, mut last) = (0, 0, 0, None);
        for entry in index.range((lower, upper)).map_err(db_error)?.rev() {
            let key = entry.map_err(db_error)?.0.value();
            if visited == MAX_VISITED || records == MAX_SCAN_RECORDS {
                scan.resume = last.map(cursor);
                return Ok(scan);
            }
            let record = episodes.get(key.3).map_err(db_error)?;
            let value = record.as_ref().map_or(&[][..], |value| value.value());
            if records > 0 && bytes + value.len() > MAX_SCAN_BYTES {
                scan.resume = last.map(cursor);
                return Ok(scan);
            }
            visited += 1;
            bytes += value.len();
            last = Some(key);
            // Writes keep the index in step (ADR-0041), so a stale entry is
            // a defect: skipped and reported, never fatal to storage.
            match readable(scratch, key.3, value) {
                Some(episode) if episode.subscription == subscription => {
                    emit(episode);
                    records += 1;
                }
                _ => scan.skipped += 1,
            }
        }
        Ok(scan)
    }
}

#[cfg(test)]
impl Catalogue {
    /// Turn this back into a schema 4 catalogue: no show index.
    pub(crate) fn drop_show_index(&self) {
        let tx = self.db.begin_write().unwrap();
        tx.delete_table(SHOW_EPISODES).unwrap();
        tx.delete_table(SHOW_UNPLAYED).unwrap();
        {
            let mut counters = tx.open_table(COUNTERS).unwrap();
            counters.remove(SHOW_INDEXED).unwrap();
            counters
                .insert(SCHEMA_KEY, crate::tables::SCHEMA_WITHOUT_SHOW_INDEX)
                .unwrap();
        }
        tx.commit().unwrap();
    }
}

#[cfg(test)]
#[path = "catalogue_shows_tests.rs"]
mod tests;
