# theo-podcasts architecture

`no_std` (alloc) crate holding the podcast domain: Radio France sources, a
persistent catalogue, feed sync and audio download. HAL-independent and
host-tested; the firmware (`src/device/`) supplies storage, network, executor.

## Storage side (runs only on the unique storage owner, core 1)

- `catalogue`: redb database (ADR-0022) of subscriptions, episodes, sync
  checkpoints and local state. `tables` defines the redb tables; the
  `catalogue_*` modules add codec, pruning, sweep and the per-show index.
- `units`, `unit_media`: audio bodies live in 1 MiB raw allocation units
  (ADR-0020). `units` persists bitmap, counter and extents in the catalogue;
  `unit_media::UnitMedia` implements `media::MediaStore` (the ID-addressed
  store the owner supplies) over them.
- `provision`, `provision_guard`: destructive v3 card initialization.
- `recovery`, `reclaim`: boot recovery by local identity; space-pressure
  reclamation. `playback`: saved positions; `subscriptions`: follows.
- `listing`: UI pages (ADR-0040 to 0042). `unfollow`, `erase`, `walk`:
  stepwise show purge and erase of every episode, and their pacing.
- `runtime`: `Runtime<M>` executes one `Command` at a time against the
  catalogue and media store and returns a `Reply`; it is the only entry
  point into the storage side (bounded, one catalogue commit per request).
  `runtime_command`: the protocol; `runtime_jobs`, `runtime_lined_up`: walk.

## Network side (runs in the firmware's background worker)

- `radio_france`: incremental, bounded RSS parser.
- `network_policy`: HTTPS authority, redirect and range-validator policy.
- `sync`: replayable history reconciliation with all-pages checkpoints.
- `sync_walk`: walks every followed show's feed pages, or one show just
  followed alone (ADR-0068), over a `SyncIo` trait.
- `first_walks`: the queue of shows just followed, their cut and bounded
  retries (ADR-0068).
- `download`: streaming audio publication; `resume`: same-boot resume with
  `Range`/`If-Range`; `body`: chunk pump overlapping read N+1 with store N.
- `worker`: transport-independent orchestration (`download_one`, shutdown,
  cancellation) over a `DownloadIo` trait; `service`: admission and fairness
  of background work; `setup`: local USB setup grammar; `recorded`: keeps
  the TLS error reqwless flattens into `Network(Other)`.

## Data flow

1. Setup/follow: `setup` and `Command::Follow` persist a subscription; the
   firmware walks the new show first and alone, cutting a running download
   (`first_walks`, `sync_walk::synchronize_show`, ADR-0068).
2. Sync: `service` admits a job; the worker fetches the feed under
   `network_policy`, feeds `radio_france` through `SyncChunk` commands;
   `sync` reconciles episodes into the `catalogue` and checkpoints.
3. Download: `NextJob` picks an episode among each show's
   5 newest unread ones through a `JobCursor` carried between replies.
   `download` streams it into `unit_media` (`body::pump`, `DownloadChunk`)
   and publishes it; `resume`, `recovery`, `reclaim` handle failures.
   `LinedUp` and `EpisodeState` serve the list and « Lire » (ADR-0067).
4. Every step is a boxed `runtime::Command` (PSRAM) answered by a `Reply`;
   no filesystem or database handle ever leaves core 1.
