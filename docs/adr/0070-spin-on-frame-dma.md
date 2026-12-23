# ADR-0070: Spin on the frame DMA

- Status: Accepted
- Date: 2026-12-22
- Related: t-485, t-484; ADR-0069 (flush on the scan), ADR-0009 (bounded
  waits), ADR-0004 (`PsramTxBuf`)

## Context

Flushes took 116 to 298 ms while a download ran, against 15 ms without,
in portrait and landscape alike (landscape only dirties more rows). A
frame goes out in chunks of at most 32,704 bytes (`MAX_TRANSFER_LEN`), and
`send_frame` awaited each chunk's DMA. The UI shares core0's executor with
the network task: each await handed core0 to a TLS record, which holds it
for up to 600 ms in one poll. A flush that long spans many refreshes and
tears whatever ADR-0069 does.

Timing each chunk on the board (`frame-stats`) showed the DMA itself runs
at 19 to 20 MB/s, about 1.6 ms a chunk, download or not.

## Decision

`send_frame` **spins on the transfer's completion**, up to 4 ms a chunk
(a 32 KB chunk takes 1.6 ms), instead of awaiting it; past that it awaits
as before (ADR-0009). A chunk that outlasts the limit stops the spinning
for 100 ms: a stalled bus then holds core0 at most 4 ms in 100, not 4 ms
for every chunk of a frame.

## Consequences

- Flushes take 13 to 22 ms during downloads, in both orientations, and
  the panel shows no cut line (board check 2026-12-22).
- Core0 is busy for the whole flush, about 18 ms for a full frame. The
  network task and input wait that long; audio decoding and I2S run on
  core1 and do not.
- `frame-stats` logs the chunks, bytes and DMA rate every 2 s, and how
  many chunks outlasted the spin.
- Alternative left aside: the UI on a higher-priority interrupt executor.
  It would also cut the delay before a flush starts, but moves Slint and
  its `Rc` state to another executor; worth it only if renders, not
  flushes, become the bottleneck.
