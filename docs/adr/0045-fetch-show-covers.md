# ADR-0045: Fetch show covers

- Status: Accepted (board-checked 2026-12-12)
- Date: 2026-12-11
- Related: t-265, ADR-0040 (catalogue mirror), ADR-0022 (bounded requests),
  ADR-0004 (PSRAM), ADR-0009 (UI loop waits)
- Amended by ADR-0071: covers are also fetched before each sync.

## Context

The player screen shows no artwork. Radio France feeds carry an
`itunes:image` whose files are progressive JPEGs, which a baseline-only
decoder cannot read.

## Decision

- **Parse.** The streaming parser keeps the channel's `itunes:image href`
  (first wins, at most 256 bytes; longer is dropped). Episode images and RSS
  `<image><url>` are ignored.
- **Checkpoint v3.** The SYNC checkpoint gains `cover: String<256>`; `titled`
  becomes `current`, so v1 and v2 records sync once unconditionally (as
  ADR-0040).
- **Fetch.** After each sync pass the network task fetches the next show
  whose checkpoint cover differs from the stored one, rewriting
  `preset=568x568` to `preset=200x200`, or the `/568x568?` size of a
  `/sapik/images/<uuid>/568x568?webp=false` URL (the form live feeds carry,
  found on the board) to `/200x200?`, with a new `Purpose::Cover` (hosts
  `api.radiofrance.fr` for `/v1/services/embed/image/` and `/sapik/images/`,
  `www.radiofrance.fr` for `/s3/`, root ISRG X1) into a PSRAM buffer capped
  at 64 KiB.
- **Decode.** `zune-jpeg` 0.5 (`default-features = false`, no_std + alloc,
  progressive support) decodes to RGB, refusing images over 320x320
  (`COVER_MAX_SIDE`, checked from the header); a box filter scales to 96x96
  RGB565 (18,432 bytes). A non-square source is
  scaled to the square. Decoding runs in the network task between jobs,
  never during an audio download.
- **Decoder in PSRAM.** `JpegDecoder<ZCursor<&[u8]>>` measures 29,176 B on
  `xtensa-esp32s3-none-elf` (29,424 B on the 64-bit host). The budget is
  32 KiB, raised from 16 KiB after the measurement, on condition that the
  decoder is always heap-allocated in PSRAM through the allocator parameter:
  never on a stack and never held inside the network future (which has an
  80 KiB bound). The `const` assertion in `cover.rs` and `cover_decoder_state_fits_budget`
  guard the size. zune-jpeg 0.5.15 has no in-place constructor: `decode`
  allocates an uninitialised box and a non-inlined `write_decoder` builds the
  value through its pointer. Whether that construction is in place or goes
  through a stack temporary in `write_decoder`'s own frame depends on
  codegen; `just frame-check` is the guard. Built on the stack and moved
  instead, the
  29 KiB temporary was inlined into the network task's state machine and
  the task's deepest chain reached 99,072 B of its 79,044 B bound.
- **Store.** Two tables created by the first write (no schema bump, as
  `PLAYBACK`): `COVER_PIXELS (subscription, chunk) -> bytes` (5 chunks of at
  most 4,096 bytes) and `COVER_SOURCES subscription -> url`. The source row
  is the commit marker: removed before the first chunk, written after the
  last, so a torn write reads as "no cover".
- **Network task.** After each successful sync, `fetch_covers` asks
  `NextCover` (outside any catalogue batch) until no job and no resume are
  left, at most 64 calls. Each show is fetched (`Purpose::Cover`, the body
  appended to a PSRAM buffer that fails past 64 KiB and is held only for
  the pass), decoded, then stored as `CoverStart`, the 5 chunks (the last
  one 2,048 B) and `CoverEnd`, the commit marker. A failure is logged and
  never fails the sync. A per-cover error (HTTP status, policy, size,
  decode, storage, TLS trust) moves on to the next show; a transport error
  (`Network`: DNS, connect, timeouts, a broken body; or `Retry`: 429/503)
  ends the pass with `Ok`, since each remaining show would wait out the
  same dead network (up to about 20 s each) while the status stays
  "syncing" (`cover_error_ends_pass`). Only STOP ends the pass with an
  error. Every await is
  bounded: the transfer's deadlines (a cover body gets the feed's 300 s)
  and storage's 2.5 s per command. A cover request sends no conditional
  headers.
- **Chunks out of line.** `CoverChunk` carries its bytes as the
  allocator-backed `AudioChunk`, like `DownloadChunk`, and
  `Reply::CoverChunk` holds an `Option<AudioChunk>`. An inline 4 KiB
  `heapless::Vec` in `Reply` grew every task frame that passes a `Reply`
  (SD worker 40,944 to 56,512 B, network task 75,392 to 111,424 B); inline
  in `Command` it failed frame-check too. `ReadCover` therefore needs the
  runtime's chunk allocator, like `ReadAudio`.
