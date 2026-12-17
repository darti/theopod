//! redb tables of the podcast catalogue (ADR-0022). Values keep the byte
//! layouts of schema 2 (schemas 4 to 6 add tables only, schema 6 replacing
//! schema 5's show index); keys are typed, so ranges keep their order.
use redb::TableDefinition;

pub(crate) const SCHEMA: u64 = 6;
/// The schema migrated on open by adding the show index (ADR-0041).
pub(crate) const SCHEMA_WITHOUT_SHOW_INDEX: u64 = 4;
/// The schema migrated on open by rebuilding the show index with each
/// episode's read flag (ADR-0042).
pub(crate) const SCHEMA_WITHOUT_READ_FLAGS: u64 = 5;

/// Episode id → episode record.
pub(crate) const EPISODES: TableDefinition<u64, &[u8]> = TableDefinition::new("episodes");
/// (subscription, 1 = guid / 2 = enclosure, SHA-256) → episode id. An entry
/// whose episode is gone is a tombstone (ADR-0030), collected once a
/// complete sync no longer lists it (ADR-0031).
pub(crate) const EPISODE_IDENTITY: TableDefinition<(u64, u8, [u8; 32]), u64> =
    TableDefinition::new("episode_identity");
/// Episode id → published audio length (bytes, non-zero).
pub(crate) const AUDIO: TableDefinition<u64, u64> = TableDefinition::new("audio");
/// Subscription id → canonical feed URL.
pub(crate) const SUBSCRIPTIONS: TableDefinition<u64, &str> = TableDefinition::new("subscriptions");
/// Radio France show id → subscription id.
pub(crate) const SHOWS: TableDefinition<[u8; 36], u64> = TableDefinition::new("shows");
/// Subscription id → last reconciled sync checkpoint.
pub(crate) const SYNC: TableDefinition<u64, &[u8]> = TableDefinition::new("sync");
/// Bitmap page → 4 KiB of unit allocation bits.
pub(crate) const UNIT_PAGES: TableDefinition<u16, &[u8]> = TableDefinition::new("unit_pages");
/// Episode id → unit record (state, length, extents).
pub(crate) const UNIT_EXTENTS: TableDefinition<u64, &[u8]> = TableDefinition::new("unit_extents");
/// Eviction index: one entry per read episode with `Available` audio, keyed
/// in the reclaim policy's order (no publication date last, oldest date,
/// import order = id); written in the same transaction as the episode.
pub(crate) const EVICTABLE: TableDefinition<(u8, i64, u64), ()> = TableDefinition::new("evictable");
/// Prune index: one entry per episode without audio on the card (`Missing`,
/// `Queued` or `Reclaimed`), keyed by subscription, then oldest first like
/// `EVICTABLE` (ADR-0030, ADR-0032).
pub(crate) const PRUNABLE: TableDefinition<(u64, u8, i64, u64), ()> =
    TableDefinition::new("subscription_prunable");
/// Subscription id → its episode count (pruned ones excluded; ADR-0032).
pub(crate) const SUBSCRIPTION_EPISODES: TableDefinition<u64, u64> =
    TableDefinition::new("subscription_episodes");
/// (episode count, subscription id) → (): the subscriptions by size, so the
/// largest is the last entry (ADR-0032).
pub(crate) const SUBSCRIPTION_SIZES: TableDefinition<(u64, u64), ()> =
    TableDefinition::new("subscription_sizes");
/// Episode id → saved playback position (opaque to the catalogue: the player
/// stores an AAC frame index). An absent entry is position 0. Not opened by
/// `validate`: a write transaction creates it, so no schema bump (t-199).
pub(crate) const PLAYBACK: TableDefinition<u64, u64> = TableDefinition::new("playback");
/// Show index (ADR-0041, ADR-0042): (subscription, dated 1 / undated 0,
/// publication date, episode id) → 1 when not marked read, else 0. A show's
/// newest episodes are its last keys; its months and their unplayed counts
/// are counted from its keys.
pub(crate) const SHOW_INDEX: TableDefinition<(u64, u8, i64, u64), u8> =
    TableDefinition::new("show_index");
/// Schema 5's show index, without read flags: emptied by the backfill in
/// bounded steps, then deleted (ADR-0042).
pub(crate) const LEGACY_SHOW_EPISODES: TableDefinition<(u64, u8, i64, u64), ()> =
    TableDefinition::new("show_episodes");
/// Subscription id → its episodes not marked read (ADR-0041).
pub(crate) const SHOW_UNPLAYED: TableDefinition<u64, u64> = TableDefinition::new("show_unplayed");
/// Subscription id → the cover URL its stored pixels were fetched from. The
/// commit marker of a cover: removed before the first chunk, written after
/// the last (ADR-0045). Created by the first cover write, so no schema bump.
pub(crate) const COVER_SOURCES: TableDefinition<u64, &str> = TableDefinition::new("cover_sources");
/// (subscription id, chunk index) → up to `COVER_CHUNK` bytes of the 96x96
/// RGB565 cover. Created by the first cover write; not opened by `validate`.
pub(crate) const COVER_PIXELS: TableDefinition<(u64, u8), &[u8]> =
    TableDefinition::new("cover_pixels");
/// Subscription id → (): unfollowed shows whose episodes are still being
/// deleted, in bounded steps that a reboot resumes (ADR-0052). Created by
/// the first unfollow; not opened by `validate`, so no schema bump.
pub(crate) const UNFOLLOWED: TableDefinition<u64, ()> = TableDefinition::new("unfollowed");
/// Named `u64` counters, keyed by the constants below.
pub(crate) const COUNTERS: TableDefinition<&str, u64> = TableDefinition::new("counters");

pub(crate) const NEXT_EPISODE: &str = "next_episode";
pub(crate) const NEXT_SUBSCRIPTION: &str = "next_subscription";
pub(crate) const UNITS_USED: &str = "units_used";
pub(crate) const SCHEMA_KEY: &str = "schema";
/// Episodes with a lower id are in the show index; `u64::MAX` once all are.
pub(crate) const SHOW_INDEXED: &str = "show_indexed";
/// While every episode is being erased (ADR-0053): the next episode id the
/// erase visits.
pub(crate) const ERASE_NEXT: &str = "erase_next";
/// While every episode is being erased (ADR-0053): the first episode id it
/// leaves alone, the next id allocated when the erase was requested.
pub(crate) const ERASE_END: &str = "erase_end";
/// Present while [`LEGACY_SHOW_EPISODES`] is left to drain.
pub(crate) const LEGACY_SHOW_INDEX: &str = "legacy_show_index";
