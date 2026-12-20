# ink-raster

Host tool for `tools/ink-train`: runs the board's handwriting code
(`theo-ink`, with the int8 classifier) on stroke lines, so training
rasters and evaluation candidates match what the board computes. Built for
the host only; `just ink-raster` builds it in release.

## Input

One character per stdin line:
`{"strokes": [[[x, y], …], …], "mode": "abc" | "123" | "sym"}`, box-relative
coordinates (0..1, y down), unknown fields rejected, mode letters when
absent. A line is refused over 1 MB, 65 536 points (`TooLong`) or 8 strokes
(`TooManyStrokes`, which `ink-train` counts and excludes from training).
Over 512 points, each stroke is resampled uniformly (ends kept, the rest in
proportion to its length) instead of being truncated by `Strokes`.

## Commands

- `raster`: 784 bytes (28x28 `u8`) per line on stdout.
- `eval`: one JSON line `{"best": [c1, c2, c3]}` per line (`classify` then
  `select`, as `InkSession` does).

The first bad line stops the run: its number on stderr, non-zero exit.

## Contents

- `lib.rs`: `parse_line`, `raster_line`, `eval_line`, `run`, `InkRasterError`.
- `lib_tests.rs`: equality with `theo-ink` and every error.
- `main.rs`: argument handling.
