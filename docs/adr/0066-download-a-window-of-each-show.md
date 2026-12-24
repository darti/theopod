# ADR-0066: Download a window of each show

- Status: Accepted; board check pending
- Date: 2026-12-21
- Related: t-463; amends ADR-0017 (admission to `Queued`) and ADR-0029
  (the kept partial)

## Context

On the 2026-12-21 board run every unread episode of every followed show sat
in `Queued`, and `NextJob` offered them all: whole feeds were downloaded, at
about 25 episodes an hour and some 70 MB each. A morning's new episodes
waited behind the back catalogue, and the card filled with episodes nobody
would play.

## Decision

- **A window of `AUTO_DOWNLOADS` (10) per show.** `NextJob` walks each
  show's unread episodes newest first, through `SHOW_INDEX` keys only
  (`Catalogue::unread_below`), and offers the queued ones among the ten
  newest unread; downloaded and downloading ones fill window slots too.
  Marking an episode read frees its slot: the next pass offers the next
  older one. The window was 5 until 2026-12-24, then 10 at the user's
  request: at some 70 MB an episode, 700 MB a show, well within the
  board's 64 GB card.
- **A key cursor.** `JobCursor` holds the show and the last `ShowKey`
  walked, never a rank: an episode read or added during a pass neither
  skips nor repeats one. A walk visits at most `MAX_VISITED` keys per reply
  and resumes below the last one, so a long run of read episodes stays
  within one reply's budget.
- **A tapped episode comes next.** `Command::Want(id)` (« Télécharger » on
  an expanded row, or `DOWNLOAD <id>` over USB) admits a `Missing` unread
  episode to `Queued` and remembers it in RAM, in tap order (at most
  `MAX_WANTED`, 8: a ninth tap forgets the oldest; a repeated tap keeps its
  place). `NextJob` offers the kept partial first (ADR-0029), then each
  wanted episode once, then the windows. The running download is never cut. A read, downloaded,
  reclaimed or unknown episode, or one of a show being unfollowed or
  erased, is rejected and changes nothing.
- **No new state and no migration.** Admission and `AudioState` are
  unchanged; only the walk that picks the next job changed.
- The end of the show-index backfill wakes the download loop: before it no
  window can be walked.

## Consequences

- Episodes older than a show's five newest unread download only on a tap.
- A tapped episode whose download fails returns to the windows' rules: it
  needs another tap.
- A reboot forgets the wanted episodes; they stay `Queued`, outside any
  window.
- A tap while the card is full is served once space is freed (a read
  episode, a reclaim); nothing shows meanwhile.
- After « Télécharger » the row keeps its focus on the now-disabled first
  button: BOOT pressed again does nothing, never Écouté.
- An episode that always fails keeps its window slot: it is offered again
  each pass, and the episodes behind it wait.
- Card space is no longer bounded by the queue: at most 5 × the followed
  shows, plus tapped episodes; the pressure reclamation of ADR-0017 still
  applies.
- A wake-playlist episode outside its show's window does not download by
  itself.

## Rejected

- **A new admission rule** (admit only five per show to `Queued`): every
  catalogue already holds whole feeds in `Queued`, so it needs a migration,
  and refilling on a read means re-admitting.
- **A rank cursor** (the nth episode of a show): a read or a new episode
  during a pass shifts ranks, so the walk skips or repeats one.
- **Cutting the running job on a tap:** it loses its progress, or keeps a
  second partial the single temp cannot hold.
