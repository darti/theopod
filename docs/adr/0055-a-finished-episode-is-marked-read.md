# ADR-0055: A finished episode is marked read

- Status: Accepted
- Date: 2026-12-18
- Related: t-388 (found by t-227); ADR-0026 (player), ADR-0034 (the
  simulator's fake backend follows the firmware)

## Context

t-227 tied each rule of the simulator's fake backend to the firmware code
it copies and found three differences:

1. At the end of an episode the simulator marked it played; the firmware
   saved position 0 but left it unread.
2. « Écouté » on the playing episode made the simulator rewind it and stop
   playback; the firmware's `Catalogue::mark_read` only sets `read`.
3. The simulator downloaded a queued episode even once played; the
   firmware's `next_job` skips read episodes.

The firmware is the source of truth (ADR-0034) unless a product choice says
otherwise. 1 and 2 are product choices.

## Decision

- **Hearing an episode to the end marks it read.** The player sets
  `finished` in `PlayStop` when the last frame was decoded and the output
  drained it; the SD owner saves position 0, then marks the episode read
  (two commits: a failure between them leaves it rewound but unread, as
  before). A child who heard an episode through should not find it still
  counted unplayed. A stop, a seek or an error before the end, or an end
  reached without audio output, leaves `read` alone.
- **Marking the playing episode read does not touch playback.** The button
  records a judgement (« déjà écouté »); cutting the sound or losing the
  place would punish pressing it while listening. The simulator now only
  sets `played`, as `mark_read` does.
- **Read episodes are not downloaded.** The simulator skips them as
  `next_job` does.

## Consequences

- `Command::PlayStop` gains `finished: bool`; every caller passes it.
- A finished episode leaves the unplayed counts and, read with its audio
  `Available`, becomes a candidate for eviction (`evictable`,
  catalogue_index.rs) like any episode marked read by hand. Wake episodes
  heard to the end follow the same rule.
- Playing a read episode resumes from its saved position (0 when it was
  finished), on the board and in the simulator. The player side has no
  host test; it was checked on the board on 2026-12-18: episode 1, played
  to its end over USB `PLAY`, stopped at frame 0 without a save warning
  and showed « Déjà écouté ».
- The fake backend has no `Differs` note left; each rule names the firmware
  code it mirrors.
