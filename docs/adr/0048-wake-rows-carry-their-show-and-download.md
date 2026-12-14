# ADR-0048: Wake rows carry their show and download

- Status: Accepted; firmware source pending (t-273)
- Date: 2026-12-14
- Related: t-345, ADR-0034 (UI contract), ADR-0046 (alarm edge cases)

## Context

Mockup 10 (Playlist Réveil) puts a state and a show under each title
("40 % · Encore une histoire", "Prêt · Bestioles"), and mockup 11 (Ça
sonne) puts "Les Odyssées · n°2 de la playlist" under the ringing episode.
`WakeEpisode` held only `title`, `played`, `downloaded` and `next`: the UI
could show neither the show nor a download's progress, so the rows showed
their state alone and the ring card its place alone.

## Decision

- `WakeEpisode` gains **`show-title: string`** (empty when unknown) and
  replaces `downloaded: bool` with **`download: DownloadState`** and
  **`download-percent: int`**, the fields and ranges of `Episode`.
- The backend sends the show's title, not its id. Rejected: `show-id`
  plus a `Lookup.show-title(id)` as `Episode` rows do. Slint has no
  `find`, so that lookup is an unrolled chain over `shows`, and `shows`
  may not hold the show (capped at 50); the backend always knows the
  title, and an empty one is a clean "unknown". Cost: up to 50 copied
  strings, re-pushed when a show is renamed.
- `Format.wake-meta` names the state like an episode row's meta line,
  shorter: "prochain", "Écouté", "Échec" (corail), "40 %", "En attente",
  "Prêt"; offline, a download "Attend le réseau" or "Attend le réseau ·
  40 %" (t-244). The show follows
  in galet, elided; without one, the state stands alone.
- `Lookup.wake-place` prefixes the show to the ringing episode's place.

## Consequences

- MVP: `downloaded` is gone, no shim; the simulator derives the new fields
  from its catalogue. The firmware does not push `wake-playlist` yet
  (t-273): its binding must fill the show title and the download state.
- A Wake row duplicates its episode's download state; the backend keeps
  both lists in step, as it already does for `played`. A row stays while
  its episode is not downloaded (queued, downloading or failed: never
  `next`); a row whose show is gone has an empty `show-title`.
- On the ring card a long show elides the place ("n°2 de la playlist"):
  the show is the more useful half.
