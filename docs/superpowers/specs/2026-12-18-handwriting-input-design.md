# Handwriting input on an int8 CNN (t-396)

## Intent and why

Text entry on the pod today is the two-level on-screen keyboard (t-390,
ADR-0056), used for the Wi-Fi password and, later, the show search (t-343).
The user wants to write characters with a finger instead, and to **replace
every on-screen keyboard** with it: free handwriting (natural letters, not a
single-stroke alphabet like Graffiti), recognised on the board.

Several people write on the same pod and the project is open source: the
recogniser must be writer-independent, and its training data and pipeline
must be publishable.

## Goals, non-goals, anti-goals

- Goals
  - Enter every character the keyboard offers today: 26 letters in both
    cases, 10 digits and the 32 ASCII symbols
    `@#&_-+=*.,;:!?'()[]{}<>/$%^~|` `` ` `` `"\` plus space.
  - Writer-independent recognition, measured on writers never seen in
    training: in-mode top-1 ≥ 93 %, top-3 ≥ 98 %, and no class under 80 %
    top-1, on the finger test set (below).
  - Recognition on the board, `no_std`, under 10 ms from end of character
    to candidates on screen; model under 100 KB of flash.
  - Fast correction: a wrong character is fixed with one tap.
  - A reproducible, open training pipeline in the repository.
- Non-goals
  - Accented letters (WPA refuses them; search goes without, ADR-0056).
  - Cursive words or several characters per box: one character at a time.
  - On-board collection of *training* samples and per-writer adaptation
    (later, if the measured accuracy asks for it). Collection of a finger
    *test* set is in scope (below).
  - Voice input (discussed, kept out of this task).
- Anti-goals
  - A wait without bound in the UI loop (ADR-0009): recognition is a
    bounded computation run once per character.
  - Leaving the `no_std`/`no_main` model or moving to ESP-IDF/`std`.
  - A model whose output depends on rasterisation code that differs
    between training and the board.

## Constraints

- Board: ESP32-S3, 368×448 AMOLED (portrait; 448×368 landscape), CST820
  single-touch controller polled every 10 ms while touched
  (`crates/theo-drivers/src/cst820.rs`), PSRAM, internal heap 2 × 64 KB.
- Firmware is `no_std`/`no_main` on `xtensa-esp32s3-none-elf`, toolchain
  `esp`, `build-std = core, alloc`.
- `ui/pod.slint` is the UI ↔ firmware contract (ADR-0034); the simulator
  (`tools/theo-sim`) must keep working with a mouse.
- Logic stays HAL-independent with host unit tests (AGENTS.md).
- Licences of the training data: UJI Pen Characters v2 CC BY 4.0, HASYv2
  ODbL, EMNIST (NIST Special Database 19). All allow publishing a trained
  model with attribution.

## Approaches

Inference engine:

- **MicroFlow (picked by the user).** Compiles a `.tflite` int8 model into
  Rust at build time (`#[model("…")]` → `predict()`); the runtime is
  `no_std`. Supports `Conv2D`, `DepthwiseConv2D`, `AveragePool2D`,
  `FullyConnected`, `Reshape`, `ReLU`, `ReLU6`, `Softmax` (no max-pool, no
  concatenation). A spike (2026-12-18) built MicroFlow 0.1.3 with its
  `speech.tflite` example for `xtensa-esp32s3-none-elf` with the `esp`
  toolchain, and its host output matched the reference exactly. Not yet run
  on the board. Risk: a young academic crate (0.1.3).
- Hand-written int8 inference: about 200 lines, full control, but every
  operator is ours to get right. Kept as the fallback; it reads the same
  `.tflite`, so the training side does not change.
- tract: rejected, `tract-core` and `tract-linalg` need `std`.
- Moving the firmware to `std` (ESP-IDF): rejected, a rewrite of the whole
  firmware against AGENTS.md and about 55 ADRs.

Recogniser:

- **Small CNN on a 28×28 raster (picked).** Handles multi-stroke letters
  naturally and learns from both raster (EMNIST, HASYv2) and pen (UJI) data.
