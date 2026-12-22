# ADR-0067: « Lire » downloads, then plays

- Status: Accepted; board check pending
- Date: 2026-12-22
- Related: t-474; amends ADR-0066 (« Télécharger »)

## Context

ADR-0066 downloads a window of five unread episodes per show; an older one
needed « Télécharger » on its expanded row, then a second visit to play it.
Every unread row outside the window read « En attente » like the window's
own: the list did not tell an episode heading for the pod from one that
would never come.

## Decision

- **One button: « Lire ».** On a downloaded episode it plays, as before.
  On an unread episode not on the pod it does what « Télécharger » did
  (`Command::Want`: downloaded right after the running one) and plays the
  episode once downloaded. « Télécharger » leaves the row; the
  `download` callback stays for the cloud of a remote row, which downloads
  without playing (t-486).
- **The wait lives in RAM, one at a time.** The library task holds the
  waited episode and, once the want is applied, asks
  `Command::EpisodeState(id)` every 2 s at most: downloaded, it hands it
  to the UI loop, which plays it; read, gone, no longer lined up (a failed
  tapped download drops back out of the window, ADR-0066) or after 30 min,
  the wait ends. Before the want is applied the episode reads as not lined
  up, so the wait is only checked once the library task applied it. Another « Lire », « Écouté » on
  it, or resuming a paused episode (t-483) replaces or ends it. `play-pending` names it; its row shows ▶ inside
  the download ring.
- **Three states for an unread episode not on the pod.** `LinedUp(show)`
  names the window, the wanted episodes and the kept partial; the listing
  asks it after the episodes. Lined up: dotted ring and ⬇ (« En
  attente »). Not lined up: `DownloadState.remote`, an empty galet ring
  and a cloud (« Non téléchargé »). The walk is bounded: at most
  `MAX_WINDOW_WALKS` (4) × `MAX_VISITED` (32) keys; a window behind more
  read episodes than that lists short and its rows read as remote.

## Consequences

- A restart forgets the waited episode: it stays wanted until then, and
  downloads without playing once the wait is lost.
- A failed tapped download ends the wait; « Lire » again asks again. A
  window episode keeps its slot when it fails (ADR-0066), so its wait ends
  only after 30 min: offline, Lire does not start playback hours later.
- The playback starts up to one library turn (2 s) after the download
  ends.
- The listing makes one more bounded storage command per pass.

## Rejected

- **Keep « Télécharger » beside « Lire »:** two steps for the common
  case, and a third button on a 72 px row.
- **A persisted wait:** after a restart, an episode starting on its own
  minutes later surprises more than it helps.
