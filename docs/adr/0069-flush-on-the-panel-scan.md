# ADR-0069: Flush on the panel's scan

- Status: Accepted (board check 2026-12-22: TE period 16.7 ms, pulse
  0.5 ms, no cut line with ADR-0070)
- Date: 2026-12-22
- Related: t-484, t-462 (faster frames made it visible), t-485 (landscape);
  ADR-0009 (bounded waits)

## Context

Scrolling showed a cut line across the list. The CO5300 refreshes from its
own RAM at about 60 Hz while the QSPI bus writes it at 40 MHz: a portrait
frame takes 18 to 25 ms to send, longer than a refresh (16.7 ms). Nothing
lined the two up, so the scan crossed the write somewhere down the screen
and showed the top of the new frame over the bottom of the old one. Once
t-462 cut the render time, frames followed each other faster and the cut
showed on most of them.

The driver never turned the tearing-effect output on (TEON, 0x35), and the
board never read it. Waveshare's schematic routes LCD_TE to **GPIO13**,
otherwise unused; their examples ignore it.

## Decision

- **TEON in `Co5300::init`**, V-blank only (0x35, parameter 0x00), the last
  command of the sequence.
- **Each flush starts where the scan starts** (`device::Tearing`, on
  GPIO13). Started there, the write stays behind the scan: that refresh
  shows the old frame whole and the next one the new frame whole, as long
  as the write lasts under two refreshes.
- **The edge is measured, not assumed.** At start-up the board times one
  period of TE and logs the period and the pulse. The blank is the short
  part of the period, so the scan starts on the edge that ends it. A
  period outside 10 to 30 ms is no refresh (noise on a floating line;
  GPIO13 has a pull-down): flushes then never wait.
- **Bounded, and retried when silent** (ADR-0009). Each wait lasts at most
  25 ms, then the flush goes ahead; the UI loop's budget asserts count it.
  After three misses in a row flushes stop waiting, with a warning, and
  try again every 5 s. The decisions live in `theo_drivers::scan_sync`,
  tested on the host.

## Consequences

- A flush waits up to one refresh, about 8 ms on average. That costs
  frame rate during a scroll, which is the price of no cut line.
- A flush slowed by other tasks spans many refreshes and tears anyway:
  ADR-0070 keeps it at 13 to 22 ms, in portrait and landscape alike.
- A board whose TE line is not wired runs as before, minus the 75 ms of
  three missed waits, and one 25 ms wait every 5 s.
- Only the first band of a partial redraw starts on the edge; the next
  bands follow at bus speed. The whole flush still fits in two refreshes.
- Tasks may run between the edge and the first byte (the wait yields), so
  the write can start a little after the scan. It stays behind it as long
  as the flush ends within two refreshes of the edge; ADR-0070 keeps the
  write itself from yielding.
- The `frame-stats` flush time leaves the wait out, so t-485 still
  measures the bus alone.
