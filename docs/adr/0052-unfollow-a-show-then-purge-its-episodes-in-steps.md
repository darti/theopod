# ADR-0052: Unfollow a show, then purge its episodes in steps

- Status: Accepted; runtime, contract and UI pending (t-373 to t-375)
- Date: 2026-12-16
- Related: t-371, t-372 (parent t-370); ADR-0022 (bounded catalogue work),
  ADR-0030/ADR-0045 (media leases and unlinks), ADR-0041 (show index)

## Context

A followed show can hold thousands of episodes, their audio and its
cover. Théo must be able to stop following a show from its Années
screen, and the show must vanish at once. Deleting everything in one
commit breaks the 1 s podcast-request budget (500 sector commands):
at the scale target, one show holds 5,000 episodes. The show index
(ADR-0041) cannot enumerate a show either, because it is incomplete
while its backfill runs.

## Decision

- **Unfollow is one commit.** `Catalogue::unfollow` removes the
  subscription, its `SHOWS` entry, sync checkpoint, counts and cover. It
  then inserts the subscription into a new `UNFOLLOWED` table. The show
  leaves every listing in that commit. An unknown subscription returns
  `NotFound` and commits nothing. Ids stay monotonic, so following the
  show again gets a new id while the old one is still being purged.
- **Episodes are enumerated through their identities.** Every episode,
  tombstones included, has an `EPISODE_IDENTITY` entry keyed by
  subscription first, so that range lists the show completely.
- **`unfollow::purge_step`: one bounded commit per step.** Each step
  takes the first unfollowed show and up to 16 identities. It forgets at
  most 2 episodes, with all of their rows: episode, audio, playback,
  evictable, prunable and show-index entries. An episode that may hold
  media is forgotten alone, its temp file and audio unlinked in the same
  batch, like a reclaim step. An identity whose record belongs to another
  show, or no longer decodes, is dropped and the record kept, so one bad
  row cannot wedge the purge. Identities are hash-ordered, so each
  episode dirties its own leaf in every table. At the scale target on a
  cold cache, a step costs up to 453 commands; 4 episodes cost 637.
  5,000 episodes without audio take 2,502 steps (2,500 for the episodes,
  2 for the leftovers and the marker).
- **Leftovers, then the marker.** When no identity is left, steps delete
  any stale index entries of the show, 16 per index per commit. The last
  step, finding no identity and no entry, removes the counts and the
  `UNFOLLOWED` marker.
- **A leased episode blocks the purge.** If the next episode's audio is
  leased for playback, the step returns `Busy` and commits nothing. The
  firmware stops playback of the show before unfollowing it (t-374).
- **A removed show takes no new rows (t-372).** An id the catalogue
  allocated (ids are monotonic) and no longer follows is removed.
  Episode upserts, sync checkpoints, tombstone sweeps, cover writes and
  `finish_download` for it return `NotFound`, a non-fatal refusal that
  writes nothing, and a queued download of it is skipped. A sync,
  download or cover in flight at the unfollow thus cannot recreate rows
  the purge has passed. A download ending after the unfollow is not
  published: it is left `Downloading`, and the purge unlinks its temp
  file. Ids never allocated are not refused; a missing id counter is
  `Corrupt`, so the guard never fails open. Reading or an audio
  transition may still recount a removed show: the purge's last step
  forgets its counts again.
- **Resumable.** The marker is durable, so after a reboot the owner keeps
  calling `purge_step` until it returns `Done`.
- `UNFOLLOWED` is created by the first unfollow. `validate` does not open
  it, so the schema version is unchanged.

## Consequences

- The show disappears from the UI immediately. Its storage is freed over
  minutes of background steps (2,502 at the scale target).
- Running the steps in the podcast runtime and resuming them at boot is
  t-373. A sync refused mid-pass now fails the whole pass with a
  backoff (the network task sees a protocol error); t-373 should end
  that show quietly instead.
- Two unfollowed shows are purged one after the other, in id order, so
  a show left `Busy` holds back every later one. The lease is checked
  when the step is planned; `purge_step` holds the media store and the
  catalogue mutably, so no lease or download starts before its commit.
- Each guarded write reads `SUBSCRIPTIONS` once more (and `COUNTERS`
  only for an absent id): one point lookup in a small table.
- An unfollowed show's storage is leaked on firmware older than this
  change; the marker makes newer firmware resume the purge.
- Episodes whose record no longer decodes stay in `EPISODES` under the
  removed id; the purge cannot tell whose they are.