- **Show.** The play callback records the show, and the 250 ms push again
  whenever the playing episode changes (one started from the serial
  console, or not listed at `play`); the catalogue mirror reads
  its cover (5 bounded round trips) when it changes; `Pod` gains
  `in property <image> now-playing-cover`.

## Checked facts

- `zune-jpeg` 0.5.15 with `default-features = false` is type-checked for
  `xtensa-esp32s3-none-elf` (no `std`) by every build: `cover.rs` holds a
  compile-time assertion that the decoder state fits the budget, and the
  firmware links and calls it since the network task fetches covers.
- It decodes a progressive 200x200 synthetic JPEG on the host
  (`cover_progressive_fixture_decodes_to_its_size`).
- License `MIT OR Apache-2.0 OR Zlib`: accepted by `deny.toml` unchanged.

## Consequences

- One more dependency and 29 KiB of transient PSRAM per decode.
- `zune-jpeg` allocates its internal buffers (coefficients, RGB output,
  upsampling) through the global allocator, which cannot be redirected to the
  decoder's `A`. Peak global allocation measured on the host for the 200x200
  progressive fixture (`decode_progressive_200_peak_allocation_is_recorded`,
  counting allocator, decoder state included): 312,736 B (about 305 KiB),
  asserted under 512 KiB. A 320x320 image, the largest accepted, needs
  300 KiB for its RGB output alone. On the board these allocations land in PSRAM:
  esp-alloc 0.11's `GlobalAlloc::alloc` calls `alloc_caps` with no required
  capability, which tries the regions in registration order, and
  `Board::init` registers the 8 MB PSRAM region (`psram_allocator!`) before
  the two 64 KiB internal ones. The long-lived PSRAM users (framebuffer,
  player ring of 384 KB, redb cache of 256 KiB, network buffers of about
  320 KB, its 80 KiB future and the 64 KiB cover body, the SD owner's
  state) add up to well under 2 MB, so several MB stay free for a decode's
  305 KiB. This is a static budget: no heap-usage log was taken during a
  decode. An allocation zune makes when PSRAM cannot serve it falls back to
  the internal regions, and aborts when they cannot either.
- The decoder is strict (`set_strict_mode`): a truncated body is a decode
  error instead of a grey-filled picture. A real cover with a minor quirk is
  then dropped (logged, no cover) rather than shown damaged.
- The 320x320 limit is checked from the parsed header (`decode_headers`)
  before any pixel is decoded, not through `DecoderOptions` max width and
  height: those make the header fail with an undifferentiated format error,
  so `TooLarge` could not be told from `Format`.
- Network task: its deepest chain is 69,472 B of the 79,044 B bound
  (67,152 of 79,412 before; the `.stack` region shrank by 368 B). The
  network future measures 64,544 B of its 80 KiB `NETWORK_FUTURE_BYTES`
  (`-Zprint-type-sizes`): `fetch_covers`' state (59,088 B) is smaller than
  `synchronize`'s (60,800 B), so the bound is unchanged.
- Decoding is synchronous on core0, between network jobs: it holds the
  executor for as long as zune takes on a 200x200 progressive JPEG (not
  measured on the board). `COVER_MAX_SIDE` is therefore 320, not 600: only
  the 200x200 preset is requested, and a 568x568 progressive decode (a URL
  the rewrite misses, or a redirect to the large preset) is unmeasured and
  could exceed the 3 s input-stall watch (`INPUT_STALE_MS`, `src/input.rs`);
  the MWDT reset would then repeat after every sync, since the same cover
  is retried: a reboot loop.
- Orphan cover rows for deleted shows are harmless: there is no
  unsubscribe, and subscription ids are monotonic, so a row is never read
  for another show.
- The pass's 64-step cap restarts from the first show each pass: a cover
  past the cap is starved only behind more than about 56 persistently
  failing covers.
- Firmware image (`just build`, `xtensa-esp32s3-elf-size -A`): the branch
  adds 214,328 B of flash over its base `b152f41` (`.text` +200,272,
  `.rodata` +13,544, `.data` +512), of which the cover fetch and zune-jpeg's
  code (Task 7, over `093e7d8`) are 130,092 B (`.text` +117,076, `.rodata`
  +12,648, `.data` +368). Internal RAM: `.data` grows 368 B over `093e7d8`,
  taken from core0's main stack; over the base, `.bss` shrinks 4,032 B and
  the main stack grows 3,520 B.
