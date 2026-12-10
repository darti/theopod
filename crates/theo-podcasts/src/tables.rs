//! redb tables of the podcast catalogue (ADR-0022). Values keep the byte
//! layouts of schema 2 (schemas 4 and 5 add tables only); keys are typed, so
//! ranges keep their order.
use redb::TableDefinition;

pub(crate) const SCHEMA: u64 = 5;
/// The schema migrated on open by adding the show index (ADR-0041).
pub(crate) const SCHEMA_WITHOUT_SHOW_INDEX: u64 = 4;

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
/// Show index (ADR-0041): (subscription, dated 1 / undated 0, publication
/// date, episode id) → (), so a show's newest episodes are its last keys.
pub(crate) const SHOW_EPISODES: TableDefinition<(u64, u8, i64, u64), ()> =
    TableDefinition::new("show_episodes");
/// Subscription id → its episodes not marked read (ADR-0041).
pub(crate) const SHOW_UNPLAYED: TableDefinition<u64, u64> = TableDefinition::new("show_unplayed");
/// Named `u64` counters, keyed by the constants below.
pub(crate) const COUNTERS: TableDefinition<&str, u64> = TableDefinition::new("counters");

pub(crate) const NEXT_EPISODE: &str = "next_episode";
pub(crate) const NEXT_SUBSCRIPTION: &str = "next_subscription";
pub(crate) const UNITS_USED: &str = "units_used";
pub(crate) const SCHEMA_KEY: &str = "schema";
/// Episodes with a lower id are in the show index; `u64::MAX` once all are.
pub(crate) const SHOW_INDEXED: &str = "show_indexed";
