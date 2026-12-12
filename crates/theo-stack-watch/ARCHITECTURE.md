# theo-stack-watch

Stack paint geometry and high-water tracking behind the firmware's
`stack-watch` feature (t-328, t-330). `no_std`, no dependencies, no
`unsafe`: the firmware paints memory and passes a word reader, so the logic
is unit-tested on the host (`just test`); `just check` builds it for the ESP
target.

## Contents

- `span.rs`: `Span`, the whole 4-byte words `[first, top)` of a stack;
  `Span::of_stack` leaves `GUARD_SKIP` bytes above the bottom for esp-hal's
  guard word, `Span::below` cuts the part under a live frame, `Span::paint`
  fills a span with `PAINT` through a word writer.
- `high_water.rs`: `HighWater` scans up from the lowest word to the first
  written one, stopping at the previous mark so it never rises (a scan
  cannot start at the mark: a frame may leave painted gaps), and decides
  what to report: `growth` (periodic scan, only when deeper) and `step`
  (after a job, always).
  `Mark` is one scan's use, size, margin and exhaustion.

## Boundaries

- Painting, volatile reads, linker symbols, logging and the scan schedule
  stay in `src/device/stack_watch.rs`.
