//! Unfollowing a show (ADR-0052).
//!
//! The subscription leaves in one commit: its feed, show id, sync
//! checkpoint, cover and counts go, and an `UNFOLLOWED` marker is written,
//! so the show is gone from every listing at once. Its episodes (up to
//! [`super::MAX_EPISODES`]) are then forgotten in bounded steps, each one
//! commit, driven by `crate::unfollow::purge_step`; a reboot resumes from
//! the marker. The episodes are found through their identities, which every
//! episode has (tombstones included), so a show index the backfill has not
//! finished cannot hide one.
use super::{
    AudioState, Catalogue, EpisodeId, Error, IdentityKey, MAX_SCAN_RECORDS, SubscriptionId, View,
    covers, db_error, decode, evict_key, number, prune::prune_key, shows::show_key,
};
use crate::{
    radio_france::FeedUrl,
    tables::{
        AUDIO, COUNTERS, EPISODE_IDENTITY, EPISODES, EVICTABLE, LEGACY_SHOW_EPISODES,
        LEGACY_SHOW_INDEX, NEXT_SUBSCRIPTION, PLAYBACK, PRUNABLE, SHOW_INDEX, SHOW_UNPLAYED, SHOWS,
        SUBSCRIPTION_EPISODES, SUBSCRIPTION_SIZES, SUBSCRIPTIONS, SYNC, UNFOLLOWED,
    },
};
use core::ops::Bound;
use redb::{ReadableDatabase, ReadableTable, TableDefinition, WriteTransaction};

/// Identities of one purge step: each with its episode, if it still exists
/// and belongs to the show.
pub(crate) type Doomed = heapless::Vec<(IdentityKey, Option<EpisodeId>), MAX_SCAN_RECORDS>;

/// The next purge step.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "built once per step on the stack, no allocator (no_std)"
)]
pub(crate) enum Purge {
    /// No show is being removed.
    Done,
    /// The show's first remaining episode is leased for playback.
    Busy,
    /// Forget these identities and episodes, after unlinking the audio of
    /// `media` (at most one per step, so a step stays one bounded commit).
    Forget {
        subscription: SubscriptionId,
        doomed: Doomed,
        media: Option<EpisodeId>,
    },
    /// Every identity is gone: delete index entries left behind, then the
    /// marker.
    Leftovers(SubscriptionId),
}

/// Episodes forgotten per purge step; one with audio is forgotten alone.
/// Identities are hash-ordered, so each episode dirties its own leaf in every
/// episode table. At the scale target
/// on a cold cache, 2 cost up to 453 sector commands of the 500, 4 cost 637
/// (`unfollow_steps_stay_within_the_io_budget`, t-371).
pub(crate) const PURGE_EPISODES: usize = 2;

/// A four-part index key: subscription first.
type IndexKey = (u64, u8, i64, u64);

/// The index keys of subscription `sub`.
fn index_range(sub: u64) -> (Bound<IndexKey>, Bound<IndexKey>) {
    (
        Bound::Included((sub, 0, i64::MIN, 0)),
        Bound::Included((sub, u8::MAX, i64::MAX, u64::MAX)),
    )
}

/// An identity key: subscription, kind, hash.
type IdentityRow = (u64, u8, [u8; 32]);

/// The identity keys of subscription `sub`.
fn identity_range(sub: u64) -> (Bound<IdentityRow>, Bound<IdentityRow>) {
    (
        Bound::Included((sub, 0, [0; 32])),
        Bound::Included((sub, u8::MAX, [u8::MAX; 32])),
    )
}

/// Whether the audio of an episode in `audio` may be on the card.
fn holds_media(audio: AudioState) -> bool {
    matches!(
        audio,
        AudioState::Downloading | AudioState::Available | AudioState::Deleting
    )
}

impl Catalogue {
    /// `NotFound` when `subscription` was unfollowed (ADR-0052).
    ///
    /// A sync, download or cover in flight must not write rows the purge has
    /// passed. Never inserts; call it inside an operation, through the open
    /// transaction. Ids never allocated pass.
    pub(crate) fn ensure_not_removed(&self, subscription: u64) -> Result<(), Error> {
        if self.view()?.removed(subscription)? {
            Err(Error::NotFound)
        } else {
            Ok(())
        }
    }

