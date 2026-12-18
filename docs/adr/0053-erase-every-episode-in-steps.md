# ADR-0053: Erase every episode in steps

- Status: Accepted (catalogue, t-381; runtime and serial `ERASE`, t-382;
  contract `Pod.erase-all`, t-383; Paramètres confirmation, t-384)
- Date: 2026-12-17
- Related: t-344 (parent); ADR-0022 (bounded catalogue work), ADR-0030
  (media leases), ADR-0052 (unfollow purge, same step pattern)

## Context

Settings offer "delete all episodes": every downloaded file leaves the
card. Deleting the audio alone is not enough: an unread episode without
audio goes back to the download queue, so the pod would fetch it all
again. Like the unfollow purge, the work cannot fit one commit: at the
scale target the catalogue holds 5,000 episodes, and a podcast request
has 500 sector commands.

## Decision

- **Delete and mark read (user decision).** Every episode imported
  before the request ends read and without audio: `Available` and
  `Deleting` become `Reclaimed`, `Queued` and `Downloading` become
  `Missing`. Nothing is downloaded again; episodes imported later (newer
  publications) download as usual. Catalogue entries, playback positions
  and the follow list stay.
- **One commit records the request.** `Catalogue::erase_all` writes two
  counters, `erase_next = 1` and `erase_end` = the next episode id. A new
  request restarts the walk and extends it to the episodes imported
  since. `validate` does not read them: no schema change.
- **`erase::erase_step`: one bounded commit per step.** Each step reads
  up to 16 episodes from `erase_next` in id order. It rewrites at most 2
  that need it (unread, queued or holding media), through the same state
  rewrite as other transitions, so the show, prune, eviction and unplayed
  indexes follow. An episode that may hold media goes alone, its temp
  and audio unlinked in the same batch, like a reclaim step. Then the
  cursor moves on, never back; past `erase_end` both counters go. A
  step may rewrite nothing and only move the cursor (16 episodes that
  need nothing). The rewrite sets the state directly, outside
  `valid_transition`: `Available` goes straight to `Reclaimed`, its file
  unlinked in the same batch. At the scale target
  over 4 shows on a cold cache a step costs up to 460 commands (4
  episodes: 676). 5,000 unread episodes take 2,501 steps; episodes
  already read and without audio cost a read only.
- **Skipped.** A record that no longer decodes is left as it is, audio
  included. An unfollowed show's episodes are left to its purge, which
  forgets them with their files (ADR-0052).
- **An episode in use blocks the erase.** Its audio leased for playback,
  or the download in flight: `Busy`, nothing committed. The firmware
  stops playback before requesting the erase (t-383). The driver must
  pass the download in flight (t-382), or the erase would unlink its temp
  file under the session. Skipping a busy episode for a second pass was
  rejected: one pass keeps the cursor a single number.
- **No download of an episode being erased.** Admission skips an episode
  whose id the erase will still visit, and a download ending then is not
  published (`RetryLater`; `finish_download` returns `InvalidState`): the
  erase unlinks its temp file.
- **Resumable.** The counters are durable; the driver (t-382) steps at
  boot until `Done`, as for the unfollow purge. The unlinks are
  idempotent: a crash between an unlink and its commit leaves the cursor
  in place, and the retried step finds the file gone.
- **Driver.** `Command::EraseAll` commits the request (also the serial
  `ERASE`); the library mirror task sends `Command::EraseStep` with the
  same walk driver as the purge: one step per turn, 5 ms apart (100 ms
  while playing), `Busy` pausing it 2 s, a failure 5 s. Both walks share
  the turn, the purge first: it forgets episodes the erase would
  otherwise rewrite. `Pod.erase-all()` queues the request on the library
  task, then stops playback (t-383); theo-sim marks every episode read and
  without audio at once. A walk that ends lists the library again (the
  purge too, from t-382). The first `Busy` and the first failure of a streak
  are logged. The pacing lives in `theo_podcasts::walk`, host-tested.
- **Status for the UI (t-394).** `Pod.erase-state` is `erasing` from a
  request until a `Done` asked after the last one (an erase resuming at
  boot shows from its first step), and `failed` while steps fail (they
  retry every 5 s, back to `erasing` on the next success) or after a lost
  or refused request: the library queue full, or `EraseAll` failing (no
  card, storage error). Those are not retried; `failed` stays until the
  next request. `theo_podcasts::walk::WalkStatus` derives it from the
  walk's state, host-tested: a failure counts for the request its step
  was asked for, so a newer request runs. The firmware publishes it in an
  atomic after each step and stores `Running` after each request's bump
  (`SeqCst`, so a step's publication cannot hide a request). A request
  lost while an erase runs leaves `Running`: that erase covers it. With
  the card out no step runs, so a running erase shows `failed` until it
  is back. The UI shows a banner, the failure closable, open again on
  each change of state and each request. A second request while one runs
  restarts the walk over the episodes imported since; nothing blocks it.
  The firmware does not check the card first: the UI only offers
  Supprimer with a card, and without one `EraseAll` fails, so the request
  shows `failed`. theo-sim shows `erasing` 3 s, and `failed` without a
  card.
- **Corrupt counters.** Both are written in one commit. A lone counter
  counts as no erase rather than a fatal error, which would disable every
  download; a new request writes both again. A cursor past the end ends
  the walk. The end itself is trusted, like the other counters.

## Consequences

- The files go over minutes of background steps; the UI shows every
  episode read at once only for those already rewritten.
- A download or playback in progress delays the erase until it ends.
- `catalogue.rs` reached the 1,000-line limit: the eviction index helpers
  moved to `catalogue_index.rs`.
