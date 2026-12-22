# ADR-0068: Walk a just-followed show first

- Status: Accepted; board check pending
- Date: 2026-12-22
- Related: t-480; amends ADR-0029 (cutting a running job) and ADR-0059
  (a search cuts it the same way)

## Context

Following a show saved it at once, but its title is the one in its sync
checkpoint, written only at the end of a full walk of its feed. The follow
asked for a full sync, which walks every followed show in follow order: the
new show came last, behind a running download and every older feed. It sat
in the show list as an empty row, with no title and no episodes, for minutes.

## Decision

- **The new show is walked first, and alone.** `Follow` queues the show in
  `FirstWalks` (at most `MAX_FIRST_WALKS`, 4, in follow order) and cuts the
  running job, as a search does (ADR-0059). The job loop serves first walks
  before the full sync and downloads, and does not wait out a backoff for
  them. `sync_walk::synchronize_show` walks that one feed; a show unfollowed
  meanwhile is skipped.
- **A cut belongs to one job.** Only a show newly queued while no first walk
  runs raises the cut. The job loop takes it back between jobs, so it never
  reaches the next job or a search. A show already queued changes nothing.
- **A failing walk is bounded.** A walk cut by the radio, a search or a
  follow starts over, uncounted. A walk failing on its own is retried after
  the job loop's backoff, at most `MAX_FIRST_ATTEMPTS` (3) times, then the
  show leaves the queue and a full sync is asked for. Downloads and the full
  sync are never blocked by it.
- **A full queue** falls back to a full sync, as before.
- The full sync keeps its six-hour schedule; a first walk fetches covers
  after it, like the full sync.

## Consequences

- A new show gets its title and episodes as soon as its own feed is walked.
  A long feed still shows its title only at the end of its walk.
- A follow cuts a download; the partial is kept and resumed after (ADR-0029).
- The queue is in RAM: a reboot forgets it, and the full sync at boot walks
  the show.
- A show dropped after three failures waits for the full sync, which itself
  backs off on the same failure.