    /// Whether `subscription` was unfollowed.
    ///
    /// An operation of its own, for callers outside one (a download's admit
    /// and finish); inside an operation use [`Self::ensure_not_removed`].
    pub(crate) fn show_removed(&mut self, subscription: SubscriptionId) -> Result<bool, Error> {
        self.begin()?;
        let result = self.view().and_then(|view| view.removed(subscription.0));
        self.finish(result)
    }

    /// Stop following `subscription`, in one commit: it leaves every
    /// listing, and its episodes are left for `crate::unfollow::purge_step`.
    /// `NotFound` when it is not followed (also after an earlier unfollow).
    pub fn unfollow(&mut self, subscription: SubscriptionId) -> Result<(), Error> {
        self.begin()?;
        let result = self.unfollow_inner(subscription.0);
        self.finish(result)
    }

    fn unfollow_inner(&mut self, sub: u64) -> Result<(), Error> {
        if sub == 0 {
            return Err(Error::NotFound);
        }
        // Through the write transaction: an open batch's writes count.
        let tx = self.write()?;
        // `None` for a feed the current grammar no longer parses: the
        // subscription still goes, its `SHOWS` entry is left.
        let show: Option<[u8; 36]> = {
            let subscriptions = tx.open_table(SUBSCRIPTIONS).map_err(db_error)?;
            let Some(feed) = subscriptions.get(sub).map_err(db_error)? else {
                return Err(Error::NotFound);
            };
            FeedUrl::parse(feed.value())
                .ok()
                .and_then(|parsed| parsed.show.as_bytes().try_into().ok())
        };
        tx.open_table(SUBSCRIPTIONS)
            .map_err(db_error)?
            .remove(sub)
            .map_err(db_error)?;
        if let Some(show) = show {
            let mut shows = tx.open_table(SHOWS).map_err(db_error)?;
            if number(&shows, show)? == Some(sub) {
                shows.remove(show).map_err(db_error)?;
            }
        }
        tx.open_table(SYNC)
            .map_err(db_error)?
            .remove(sub)
            .map_err(db_error)?;
        forget_counts(tx, sub)?;
        covers::clear(tx, sub)?;
        tx.open_table(UNFOLLOWED)
            .map_err(db_error)?
            .insert(sub, ())
            .map_err(db_error)?;
        self.done()
    }

    /// The first show unfollowed whose episodes are not all forgotten yet.
    pub fn unfollowing(&mut self) -> Result<Option<SubscriptionId>, Error> {
        self.begin()?;
        let result = (|| {
            let tx = self.db.begin_read().map_err(db_error)?;
            let Some(table) = covers::existing(tx.open_table(UNFOLLOWED))? else {
                return Ok(None);
            };
            let first = table.first().map_err(db_error)?;
            Ok(first.map(|(sub, _)| SubscriptionId(sub.value())))
        })();
        self.finish(result)
    }

    /// Plan the next purge step from the first unfollowed show's first
    /// [`MAX_SCAN_RECORDS`] identities; reads only.
    pub(crate) fn purge_plan(
        &mut self,
        active: impl Fn(EpisodeId) -> bool,
    ) -> Result<Purge, Error> {
        self.begin()?;
        let result = self.purge_plan_inner(active);
        self.finish(result)
    }

