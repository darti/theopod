# ADR-0041: Index each show's episodes

- Status: Accepted; amends ADR-0040, ADR-0032 (migration); index replaced by
  ADR-0042's (schema 6)
- Date: 2026-12-10
- Related: t-289, ADR-0040 (catalogue mirror), ADR-0032 (schema 4 tables),
  ADR-0022 (bounded requests), ADR-0010 (offline after a failed request)

## Context

The catalogue mirror (ADR-0040) listed the Library by scanning every
episode of the card: one `Command::Episodes` page of 16 records per storage
round trip, about 214 round trips for 3,418 episodes, every 30 s (2 min
while playing) and after every action. On the board the Library took
minutes to fill. It only needs each show's unplayed count and the selected
show's newest 50 episodes.

## Decision

- **Tables (schema 5).**
  - `SHOW_EPISODES` ("show_episodes"): `(subscription, dated, date, id)` →
    (). A show's newest episodes are its last keys; undated ones sort first,
    so they list last, as before.
  - `SHOW_UNPLAYED` ("show_unplayed"): subscription → episodes not marked
    read; a missing row is 0 and it never goes below 0 (self-healing, like
    ADR-0032's counts).
  Both are written in the transaction of every episode write (create,
  state change, prune), next to `EVICTABLE` and `PRUNABLE`. `validate` does
  not open them (open-time read bound, t-133).
- **Commands.** `Command::Episodes` (full scan) is removed. The mirror sends
  `IndexShows`, then `Shows(after)` (8 shows with their counts per page) and
  `ShowEpisodes { show, before }` (16 rows per page, newest first, resuming
  below the last examined key). A refresh is a handful of round trips.
- **Stale entries.** An index key whose episode is missing, unreadable or
  belongs to another show is skipped, counted in the page's `skipped` and
  logged by the mirror; it is never fatal. A page examines at most 32 keys
  and 16 KiB of records, so stale keys cannot push it past its budget; the
  next page resumes after the last key examined.
- **Migration.** Unlike ADR-0032, no re-provisioning: opening a schema 4
  catalogue adds both tables empty, sets the `show_indexed` cursor to 0 and
  the schema to 5, in one small commit. `IndexShows` then indexes the next
  32 episodes per request (one commit each, well inside the 1 s budget)
  until the cursor reaches the end (`u64::MAX`); once complete it reads
  nothing. Episode writes index only ids below the cursor, so the backfill
  and the writes count each episode once. Until complete, the index reads
  refuse with `InvalidState`; the mirror finishes the backfill before
  listing, so the first Library after the upgrade takes one-time steps
  (about 107 for 3,418 episodes). An unreadable record is passed over, not
  retried on every boot. The backfill refuses to run inside a batch, whose
  commit could be dropped after the step reported progress.
- **Measured** (5,000 episodes, cold cache, `just test-catalogue-bounds`;
  budget 500 sector commands): migrating open 192, worst backfill step 396,
  show page 24, episode pages 160 and 280.

## Alternatives

- **Change counter only** (skip a refresh when nothing committed): ends the
  periodic reloads but leaves the first load and every show change at
  minutes.
- **Re-provision** (ADR-0032's path): erases the downloaded audio; the
  backfill costs one-time bounded steps instead.
- **One command building the whole Library in the owner**: still reads every
  record on a cold cache, past a request's budget.

## Consequences

- The migration is one way: firmware before this one refuses a schema 5
  catalogue (`Schema`), and only re-provisioning (`sd-provision-v3`, which
  erases the card) makes the card usable by it again.
- Each episode write touches two more small tables.
- A backfill step that overruns its budget takes storage offline until
  reboot (ADR-0010); the worst measured step uses 80% of it. On the board
  (3,418 episodes) the Library now fills in seconds.
- Not done yet: backfilling in the background before the first Library
  open, a rebuild command, an open-time sanity check of a complete index,
  and row fields kept in the index to spare record reads.
