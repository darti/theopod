//! The state indexes, kept in step with each episode write (ADR-0022).
//!
//! `reindex` updates the prune, show and eviction indexes; `holds_media`
//! tells which states may own a file, for the unfollow purge and the erase.
use super::{AudioState, EpisodeId, EpisodeState, Error, SubscriptionId, db_error, prune, shows};
use crate::tables::EVICTABLE;
use redb::WriteTransaction;

/// Whether an episode in audio state `audio` may hold a temp or audio file.
pub(super) fn holds_media(audio: AudioState) -> bool {
    matches!(
        audio,
        AudioState::Downloading | AudioState::Available | AudioState::Deleting
    )
}
/// Whether the reclaim policy may evict an episode in `state`.
pub(super) fn evictable(state: EpisodeState) -> bool {
    state.read && state.audio == AudioState::Available
}
/// The eviction index key: the reclaim policy's order.
pub(super) fn evict_key(id: EpisodeId, published: Option<i64>) -> (u8, i64, u64) {
    (u8::from(published.is_none()), published.unwrap_or(0), id.0)
}
/// Keep `EVICTABLE` in step with an episode write, in its transaction.
pub(super) fn reindex(
    tx: &WriteTransaction,
    subscription: SubscriptionId,
    id: EpisodeId,
    old: Option<(EpisodeState, Option<i64>)>,
    (state, published): (EpisodeState, Option<i64>),
) -> Result<(), Error> {
    prune::reindex(tx, subscription, id, old, (state, published))?;
    shows::reindex(tx, subscription, id, old, Some((state, published)))?;
    let old = old
        .filter(|&(s, _)| evictable(s))
        .map(|(_, p)| evict_key(id, p));
    let new = evictable(state).then(|| evict_key(id, published));
    if old == new {
        return Ok(());
    }
    let mut table = tx.open_table(EVICTABLE).map_err(db_error)?;
    if let Some(key) = old {
        table.remove(key).map_err(db_error)?;
    }
    if let Some(key) = new {
        table.insert(key, ()).map_err(db_error)?;
    }
    Ok(())
}