- `$P` point-cloud template matching: no training, but weak across writers
  (it needs each writer's own templates). Rejected for an open,
  multi-writer pod.

Training data (proposed by the user: UJI for strokes, HASYv2 for symbols
and volume; EMNIST added as a proposal):

| Source | Brings | Form |
|---|---|---|
| UJI Pen Characters v2 | all letters (incl. `t`), digits, `. , ; : ? ! ' " ( ) % - @ $ < >`; 60 writers × 2 | pen strokes |
| HASYv2 | `# & * [ ] { } / ^ ~ \| \ +`, more `< > $ % -`, some letters | 32×32 images, cropped |
| EMNIST letters + digits | volume for letters and digits (thousands per class) | 28×28 images |
| Synthesised from UJI strokes | `=` (two `-`), `_` (`-` on the baseline), `` ` `` (slanted `'`) | pen strokes |

## Design

### Writing screen

The keyboard component is replaced by a handwriting component with the
same outward interface (`text`, `secret`, `ready`, `max-length`,
`placeholder`, callbacks `key(string)`, `erase()`, `accepted()`,
`cancelled()`), so the Wi-Fi screen and the future search screen keep their
wiring, and characters keep flowing through `Pod.keyboard-key` /
`Pod.keyboard-erase` and the window-key-event bridge of ADR-0056 (cursor,
password masking, BOOT and PWR behaviour unchanged). The key grid is
deleted only once the accuracy gate passes (decided by the user, see
"Accuracy gate"). Proposed portrait layout, to refine in the plan
against `docs/design/README.md`:

```
┌──────────────────────────────┐
│ ←  Réseau « Maison »         │  header
│ [ m o t d e p a s s e |  👁 ]│  field (TextInput, cursor)
│  ( a )   ( d )   ( o )       │  3 candidates for the last character
│ ┌──────────────────────────┐ │
│ │                          │ │
│ │   writing box            │ │
│ │ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─ ─  │ │  baseline guide
│ └──────────────────────────┘ │
│ [ ⇧ ] [abc|123|#+=] [␣] [⌫] [✓]│
└──────────────────────────────┘
```

Landscape puts the writing box on the left and the controls in a column
on the right.

### Behaviour

- **Strokes.** A Slint `TouchArea` over the writing box forwards pointer
  down / move / up with box-relative coordinates to the firmware through
  new `Pod` callbacks (`ink-down`, `ink-move`, `ink-up`). The ink drawn on
  screen comes back as a `Path` command string property, so the firmware
  owns the stroke buffer and the simulator gets the same behaviour.
- **End of character.** 600 ms without a touch after the last lift (a
  constant, tuned on the board). The timer is checked by the UI loop's
  existing pass; no new wait.
- **Recognition.** The strokes are rasterised to 28×28 (below), the CNN
  runs once, and its scores are restricted to the classes of the active
  mode (the exported model outputs int8 logits: the softmax is used in
  training only, since an int8 softmax rounds every candidate under
  1/256 to the same zero). The best class is emitted with `key`; the next two are shown as
  candidates. Tapping a candidate replaces the last emitted character
  (`erase`, then `key`). Candidates disappear when the next stroke starts.
- **Modes.** `abc` (26 letters), `123` (10 digits), `#+=` (32 symbols).
  The mode removes the hardest confusions (O/0, l/1, S/5, -/_) without
  asking the model to solve them.
- **Case.** ⇧ as on the keyboard of ADR-0056: one tap capitalises the next
  letter, two taps within 400 ms lock, a tap unlocks. The model has one
  class per letter; case comes only from ⇧.
- **Space, erase, OK.** Dedicated keys: ␣ emits `" "`; ⌫ erases, and a
  500 ms hold clears the field; ✓ is `accepted`, dimmed until `ready`.
- **Idle.** The 60 s idle clear of ADR-0056 is kept.

### Position-dependent symbols

The CNN sees each character cropped to its bounding box (like EMNIST and
HASYv2), so shapes that differ only by position share one class:
`dot` = {`.`}, `tick` = {`'`, `` ` ``, `,`}, `dash` = {`-`, `_`}. A rule
after the CNN picks the member from the stroke's place in the box relative
to the baseline (and the slant for `'`/`` ` ``, the tail for `,`). The
thresholds are fitted on UJI, which records where each character was
written; the first plan step checks that UJI's coordinates carry that
position (if they do not, the thresholds come from the box geometry and are
checked on the board).

### Code layout

- `crates/theo-ink` (new, `no_std`, HAL-independent, host tests): stroke
  buffer with a fixed capacity, end-of-character timing, rasteriser
  (bounding-box crop, aspect kept, fixed stroke width, 28×28 `u8`), mode
  masks and top-3, position rule, and the MicroFlow model wrapper with the
  class table.
- `tools/ink-raster` (host binary on `theo-ink`): rasterises UJI strokes
  for training with the same code the board runs.
- `tools/ink-train` (Python, Keras/TensorFlow): downloads the datasets into
  a git-ignored cache (no dataset in the repository), synthesises `=`, `_`,
  `` ` ``, applies augmentations (rotation, scale, shear, jitter, stroke
  width), trains, exports full-int8 `.tflite`, and writes an evaluation
  report on held-out UJI writers. Its README lists the dataset licences and
  attributions.
- The `.tflite` is committed next to `theo-ink` (under 100 KB) with the
  training commit and metrics in a sidecar file.
- Firmware glue in `src/` (no ESP code needed beyond the UI pass), the
  Slint component in `ui/components/`, contract additions in
  `ui/pod.slint`, simulator binding in `tools/theo-sim`.

### Model

Input 28×28×1 int8; `Conv2D` 8@3×3 stride 1 + ReLU, `Conv2D` 16@3×3
stride 2 + ReLU, `Conv2D` 32@3×3 stride 2 + ReLU, `AveragePool2D`,
`FullyConnected` to the classes, `Softmax` (training only; dropped at export). Strided convolutions replace
max-pooling, which MicroFlow lacks. Classes: 26 letters + 10 digits + the
symbols with the position groups merged (about 64). Size and depth may grow
within the 100 KB and 10 ms budgets if the held-out accuracy asks for it.

### Verification

- Host tests in `theo-ink`: rasteriser golden images, timing, masks, the
  position rule, and the model wrapper against outputs exported by the
  training script for fixed inputs.
- `tools/ink-train` evaluation: in-mode top-1/top-3 on 10 held-out UJI
  writers, per-class confusion.
- Simulator UI tests for the component, like `ui_keyboard_tests.rs`.
- Board check: latency per character (log), stack use of the UI task
  (`stack-watch`; the activations are a few KB), and writing a 20-character
  password mixing all modes.

### Accuracy gate and finger test set (decided by the user)

- **Gate before deletion.** The handwriting component ships behind the
  same interface while the keyboard grid stays the input of the Wi-Fi
  screen. The grid is deleted, and handwriting becomes the only input, only
  when the model reaches the goals above on the finger test set: in-mode
  top-1 ≥ 93 %, top-3 ≥ 98 %, no class under 80 %. Until then, the plan
  iterates on data, augmentation and model size.
- **Finger test set.** A test mode on the board shows each character in
  turn and records the strokes (box-relative points with timestamps) to the
  SD card, through the SD owner like the other logs. Target: 2–3 writers ×
  5 repetitions of every character (about 15 minutes per writer); the
  writers are chosen by the user at collection time. The set is used only
  for evaluation, never for training, and is published with the pipeline
  if the writers agree.
- **Pipeline.** `tools/ink-train` reads the SD recordings, rasterises them
  through `tools/ink-raster`, and reports the gate metrics per class next
  to the held-out UJI metrics.

### Calls made after the builder check

- **MicroFlow on the board first.** The first plan step builds a dummy
  model of the target shape (random weights, same layers and classes) into
  the firmware and logs its latency, flash size and UI-task stack use on
  the board. Pass: under 10 ms, under 100 KB, stack within the UI task's
  margin. Fail: the hand-written int8 inference replaces MicroFlow behind
  the same `theo-ink` function (`classify(&raster) -> scores`), before any
  training work depends on it.
- **Touch-like training data.** The shared rasteriser resamples every
  stroke by arc length before drawing, so UJI's pen sampling and the
  CST820's 10 ms points give the same raster. Augmentation adds point
  jitter and drops points to mimic finger input; the stroke width matches
  the finger raster.
- **Baseline.** The guide line sits at a fixed fraction of the box height
  (proposed 75 %); the position rule's thresholds are expressed in that
  box geometry, and fitted on UJI only if its coordinates carry a usable
  position.
- **Coordinates.** `ink-*` carry box-relative logical coordinates from the
  Slint `TouchArea`, normalised to the box by `theo-ink`. Slint already
  maps touches into logical space in both orientations (ADR-0006), so the
  rasteriser never sees panel coordinates.
- **Reuse of the keyboard.** The field part of `keyboard.slint`
  (`TextInput`, eye, length line, ⇧ state, idle clear, BOOT/PWR focus
  handling) moves into the new component unchanged; only the key grid is
  replaced.
- **Python pipeline.** Pinned dependencies (lock file), fixed seed,
  dataset archives checked by SHA-256; run by hand through a `just` recipe,
  not in `just test` or CI. The committed `.tflite` and its sidecar
  (training commit, dataset hashes, per-class metrics) are the verified
  artefact; the Rust side checks the model wrapper against outputs
  exported in the sidecar.
- **End of character.** 600 ms to start, with a dedicated tuning step on
  the board using multi-stroke characters (`i`, `t`, `=`, `:`, `%`, `!`).

### ADR

A new ADR (next free number, rechecked before merging) records the
handwriting input replacing the keyboard, MicroFlow, the datasets and
their licences, and the position classes; it supersedes the grid parts of
ADR-0056.

## Left to the builder

- Exact Slint layout values and the landscape arrangement, within
  `docs/design/README.md`.
- Augmentation parameters, model width, training hyperparameters, the
  exact stroke width of the rasteriser.
- The stroke buffer capacity (points and strokes) and what happens on
  overflow (proposed: ignore further points of that character).
- Splitting the work into tasks and the order of the steps.
