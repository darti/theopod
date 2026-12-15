# ADR-0040: Mirror the catalogue for the UI

- Status: Accepted; board check pending; listing superseded by ADR-0041
- Date: 2026-12-06
- Related: t-266 to t-271, ADR-0009 (bounded UI loop), ADR-0022 (redb
  catalogue), ADR-0023 (storage core), ADR-0034 (Pod contract)

## Context

The firmware must bind the `Pod` global (`ui/pod.slint`) to the catalogue
and the player. The UI loop cannot await storage: every catalogue read
crosses to the storage core as a bounded `runtime::Command` (2.5 s), and
the loop must never wait without a bound (ADR-0009). The Library needs
show names, which the catalogue did not keep: sync checkpoints held the
feed URL and validators only.

## Decision

- A mirror task (`src/device/library.rs`) lists shows
  (`Command::Subscription`) and episodes (`Command::Episodes`, pages of
  `listing::EpisodeRow`; both replaced by the per-show index of ADR-0041)
  into a `listing::Library` snapshot, every 30 s
  (120 s while playing), after an action, a selection change or a network
  link change. The snapshot is published as an `Arc` behind a critical
  section that only clones or swaps the pointer; the UI converts it to
  Slint models outside the lock when a generation counter moves.
- UI callbacks never await: they set atomics (selection, seek delta) or
  queue an action (mark read, refresh). A 250 ms Slint timer pushes the
  state, keeping the contract's 4 Hz cap (`src/pod.rs`).
- Storage readiness turns false after two failed listings in a row and
  true again on the next success.
- The show name is the channel `<title>` of the feed's first page, stored
  in the SYNC checkpoint, which gains a v2 record layout (a fourth string).
  `next_subscription` joins it; an unreadable checkpoint lists the show
  untitled instead of failing the listing.
- A v1 checkpoint decodes with `titled: false`, which makes its next sync
  unconditional once so the title arrives; the rewrite is v2. The change
  is one-way: older firmware rejects v2 records and resyncs from scratch.
- Seeking restarts the episode at the new position (the player has no
  in-place seek). While paused, seeks move the shown position and the
  resume (`Request::Resume`) carries their sum; the player applies it once
  the first frame gives the rate, and a stop keeps an unapplied sum for
  the next resume (t-277).

## Consequences

- Each listing read the whole catalogue in bounded steps, minutes on the
  board; ADR-0041 replaces that scan with a per-show index.
- Paused state lives in the UI binding: the player only plays, resumes
  with a shift, or stops.
- Battery and charging come from the AXP2101 since t-272; the alarm
  members keep placeholder values until their source exists (t-273).
