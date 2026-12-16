# ADR-0052: Unfollow a show, then purge its episodes in steps

- Status: Accepted; contract and UI pending (t-374, t-375)
- Date: 2026-12-16
- Related: t-371 to t-373 (parent t-370); ADR-0022 (bounded catalogue work),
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
- **An episode in use blocks the purge.** If the next episode's audio is
  leased for playback, or it is the download in flight, the step returns
  `Busy` and commits nothing: unlinking would pull the file from under
  the player or the writer. The firmware stops playback of the show
  before unfollowing it (t-374).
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
- **Driven by the library mirror task (t-373).** `Command::Unfollow`
  commits the unfollow; `Command::PurgeStep` runs one step and answers
  `Pending`, `Busy` or `Done`. The library task (which needs only the
  card, not the network) sends one step per turn, 5 ms apart or 100 ms
  while an episode plays, and pauses 2 s after `Busy` (a new unfollow
  ends the pause). It waits while storage does not list. Each unfollow
  wakes it; the serial `UNFOLLOW <show id>` sends one.
- **Resumable.** The marker is durable, and the library task steps once
  at boot, so an interrupted purge resumes until `Done`.
- **A sync refused by an unfollow skips the show.** On a protocol error
  the network task asks the subscription cursor again: when the show is
  gone, it aborts the refused session and goes on with the next show
  instead of failing the pass with a backoff. Any other case keeps the
  original error.
- `UNFOLLOWED` is created by the first unfollow. `validate` does not open
  it, so the schema version is unchanged.

## Consequences

- The show disappears from the UI immediately. Its storage is freed over
  minutes of background steps (2,502 at the scale target).
- A download of the show in flight at the unfollow runs to its end
  before the purge reaches its episode; it is not published (t-372).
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
