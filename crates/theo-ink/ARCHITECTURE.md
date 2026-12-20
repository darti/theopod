# theo-ink

Handwriting recognition for Theo Pod: finger strokes in, characters out.
`no_std`, HAL-independent, host-tested. The firmware glue lives in
`src/device/`; the UI contract in `ui/pod.slint`.

## Modules

| Module | Role |
|---|---|
| `classes` | The 65 model classes, their sidecar names, merged members (`dot`, `tick`, `dash`) and the three modes (`abc`, `123`, `#+=`). |
| `classify` (feature `classifier`) | The int8 CNN of `model/ink.tflite`, baked by `build.rs`: `classify(&Raster) -> Scores`, or `Classification`, the same run one pooled row per `step` (t-417). |
| `int8` (feature `classifier`) | Hand-written int8 kernels (fused 3x3 convolution + 2x2 average pool, dense) with TFLite's rounding. |
| `multiplier` | TFLite's `QuantizeMultiplier`, shared by `build.rs` and the tests. |
| `strokes` | Fixed-capacity stroke buffer: box-relative points (0..1) with timestamps. |
| `raster` | Strokes to the 28x28 raster the model reads (anti-aliased discs along the arc length); shared with `tools/ink-raster`. |
| `recogniser` | Groups strokes into one character per 600 ms pause and scores it once. |
| `select` | Masks the scores to the mode and ranks three distinct candidates. |
| `position` | Size and position rules: dot, tick versus bar, comma / backquote / apostrophe, dash versus underscore. |
| `session` | `InkSession`, shared by the firmware and the simulator: controls (mode, ⇧, space, erase, ✓, candidates), the edits they emit, the ink path. |
| `record` | `encode`: one written character as `ink` text lines for the finger test set. |
| `collect` | `Schedule`: the seeded order of the 68 characters x 5 a writer is asked for. |
| `bench` | Probes and the fixed raster hash the board bench compares with the host. |

## Data flow

```
strokes -> raster (28x28 u8) -> classify -> scores (65) -> mode mask -> candidates
```

`InkSession` owns this flow and turns it into `Edit`s; the shell (firmware
or simulator) applies them to the text field and reports whether each one
fit. Controls that end a character (mode, ⇧, space, erase, ✓) type the
pending one first.

## Model

`model/ink.tflite` is produced by `tools/ink-train` (`ink_train.export`).
`model/ink.json` is its sidecar: class order, modes, provenance and probe
rasters with their TFLite scores. `build.rs` reads the flatbuffer and
bakes weights, biases and fixed-point scales into `OUT_DIR/model.rs`; it
fails the build unless the graph is the one `int8` runs (three 3x3
`same` stride-1 ReLU convolutions, each followed by a 2x2 average pool,
then a per-tensor dense layer; activations at zero point -128, symmetric
weights). `classify_tests` replays the probes through the kernels, so a
model they evaluate differently from TFLite fails here, not on the board.

## Errors and allocation

Infallible by construction: rasters and scores are fixed-size arrays, so
no error type except the collection `EncodeError`. `alloc` is used only by
`InkSession`'s path string and `encode`.