    fn purge_plan_inner(&self, active: impl Fn(EpisodeId) -> bool) -> Result<Purge, Error> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let Some(unfollowed) = covers::existing(tx.open_table(UNFOLLOWED))? else {
            return Ok(Purge::Done);
        };
        let Some(sub) = unfollowed
            .first()
            .map_err(db_error)?
            .map(|(k, _)| k.value())
        else {
            return Ok(Purge::Done);
        };
        let identities = tx.open_table(EPISODE_IDENTITY).map_err(db_error)?;
        let episodes = tx.open_table(EPISODES).map_err(db_error)?;
        let mut doomed = Doomed::new();
        let mut media = None;
        let mut forgotten = 0;
        for entry in identities.range(identity_range(sub)).map_err(db_error)? {
            let (key, id) = entry.map_err(db_error)?;
            let (_, kind, hash) = key.value();
            let id = EpisodeId(id.value());
            let record = episodes.get(id.0).map_err(db_error)?;
            // An identity pointing at another show's episode, or at a record
            // that no longer decodes, keeps it: only the identity goes.
            let mine = record
                .as_ref()
                .and_then(|value| decode(value.value()))
                .filter(|e| e.subscription.0 == sub);
            let Some(episode) = mine else {
                if doomed.push(((kind, hash), None)).is_err() {
                    break;
                }
                continue;
            };
            // An episode with audio is forgotten alone: its unlink shares
            // the step's commit.
            let held = holds_media(episode.state.audio);
            if held && active(id) {
                if doomed.is_empty() {
                    return Ok(Purge::Busy);
                }
                break;
            }
            if held && forgotten > 0 {
                break;
            }
            if doomed.push(((kind, hash), Some(id))).is_err() {
                break;
            }
            forgotten += 1;
            if held {
                media = Some(id);
                break;
            }
            if forgotten == PURGE_EPISODES {
                break;
            }
        }
        Ok(if doomed.is_empty() {
            Purge::Leftovers(SubscriptionId(sub))
        } else {
            Purge::Forget {
                subscription: SubscriptionId(sub),
                doomed,
                media,
            }
        })
    }

    /// Delete `doomed`'s identities and episodes of `subscription`, with
    /// every row and index entry of those episodes, in one commit (or the
    /// open batch). Unit records are the media store's: unlink first.
    pub(crate) fn forget(
        &mut self,
        subscription: SubscriptionId,
        doomed: &Doomed,
    ) -> Result<(), Error> {
        self.begin()?;
        let result = self.forget_inner(subscription.0, doomed);
        self.finish(result)
    }

    fn forget_inner(&mut self, sub: u64, doomed: &Doomed) -> Result<(), Error> {
        let tx = self.write()?;
        let legacy = number(
            &tx.open_table(COUNTERS).map_err(db_error)?,
            LEGACY_SHOW_INDEX,
        )?;
        let mut identities = tx.open_table(EPISODE_IDENTITY).map_err(db_error)?;
        let mut episodes = tx.open_table(EPISODES).map_err(db_error)?;
        let mut audio = tx.open_table(AUDIO).map_err(db_error)?;
        let mut playback = tx.open_table(PLAYBACK).map_err(db_error)?;
        let mut evictable = tx.open_table(EVICTABLE).map_err(db_error)?;
        let mut prunable = tx.open_table(PRUNABLE).map_err(db_error)?;
        let mut index = tx.open_table(SHOW_INDEX).map_err(db_error)?;
        let mut legacy = match legacy {
            Some(_) => Some(tx.open_table(LEGACY_SHOW_EPISODES).map_err(db_error)?),
            None => None,
        };
        for &((kind, hash), id) in doomed {
            identities.remove((sub, kind, hash)).map_err(db_error)?;
            let Some(id) = id else { continue };
            let published = {
                let record = episodes.get(id.0).map_err(db_error)?;
                let Some(value) = record else { continue };
                let Some(episode) = decode(value.value()) else {
                    continue;
                };
                if episode.subscription.0 != sub {
                    continue;
                }
                episode.metadata.published
            };
            episodes.remove(id.0).map_err(db_error)?;
            audio.remove(id.0).map_err(db_error)?;
            playback.remove(id.0).map_err(db_error)?;
            evictable
                .remove(evict_key(id, published))
                .map_err(db_error)?;
            prunable
                .remove(prune_key(SubscriptionId(sub), id, published))
                .map_err(db_error)?;
            let key = show_key(SubscriptionId(sub), id, published);
            index.remove(key).map_err(db_error)?;
            if let Some(legacy) = legacy.as_mut() {
                legacy.remove(key).map_err(db_error)?;
            }
        }
        drop((
            identities, episodes, audio, playback, evictable, prunable, index, legacy,
        ));
        self.done()
    }

    /// Delete up to [`MAX_SCAN_RECORDS`] index entries per index that
    /// `subscription` left behind (entries whose episode was already gone);
    /// with none left, its counts and its `UNFOLLOWED` marker. One commit.
    pub(crate) fn forget_leftovers(&mut self, subscription: SubscriptionId) -> Result<(), Error> {
        self.begin()?;
        let result = self.leftovers_inner(subscription.0);
        self.finish(result)
    }

    fn leftovers_inner(&mut self, sub: u64) -> Result<(), Error> {
        let tx = self.write()?;
        let legacy = number(
            &tx.open_table(COUNTERS).map_err(db_error)?,
            LEGACY_SHOW_INDEX,
        )?;
        let mut left = drain(tx, PRUNABLE, sub)?;
        left |= drain(tx, SHOW_INDEX, sub)?;
        if legacy.is_some() {
            left |= drain(tx, LEGACY_SHOW_EPISODES, sub)?;
        }
        // An identity written since the plan goes in a later step first.
        left |= tx
            .open_table(EPISODE_IDENTITY)
            .map_err(db_error)?
            .range(identity_range(sub))
            .map_err(db_error)?
            .next()
            .is_some();
        if !left {
            // A write racing the unfollow may have counted episodes again.
            forget_counts(tx, sub)?;
            tx.open_table(UNFOLLOWED)
                .map_err(db_error)?
                .remove(sub)
                .map_err(db_error)?;
        }
        self.done()
    }
}

