# ADR-0057: Handwriting input on an int8 CNN

- Status: Proposed; board bench pending
- Date: 2026-12-18
- Related: t-396, t-399; ADR-0009 (bounded waits), ADR-0056 (two-level
  keyboard), ADR-0034 (UI contract)
- Spec: `docs/superpowers/specs/2026-12-18-handwriting-input-design.md`

## Context

Typing a Wi-Fi password or a search on ADR-0056's grid takes two taps per
character on small keys. Writing a character with a finger in one box is
one gesture, if the board can recognise it, writer-independently, for
letters, digits and symbols.

## Decision

- **An int8 CNN run by hand-written kernels** (`theo-ink`,
  feature `classifier`): 28×28 raster, three 3×3 convolutions (8, 16, 32,
  stride 1, each followed by 2×2 average pooling down to 3×3×32), a dense
  layer to 65 classes. `build.rs` bakes the `.tflite` weights and scales
  into constants and rejects any other graph; the kernels fuse each
  convolution with its pooling and round as TFLite does. `classify_tests`
  replays the exported probes so a mismatch with TFLite fails on the host.
  MicroFlow ran the first version: correct on the board but 182 ms per
  character against a 10 ms budget (t-399), so the kernels replaced it
  behind the same `classify` (t-411).
- **Classes and modes.** 26 letters, 10 digits, 26 symbols and three
  merged classes (`dot`, `tick` for `'` `` ` `` `,`, `dash` for `-` `_`);
  the mode (`abc`, `123`, `#+=`) masks the scores; ⇧ sets the case. Size
  and position in the box split the merged classes.
- **Training data**: UJI Pen Characters v2 (CC BY 4.0), HASYv2 (ODbL),
  EMNIST (NIST SD 19), rasterised by the same Rust code as the board
  (`tools/ink-raster`). A finger test set collected on the board measures
  the gate.
- **Classification runs ahead, in slices, on core0** (t-417). The kernels
  take 112.8 ms mean (708 ms max under Wi-Fi) on the board, too long for
  one UI pass. When the finger lifts, the UI loop hands the character's
  raster to a core0 task that runs it one pooled row at a time
  (`Classification::step`, 25 steps) and yields between steps; the scores
  are ready during the 600 ms pause and the session reads them. The loop
  holds a finished character at most 400 ms for them, then scores it
  itself (bounded, ADR-0009). Core1 was rejected: it decodes audio. The
  budget becomes the longest step (< 10 ms); ESP-NN's PIE kernels remain
  the option if latency or power call for a faster whole classification.
- **Candidates are hidden while the field is masked** (passwords).
- **The grid stays until the accuracy gate passes** on the finger test
  set: in-mode top-1 ≥ 93 %, top-3 ≥ 98 %, no class under 80 %. Then
  handwriting supersedes ADR-0056's grid for every text field.

## Measurements (dummy model; refreshed with the trained one in t-410)

| What | Value | Budget |
|---|---|---|
| Flash added (`ink-bench` vs default release) | 62 KB | < 100 KB |
| Main task stack, static chain (`frame-check`) | 67.3 KB of 72.5 KB (58.4 KB without) | margin ≥ 4 KB |
| `classify` time on the board | MicroFlow (trained model): 181.6 ms mean, 182.7 ms max; kernels (t-411): 112.8 ms mean, 708.5 ms max (Wi-Fi connecting), probes and raster hash PASS; kernels sharing weight loads (t-417): 74.2 ms mean, 25 steps of about 3 ms; from 30 s after boot: 70.7 ms mean, 72.8 ms max, longest step 7.1 ms, none over 10 ms (605.7 ms while Wi-Fi connected at boot: preemption) | longest step < 10 ms (whole classification: information) |
| Probe argmax and raster hash, board vs host | 8/8 probes and hash equal (kernels, t-417) | equal |
| Ink drawing: Slint 1.19.1 with `software-renderer-path` (t-403) | +267 KB flash; main chain 62.8 KB of 72.5 KB without the classifier | main chain margin ≥ 4 KB once the classifier is in (t-409 re-measures) |
| `handwriting` image (t-409): classifier polled from the UI loop, binding on the heap | main chain 62.8 KB of 72.4 KB (as without the feature); network 69.2 KB of 72.4 KB | margin ≥ 4 KB on the UI chain |

## Consequences

- A new model is a data change: `ink_train.export` writes `ink.tflite`,
  its sidecar and `probes.bin`; the crate rebuilds from them.
- The classifier adds about 9 KB to the UI task's deepest stack chain.
- Drawing the ink needs Slint's `Path`, which only compiles without `std`
  from Slint 1.19.1 (`software-renderer-path`). That upgrade alone deepens
  the UI task's chain by 4.4 KB: with the classifier on top, the margin
  falls under 4 KB unless classification leaves the deepest chain.
  The `handwriting` image therefore queues the `ink-*` callbacks and
  classifies from the UI loop (`drain_keys`), outside any Slint callback;
  its binding lives on the heap (12 KB of `.bss` would come out of the main
  stack) and is built out of line, so its frame never sits under
  `MainWindow::new`.
- Accuracy is bound by writer style, not model size: a fourth
  convolution, more augmentation or more epochs leave UJI at 0.89–0.90,
  and box size, position or the resampled stroke path as extra inputs
  leave unseen finger writers within noise (t-403). The levers are more
  finger writers and training on the pod's own writer
  (`tools/ink-train/data/README.md`).
- The kernels run only this graph; a different architecture needs new
  kernels, and `build.rs` refuses it rather than running it wrong.
- Slint redraws the whole ink box whenever `ink-path` changes: about 47 ms
  of render and 11 ms of flush on the board, so strokes came one point per
  frame and looked polygonal (t-403). The firmware therefore paints the
  ink itself, straight into the frame after Slint drew it
  (`theo_ink::overlay`, t-430), and sends only the rows it touched:
  `ink-path` is pushed only to clear the box once a character is
  recognised (or if a rotation lost the box), and the overlay paints again
  whatever a Slint redraw of the box erased. Points now arrive about every
  11 ms. The overlay has no anti-aliasing, and it must follow Slint's
  rotation mapping, which is pinned by host tests.