impl View<'_> {
    /// Whether `subscription` was followed, then unfollowed (ADR-0052):
    /// allocated (ids are monotonic) but no longer in `SUBSCRIPTIONS`.
    pub(crate) fn removed(&self, subscription: u64) -> Result<bool, Error> {
        match self {
            Self::Read(tx) => allocated_and_absent(
                &tx.open_table(SUBSCRIPTIONS).map_err(db_error)?,
                &tx.open_table(COUNTERS).map_err(db_error)?,
                subscription,
            ),
            Self::Write(tx) => allocated_and_absent(
                &tx.open_table(SUBSCRIPTIONS).map_err(db_error)?,
                &tx.open_table(COUNTERS).map_err(db_error)?,
                subscription,
            ),
        }
    }
}

/// See [`View::removed`]. Id 0 is never allocated, so it reads as removed.
/// A missing counter is `Corrupt`: the guard must not fail open.
fn allocated_and_absent(
    subscriptions: &impl ReadableTable<u64, &'static str>,
    counters: &impl ReadableTable<&'static str, u64>,
    subscription: u64,
) -> Result<bool, Error> {
    if subscriptions.get(subscription).map_err(db_error)?.is_some() {
        return Ok(false);
    }
    let next = number(counters, NEXT_SUBSCRIPTION)?.ok_or(Error::Corrupt)?;
    Ok(subscription < next)
}

/// Remove `sub`'s episode and unplayed counts.
fn forget_counts(tx: &WriteTransaction, sub: u64) -> Result<(), Error> {
    let mut counts = tx.open_table(SUBSCRIPTION_EPISODES).map_err(db_error)?;
    if let Some(count) = number(&counts, sub)? {
        counts.remove(sub).map_err(db_error)?;
        tx.open_table(SUBSCRIPTION_SIZES)
            .map_err(db_error)?
            .remove((count, sub))
            .map_err(db_error)?;
    }
    tx.open_table(SHOW_UNPLAYED)
        .map_err(db_error)?
        .remove(sub)
        .map_err(db_error)?;
    Ok(())
}

/// Remove up to [`MAX_SCAN_RECORDS`] of `sub`'s entries from `table`;
/// whether any were found.
fn drain<V: redb::Value + 'static>(
    tx: &WriteTransaction,
    table: TableDefinition<IndexKey, V>,
    sub: u64,
) -> Result<bool, Error> {
    let mut table = tx.open_table(table).map_err(db_error)?;
    let mut keys = heapless::Vec::<IndexKey, MAX_SCAN_RECORDS>::new();
    for entry in table.range(index_range(sub)).map_err(db_error)? {
        if keys.push(entry.map_err(db_error)?.0.value()).is_err() {
            break;
        }
    }
    for &key in &keys {
        table.remove(key).map_err(db_error)?;
    }
    Ok(!keys.is_empty())
}

#[cfg(test)]
impl Catalogue {
    /// Rows keyed by `subscription` in any table, its episodes included.
    pub(crate) fn subscription_rows(&self, subscription: SubscriptionId) -> usize {
        let sub = subscription.0;
        let tx = self.db.begin_read().unwrap();
        let by_key = usize::from;
        let mut rows = 0;
        rows += by_key(
            tx.open_table(SUBSCRIPTIONS)
                .unwrap()
                .get(sub)
                .unwrap()
                .is_some(),
        );
        rows += by_key(tx.open_table(SYNC).unwrap().get(sub).unwrap().is_some());
        rows += by_key(
            tx.open_table(SHOW_UNPLAYED)
                .unwrap()
                .get(sub)
                .unwrap()
                .is_some(),
        );
        rows += by_key(
            tx.open_table(SUBSCRIPTION_EPISODES)
                .unwrap()
                .get(sub)
                .unwrap()
                .is_some(),
        );
        if let Ok(table) = tx.open_table(UNFOLLOWED) {
            rows += by_key(table.get(sub).unwrap().is_some());
        }
        if let Ok(table) = tx.open_table(crate::tables::COVER_SOURCES) {
            rows += by_key(table.get(sub).unwrap().is_some());
        }
        if let Ok(table) = tx.open_table(crate::tables::COVER_PIXELS) {
            rows += table.range((sub, 0)..=(sub, u8::MAX)).unwrap().count();
        }
        rows += tx
            .open_table(SUBSCRIPTION_SIZES)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| e.as_ref().unwrap().0.value().1 == sub)
            .count();
        rows += tx
            .open_table(SHOWS)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| e.as_ref().unwrap().1.value() == sub)
            .count();
        rows += tx
            .open_table(EPISODE_IDENTITY)
            .unwrap()
            .range(identity_range(sub))
            .unwrap()
            .count();
        rows += tx
            .open_table(PRUNABLE)
            .unwrap()
            .range(index_range(sub))
            .unwrap()
            .count();
        rows += tx
            .open_table(SHOW_INDEX)
            .unwrap()
            .range(index_range(sub))
            .unwrap()
            .count();
        if let Ok(table) = tx.open_table(LEGACY_SHOW_EPISODES) {
            rows += table.range(index_range(sub)).unwrap().count();
        }
        rows += tx
            .open_table(EPISODES)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| {
                decode(e.as_ref().unwrap().1.value())
                    .unwrap()
                    .subscription
                    .0
                    == sub
            })
            .count();
        rows
    }

    /// Rows keyed by episode `id` in any table.
    pub(crate) fn episode_rows(&self, id: EpisodeId) -> usize {
        let tx = self.db.begin_read().unwrap();
        let mut rows = usize::from(
            tx.open_table(EPISODES)
                .unwrap()
                .get(id.0)
                .unwrap()
                .is_some(),
        );
        rows += usize::from(tx.open_table(AUDIO).unwrap().get(id.0).unwrap().is_some());
        if let Ok(table) = tx.open_table(PLAYBACK) {
            rows += usize::from(table.get(id.0).unwrap().is_some());
        }
        rows += usize::from(
            tx.open_table(crate::tables::UNIT_EXTENTS)
                .unwrap()
                .get(id.0)
                .unwrap()
                .is_some(),
        );
        rows += tx
            .open_table(EVICTABLE)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| e.as_ref().unwrap().0.value().2 == id.0)
            .count();
        rows += tx
            .open_table(PRUNABLE)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| e.as_ref().unwrap().0.value().3 == id.0)
            .count();
        rows += tx
            .open_table(SHOW_INDEX)
            .unwrap()
            .iter()
            .unwrap()
            .filter(|e| e.as_ref().unwrap().0.value().3 == id.0)
            .count();
        rows
    }
}
