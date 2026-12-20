# Handwriting Input Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Parent task:** t-396 (sub-tasks t-397 … t-411).

**Goal:** Write characters with a finger in a box and have a MicroFlow int8 CNN recognise them on the board, replacing the keyboard grid once a finger test set passes the accuracy gate.

**Architecture:** A new `no_std` crate `crates/theo-ink` owns strokes, rasterisation, end-of-character timing, mode masks, size and position rules, the MicroFlow model, an `InkSession` holding all input logic shared by firmware and simulator (including the Slint integer mappings), and the finger-record format and collection schedule. A Python pipeline in `tools/ink-train` trains the model from UJI, HASYv2 and EMNIST. The host tool `tools/ink-raster` runs the board's own Rust code (rasterise, classify, select) for training data and for the gate, so no recognition logic is ported to Python. The firmware (`src/ink_ui.rs`) and the simulator (`tools/theo-sim/src/bind_ink.rs`) are thin shells around `InkSession` that emit characters through the existing keyboard bridge (ADR-0056).

**Tech Stack:** Rust 2024 `no_std` (+ `alloc`), MicroFlow 0.1.3, nalgebra 0.32, libm, Slint, snafu, serde_json (host only), Python 3.12 via `uv` with TensorFlow/Keras, NumPy.

**Spec:** `docs/superpowers/specs/2026-12-18-handwriting-input-design.md`

## Global Constraints

- Firmware stays `no_std`/`no_main` on `xtensa-esp32s3-none-elf`; no ESP-IDF, no `std`. Board-specific probe code goes in `src/device/`.
- `theo-ink` is HAL-independent with host tests in side-by-side `*_tests.rs` using `speculoos` `assert_that!`; test names `<unit>_<scenario>_<expected>`; tests pinning a Review Focus item carry `// Regression (t-396): ...` (ADR-0007). `#![deny(missing_docs, unsafe_code)]`.
- No `unwrap`/`expect` in production code; float ordering uses `total_cmp`; time differences use `saturating_sub`; float maths uses `libm` functions explicitly (`libm::sqrtf`, `floorf`, …) so host tests and board compute identically; `f32` only; lint exceptions use `#[expect(..., reason = "...")]`.
- Time: public APIs take `now_ms: u64`. `Strokes` stores `u32` ms relative to the first `down`, converted with `u32::try_from(now.saturating_sub(first)).unwrap_or(u32::MAX)`.
- No unbounded wait or loop in the UI loop (ADR-0009): recognition is one bounded call per character; the bench does one call per UI pass; resampling is capped at `MAX_SAMPLES = 256` per stroke; `encode` rejects a `max_len` below `MIN_RECORD_LEN`.
- Budgets: recognition under 10 ms per character; model file ≤ 60 KB; `theo-ink` (model + MicroFlow + nalgebra + code) adds under 100 KB of flash in total; UI-task stack margin ≥ 4 KB.
- Gate (spec wording): on the finger gate writers, in-mode top-1 ≥ 93 %, top-3 ≥ 98 %, no class under 80 % top-1, measured on emitted characters through `ink-raster eval` (the board's code). A class with fewer than 10 gate samples is reported inconclusive, not failed. The finger set is never trained on; the last collected writer is gate-only, earlier writers may guide iteration (dev). The keyboard grid is deleted only after the gate passes.
- Classes (65, single source `tools/ink-train/ink_train/classes.py`, mirrored by `crates/theo-ink/src/classes.rs` and checked against the sidecar): `a`–`z`, `0`–`9`, the 26 symbols `@ # & + = * ; : ! ? " ( ) [ ] { } < > / $ % ^ ~ | \`, then `dot`, `tick`, `dash`.
- Modes and emitted characters (68): `Mode::Letters` (`"abc"`) = 26 letters; `Mode::Digits` (`"123"`) = 10 digits; `Mode::Symbols` (`"sym"`) = the 26 symbols plus `.` (dot), `' ` ,` (tick), `- _` (dash).
- Position rule: baseline at 75 % of the box height (`BASELINE = 0.75`). Size rule: the rasteriser normalises size away, so `select` uses the absolute bounding box (Task 5).
- End of character: 600 ms after the last lift (`END_OF_CHAR_MS`); poll fires when `now - last_up >= 600`.
- Secrets: strokes are overwritten (not only truncated) on `clear`; strokes, ink path and candidates are cleared on accept, cancel and the 60 s idle clear; candidates are hidden while the field is `secret` and not revealed (decision recorded in the ADR). Stroke-derived logging exists only under `ink-collect` and `ink-bench`; `compile_error!` forbids either with `handwriting`; neither is enabled by `just build`, `flash` or `run`.
- Datasets never enter the repository; downloads are HTTPS with TLS verification, SHA-256 pinned in the repo from the publisher's checksum or two independent downloads, checked before extraction; extraction runs under `python -I` and rejects absolute paths, `..`, symlinks, hardlinks, more than 100 000 entries or 2 GB. Licences and attributions in `tools/ink-train/README.md`.
- Commits: Conventional Commits with the sub-task id; trailer `Reviewed-by: …` or `Review-waived: …`; no `Co-Authored-By`.
- Never flash or monitor: board steps are run by the user (`just ink-bench`, `just ink-collect`, `just stack-watch`). While a board step is pending, continue with tasks that do not depend on it.
- ADR numbers: `NNNN` = next free from `git ls-tree --name-only origin/main docs/adr/` at writing time, rechecked before merging.
- `just fmt`, `check`, `test`, `lint`, `build` pass at every commit; `just ink-test` (pytest) at every commit touching `tools/ink-train`; `just audit` after adding Rust dependencies, `just ink-audit` after Python ones; `just frame-check` after touching the UI loop or the SD logging path.

## Review Focus

- A character written with a pause between strokes (`i`, `=`, `:`, `%`) splits into two: Task 5 tests a second stroke at 599 ms joins and at 600 ms starts a new character.
- A single-point stroke, identical points (zero-extent box) or a tiny mark must give a visible dot / tick, not a blob classified as a letter: Tasks 4 and 5.
- More points or strokes than the buffer holds, a long zigzag, or non-finite / out-of-box coordinates must not panic, lose the stroke's tail, or poison the raster: Task 4.
- Tapping a mode, ⇧, ⌫ or ✓ while a character is pending recognises it first, and a candidate tap never erases a character it did not emit: Task 6.
- A clock that goes backwards (`now < last_up`) must not fire recognition early or panic: Task 5.

---

### Task 1: Dummy model and Python pipeline skeleton (t-397)

**Files:**
- Create: `tools/ink-train/pyproject.toml` (`requires-python = "==3.12.*"`, runtime `tensorflow`, `numpy`; dev group `pytest`), `uv.lock`, `README.md`, `ink_train/__init__.py`, `classes.py`, `model.py`, `export.py`, `tests/test_model.py`
- Create: `crates/theo-ink/model/ink.tflite`, `crates/theo-ink/model/ink.json`
- Modify: `.gitignore` (`tools/ink-train/.cache/`, `tools/ink-train/.venv/`), `justfile` (`ink-test`: `uv run --project tools/ink-train pytest tools/ink-train/tests -q`; `ink-audit`: `uv lock --check` + `uvx pip-audit`)

**Interfaces:**
- Produces: `CLASSES: list[str]` (65); `MODES: dict[str, list[int]]` keys `"abc"`, `"123"`, `"sym"`; `EMITTED: dict[str, list[str]]` (68).
- Produces: `build_model(num_classes: int) -> keras.Model`: input 28×28×1; Conv 8@3×3 s1 `same` ReLU; Conv 16@3×3 s2 `same` ReLU (14×14); Conv 32@3×3 s2 `same` ReLU (7×7); AveragePool2D 2×2 s2 `valid` (3×3×32, keeps layout); Reshape 288; Dense; Softmax (≈ 25 k parameters).
- Produces: `export_tflite(model, representative, path, sidecar_path, probes, commit)`: full int8 with `inference_input_type = inference_output_type = tf.int8`; sidecar `{"classes", "modes", "commit", "datasets": {name: sha256}, "metrics", "probes": [{"input": [784 u8], "scores": [65 f32]}]}`; `"scores"` are the dequantised TFLite outputs; a probe is exported only if its top-3 scores are separated by ≥ 3 output LSB.
- Command `python -m ink_train.export --dummy`: seed 0; representative set = 64 seeded random rasters + the 4 probes (blank, vertical bar, horizontal bar, ring); dense bias set so each probe has a distinct argmax with top score ≥ 0.5; `commit = "dummy"`.

- [ ] **Step 1:** Write `tests/test_model.py`: `test_build_model_output_has_one_score_per_class` (`output_shape == (None, 65)`), `test_modes_cover_68_emitted_characters`, `test_export_dummy_is_under_60_kb`, `test_export_dummy_probes_have_distinct_argmax_and_margin`, `test_export_dummy_weights_are_deterministic` (two exports → identical quantised tensors).
- [ ] **Step 2:** `just ink-test`. Expected: FAIL (module missing).
- [ ] **Step 3:** Implement `classes.py`, `model.py`, `export.py`.
- [ ] **Step 4:** `just ink-test`. Expected: PASS. Run the dummy export.
- [ ] **Step 5:** Commit `feat(ink): add the training skeleton and a dummy model (t-397)`.

### Task 2: `theo-ink` crate with the MicroFlow classifier (t-398)

**Files:**
- Create: `crates/theo-ink/Cargo.toml` (deps `libm`; optional `microflow`, `microflow-macros`, `nalgebra`; `[features] classifier = ["dep:microflow", "dep:microflow-macros", "dep:nalgebra"]`, no default features; dev-deps `speculoos`, `serde_json`), `src/lib.rs`, `src/classes.rs`, `classes_tests.rs`, `src/classify.rs`, `classify_tests.rs`, `ARCHITECTURE.md`
- Modify: root `Cargo.toml` (`members` += `"crates/theo-ink"`; `[workspace.dependencies]`: `theo-ink = { path = "crates/theo-ink", default-features = false }`, `microflow = "=0.1.3"`, `microflow-macros = "=0.1.1"` (comment: microflow pins `0.1`, 0.x macro crate), `nalgebra = { version = "0.32", default-features = false, features = ["macros", "libm"] }` (comment: direct only to enable `libm` for no_std), `libm = "0.2"`, `serde_json = "1"`), `justfile` (`check`: esp `cargo check -p theo-ink --features classifier`; `lint`, `test`: `-p theo-ink --features classifier`), audit config if `proc-macro-error` (RUSTSEC-2024-0370, host-only proc macro) fails `just audit` (documented ignore)

**Interfaces:**
- Consumes: `model/ink.tflite`, `model/ink.json` (Task 1).
- Produces: `pub const RASTER: usize = 28;` `pub type Raster = [u8; RASTER * RASTER];` (0 background, 255 ink, row-major).
- Produces: `pub const CLASS_COUNT: usize = 65;` `pub type Scores = [f32; CLASS_COUNT];` `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Class` with `ALL`, `from_index(usize) -> Option<Class>`, `index(self) -> usize`, `members(self) -> &'static [&'static str]` (`Dot` → `["."]`, `Tick` → `["'", "`", ","]`, `Dash` → `["-", "_"]`, others one string).
- Produces: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Mode { Letters, Digits, Symbols }` with `classes(self) -> &'static [Class]`, `to_raw(self) -> i32` (0, 1, 2), `from_raw(i32) -> Option<Mode>`.
- Produces (feature `classifier`): `pub fn classify(raster: &Raster) -> Scores`.
- Public API of the crate (lib.rs re-exports, everything else `pub(crate)`): `Raster`, `RASTER`, `Class`, `CLASS_COUNT`, `Scores`, `Mode`, `classify`, `Point`, `Strokes`, `rasterise`, `select`, `Candidates`, `InkSession`, `Edit`, `Control`, `ShiftState`, `encode`, `EncodeError`, `Schedule`, `END_OF_CHAR_MS`.

- [ ] **Step 1:** Write `class_all_matches_sidecar_order`, `class_modes_match_sidecar_modes`, `mode_raw_round_trips`; `classify_probe_matches_sidecar_argmax_and_top3`, `classify_probe_scores_within_two_lsb` (each score within `2.0 / 256.0`), `classify_blank_probe_matches_sidecar`, `model_file_is_under_60_kb`.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement. The `#[model]` path: use the crate-relative form `"model/ink.tflite"`; if it does not resolve in both host test and Xtensa check, use `concat!(env!("CARGO_MANIFEST_DIR"), …)` if accepted, else the workspace-relative path. Input: `u8 as f32 / 255.0` in the shape the generated `predict` takes. If MicroFlow rejects the model (int8 I/O, `same` padding or pooling), record the error and do Task 3 before continuing.
- [ ] **Step 4:** `just test`, `just check`, `just lint`, `just audit`; `cargo tree -p theo-ink -d` shows no duplicate nalgebra. Expected: PASS.
- [ ] **Step 5:** Write `ARCHITECTURE.md` (< 50 lines: modules, data flow, infallible by construction so no error type except `EncodeError`, `alloc` used only by `InkSession`'s path string and `encode`). Commit `feat(ink): classify a raster with MicroFlow (t-398)`.

### Task 3: Hand-written int8 inference (conditional) (t-411)

Only if Task 2 Step 3 or Task 4 Step 3 fails; otherwise close t-411 as not needed with the reason.

**Files:**
- Create: `crates/theo-ink/build.rs` (parses the `.tflite` flatbuffer and writes weights, biases, scales and zero points as `const` arrays to `OUT_DIR`), `src/int8.rs`, `int8_tests.rs`
- Modify: `crates/theo-ink/Cargo.toml` (`classifier` uses `int8` instead of MicroFlow; build-dep `flatbuffers` or `tflite` reader), `src/classify.rs`

**Interfaces:**
- Produces: the same `classify(raster: &Raster) -> Scores`; per-layer `conv2d_int8`, `avg_pool_int8`, `dense_int8` with TFLite rounding (`MultiplyByQuantizedMultiplier`).

- [ ] **Step 1:** Tests: the Task 2 classify tests unchanged, plus `conv2d_int8_matches_reference_case` (a 3×3 hand-computed case).
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just check`, `just lint`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): run the model with hand-written int8 kernels (t-411)`.

### Task 4: Board probe (decision point) (t-399)

**Files:**
- Create: `src/device/ink_bench.rs`, `docs/adr/NNNN-handwriting-input.md` (Proposed), `docs/adr/README.md` entry
- Modify: root `Cargo.toml` (firmware dep `theo-ink = { workspace = true, features = ["classifier"], optional = true }`; `[features] ink-bench = ["dep:theo-ink"]`), `src/main.rs` (call the bench once per UI pass under `ink-bench`), `justfile` (`ink-bench` recipe mirroring `imu-calibrate`; `lint` builds `--features ink-bench`)

**Interfaces:**
- Produces: `ink_bench::step(now_ms)`: one `classify` per call over the sidecar probes, 20 reps each; also rasterises a fixed stroke set and logs its FNV-1a hash (host test pins the same hash); after the last rep logs mean/max µs, argmax per probe, raster hash; then does nothing.

- [ ] **Step 1:** Implement; `just build`, `just lint`, `just frame-check` pass; record the flash added by `theo-ink` (`xtensa-esp32s3-elf-size -A` with and without `ink-bench`).
- [ ] **Step 2:** Ask the user to run `just ink-bench` and `just stack-watch` (TTY). Pass: max < 10 ms; flash added < 100 KB; stack margin ≥ 4 KB; argmax and raster hash equal the host's. While waiting, continue with Tasks 5–12. On fail, Task 3, then repeat this step.
- [ ] **Step 3:** Write the ADR with the measured numbers (to be refreshed with the final model in Task 15): handwriting replaces the grid after the gate; MicroFlow or the fallback; datasets and licences; size/position rules; candidates hidden while masked; classify on the UI task within ADR-0009's budget; supersedes ADR-0056's grid once the gate passes.
- [ ] **Step 4:** Commit `feat(ink): measure MicroFlow on the board (t-399)`.

### Task 5: Strokes and rasteriser (t-400)

**Files:**
- Create: `crates/theo-ink/src/strokes.rs`, `strokes_tests.rs`, `raster.rs`, `raster_tests.rs`

**Interfaces:**
- Produces: `#[derive(Debug, Clone, Copy, PartialEq)] pub struct Point { pub x: f32, pub y: f32 }` (box-relative 0..1, y down).
- Produces: `#[derive(Debug, Clone)] pub struct Strokes` (fixed arrays `MAX_POINTS = 512`, `MAX_STROKES = 8`, no heap): `down(&mut self, p: Point, now_ms: u64)`, `moved(&mut self, p: Point, now_ms: u64)`, `up(&mut self)`, `clear(&mut self)` (overwrites the arrays), `is_empty`, `strokes(&self) -> impl Iterator<Item = &[Point]>`, `times(&self) -> impl Iterator<Item = &[u32]>`, `bounds(&self) -> Option<(Point, Point)>`. Non-finite points dropped; finite ones clamped to 0..=1; a point within 0.005 of the previous one in the stroke is dropped; `moved`/`up` without an active stroke, a 9th `down` and its moves, and points past `MAX_POINTS` are ignored.
- Produces: `pub fn rasterise(strokes: &Strokes) -> Raster`: resample each stroke by arc length with step `max(side / 64, len / MAX_SAMPLES, 1e-3)` (side = larger bbox side, len = stroke length) so the whole stroke is kept; scale the bbox to fit 20×20 keeping aspect (a zero-extent side is centred, not scaled), centre in 28×28; stamp each sample with an anti-aliased disc of radius `STROKE_RADIUS = 1.0` px; pixel indices computed with `libm::floorf`, clamped to `0..RASTER`, written via bounds-checked access. Empty → all zero.

- [ ] **Step 1:** Tests: `strokes_down_moved_up_records_one_stroke`; `strokes_511_512_513_points_keep_first_512`; `strokes_8_strokes_kept_9th_ignored`; `strokes_moves_after_ignored_down_are_dropped`; `strokes_out_of_box_point_is_clamped` (−0.5 → 0, 1.5 → 1); `strokes_non_finite_point_is_dropped` (NaN, ±inf); `strokes_close_points_are_decimated`; `strokes_clear_overwrites_points`; `rasterise_empty_is_blank`; `rasterise_vertical_line_is_centred` (ink only in columns 12..=15, rows 3..=24, column profile symmetric within 16); `rasterise_horizontal_line_keeps_aspect` (ink in at most 3 rows); `rasterise_single_point_draws_centred_dot` (max ≥ 200 inside rows/cols 12..=15; same for taps at (0,0) and (1,1)); `rasterise_identical_points_draw_a_dot`; `rasterise_dense_and_sparse_sampling_match` (per-pixel difference ≤ 16); `rasterise_long_zigzag_keeps_its_tail` (512 alternating points; the last segment's pixels are inked); `rasterise_fixed_strokes_hash_is_stable` (FNV-1a, used by Task 4). Tag capacity, single-point, zigzag and non-finite tests as regressions.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just lint`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): record and rasterise strokes (t-400)`.

### Task 6: Recogniser, selection, size and position rules (t-401)

**Files:**
- Create: `crates/theo-ink/src/recogniser.rs`, `recogniser_tests.rs`, `select.rs`, `select_tests.rs`, `position.rs`, `position_tests.rs`

**Interfaces:**
- Consumes: `Strokes`, `rasterise`, `Scores`, `Class`, `Mode`.
- Produces: `pub const END_OF_CHAR_MS: u64 = 600;` `pub(crate) const BASELINE: f32 = 0.75;` `DOT_SIZE = 0.06`, `SMALL_SIZE = 0.3` (max bbox side, box units).
- Produces: `pub(crate) struct Recogniser<C: Fn(&Raster) -> Scores>` (manual `Debug` skipping `C`): `new(classify: C)`, `down(p, now_ms)`, `moved(p, now_ms)`, `up(now_ms)`, `poll(&mut self, now_ms, mode) -> Option<Candidates>` (once, when a character is pending, no touch is down and `now_ms.saturating_sub(last_up) >= END_OF_CHAR_MS`; the strokes then move to `last()`), `flush(&mut self, mode) -> Option<Candidates>`, `discard(&mut self)`, `clear(&mut self)` (current and last), `current(&self) -> &Strokes`, `last(&self) -> &Strokes`, `is_pending(&self) -> bool`.
- Produces: `#[derive(Debug, Clone, PartialEq)] pub struct Candidates { pub best: [&'static str; 3] }` (best first, distinct).
- Produces: `pub fn select(scores: &Scores, mode: Mode, strokes: &Strokes) -> Candidates`: (1) in `Symbols`, if max bbox side < `DOT_SIZE` the best class is `Dot`; (2) otherwise rank the mode's classes (`total_cmp`, ties by index, NaN last); (3) in `Symbols`, a best class among `|`, `/`, `\`, `Tick` is re-decided by size: max side < `SMALL_SIZE` → `Tick`, else the bar whose slant matches (|dx| < 0.3·dy → `|`, dx > 0 going down → `\`, else `/`); (4) the best class is resolved by `resolve`; remaining slots take its other members, then the next classes resolved.
- Produces: `pub(crate) fn resolve(class: Class, strokes: &Strokes) -> &'static str`: `Dot` → `.`; `Tick` → `,` if bbox centre y > 0.6, else `` ` `` if the stroke ends right of and below its start by more than 0.1 · side each, else `'`; `Dash` → `_` if bbox centre y > `BASELINE`, else `-`; others → their single member.
- Produces: `crates/theo-ink/tests/fixtures/position_cases.json` (strokes, mode, fake best class → expected character), read by `position_tests.rs`; fixed boundary cases never retuned from data.

- [ ] **Step 1:** Tests with an injected fake classifier: `poll_at_599_ms_after_up_is_none`, `poll_at_600_ms_after_up_returns_once` (a second poll returns None), `poll_without_strokes_is_none`, `poll_while_touch_down_is_none`, `poll_clock_backwards_is_none` (regression), `second_stroke_at_599_ms_joins_character` (classifier sees one raster with both strokes; regression), `second_stroke_at_600_ms_starts_new_character`, `poll_moves_strokes_to_last`, `flush_recognises_pending_character`, `discard_drops_pending_character`; `select_best_outside_mode_is_skipped`, `select_returns_three_distinct`, `select_nan_scores_rank_last`, `select_tick_offers_siblings`, `select_tiny_mark_is_dot_in_symbols` (regression), `select_small_bar_is_tick`, `select_tall_tick_is_bar_by_slant`, `select_tiny_mark_in_letters_uses_model`; `position_cases_match_fixture` (dash on 0.75 → `-`, below → `_`, tick low → `,`, down-right → `` ` ``, upright → `'`).
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just lint`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): recognise one character per pause (t-401)`.

### Task 7: `InkSession`, Slint mappings and finger-record format (t-402)

**Files:**
- Create: `crates/theo-ink/src/session.rs`, `session_tests.rs`, `path.rs`, `path_tests.rs`, `record.rs`, `record_tests.rs`, `collect.rs`, `collect_tests.rs`, `crates/theo-ink/tests/fixtures/record.txt`
- Modify: `crates/theo-ink/ARCHITECTURE.md`

**Interfaces:**
- Consumes: `Recogniser`, `Candidates`, `Mode`, `Strokes`.
- Produces: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Edit { Key(&'static str), Upper(char), Erase, Clear, Accept, Cancel }`. The shell forwards `Key`/`Upper`/`Erase`/`Clear` to the key queue and returns whether it applied them (false when the field is full); `Accept`/`Cancel` are emitted last, after any flushed character, and the shell signals them to the component after draining the queue.
- Produces: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Control { Mode(Mode), Shift, Space, Erase, EraseHeld, Accept, Cancel, Candidate(usize), IdleClear }` with `Control::from_raw(kind: i32, arg: i32) -> Option<Control>` (kinds 0 Mode(arg), 1 Shift, 2 Space, 3 Erase, 4 EraseHeld, 5 Accept, 6 Cancel, 7 Candidate(arg), 8 IdleClear; negative or unknown → None).
- Produces: `#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum ShiftState { Off, Once, Locked }` with `to_raw(self) -> i32` (0, 1, 2).
- Produces: `pub struct InkSession<C>` (manual `Debug`): `new(classify: C)`, `set_box(width: f32, height: f32)`, `down/moved/up` (as `Recogniser`; `down` hides candidates), `control(&mut self, c: Control, now_ms: u64, out: &mut impl FnMut(Edit) -> bool)`, `poll(&mut self, now_ms: u64, out: &mut impl FnMut(Edit) -> bool) -> bool` (true when a character was recognised), `last_strokes(&self) -> &Strokes`, `candidates(&self) -> &[&'static str]`, `shift(&self) -> ShiftState`, `mode(&self) -> Mode`, `path(&self) -> &str`.
  - `control` flushes a pending character first for `Mode`, `Shift`, `Space`, `Erase`, `EraseHeld`, `Accept`; `Cancel` and `IdleClear` discard it.
  - Candidates are kept only after a recognised character whose emission `out` applied; every control except `Shift` and `Candidate` clears them; `Candidate(i)` with an unknown `i` is a no-op, otherwise emits `Erase` then the candidate with the original case (uppercase reapplied if the replaced emission was), then clears the candidates.
  - ⇧: `Once` applies to the next letter only, two taps within 400 ms lock, a tap unlocks; ignored for digits and symbols.
  - `Accept`, `Cancel`, `IdleClear` clear strokes (overwrite), path and candidates.
  - `path` is updated incrementally on `down`/`moved` in integer box pixels (`M x y L x y …`, single point as a 1 px segment), into a `String` reserved once for `MAX_POINTS` points.
- Produces: `pub fn encode(writer: u8, target: &str, strokes: &Strokes, max_len: usize, out: &mut impl FnMut(&str)) -> Result<usize, EncodeError>`: line `ink w=<writer> c=<target hex utf-8> p=<i>/<n> s=<x,y,t;x,y,t|x,y,t…>` with x, y `u16` 0..=1000 and t ms; points separated by `;`, strokes by `|`; a part that ends mid-stroke ends with `;` and the next part continues that stroke, one that ends on a stroke boundary ends with `|`; each part ≤ `max_len` bytes; `EncodeError::TooShort` if `max_len < MIN_RECORD_LEN` (= 96).
- Produces: `pub struct Schedule` in `collect.rs`: `new(writer: u8)`, `next(&mut self) -> Option<&'static str>` (each of the 68 emitted characters 5 times, Fisher-Yates with a seeded xorshift from `writer`), `progress(&self) -> (usize, usize)`.

- [ ] **Step 1:** Tests: `session_mode_tap_flushes_pending_first`, `session_shift_tap_flushes_pending_first`, `session_erase_tap_flushes_pending_first`, `session_accept_flushes_then_accepts` (edits: character, then `Accept`), `session_cancel_discards_pending`, `session_accept_clears_strokes_and_candidates`, `session_candidate_tap_erases_then_types`, `session_candidate_after_space_is_noop`, `session_candidate_after_dropped_key_is_noop`, `session_candidate_out_of_range_is_noop`, `session_candidate_keeps_uppercase`, `session_shift_once_uppercases_next_letter_only`, `session_shift_double_tap_locks`, `session_shift_ignored_for_digits`, `session_erase_held_emits_clear`, `session_down_hides_candidates`, `session_idle_clear_drops_pending`; `control_from_raw_maps_every_kind`, `control_from_raw_rejects_unknown`, `shift_state_to_raw`; `path_one_stroke_commands`, `path_single_point_is_segment`; `record_matches_fixture` (compares only; regenerates `record.txt` only with `UPDATE_FIXTURES=1`), `record_split_mid_stroke_continues_stroke`, `record_parts_respect_max_len`, `record_rejects_too_short_max_len`, `record_multibyte_target_is_hex`; `schedule_yields_each_character_five_times`, `schedule_is_seeded_by_writer`. Tag the flush and candidate tests as regressions.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just lint`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): share the handwriting session logic (t-402)`.

### Task 8: Pod contract and finger collection screen (t-403)

**Files:**
- Modify: `ui/pod.slint` (`callback ink-down(float, float)`, `ink-move(float, float)`, `ink-up()`, `ink-control(int, int)` (`Control::from_raw`), `ink-writer(int)` (+1/−1), `in property <string> ink-path`, `in property <[string]> ink-candidates`, `in property <int> ink-shift` (`ShiftState::to_raw`), `in property <int> ink-mode` (`Mode::to_raw`), `in property <int> ink-done` (incremented after the queue drained an `Accept`; `ink-cancelled` likewise), `in property <bool> handwriting` (false on the device until Task 14), `in property <string> ink-target`, `in property <string> ink-progress`, `in property <int> ink-writer-id`), `ui/main.slint` (collection screen when `ink-target != ""`), root `Cargo.toml` (`[features] ink-collect = ["dep:theo-ink"]`; `compile_error!` in `src/main.rs` if `ink-collect` or `ink-bench` is combined with `handwriting`), `justfile` (`ink-collect` recipe; `lint` builds `--features ink-collect`), `src/pod.rs`, `src/main.rs`
- Create: `ui/components/ink_box.slint` (`TouchArea` forwarding box-relative coordinates, `Path` from `ink-path`, baseline guide at 75 %), `ui/screens/ink_collect.slint` (target character, progress, writer number +/−, ink box), `src/ink_collect.rs` (owns `Schedule` and an `InkSession`; on each recognised character, `encode`s `last_strokes()` and logs each part with `log::info!(target: "ink", …)`, then advances), `tools/theo-sim/src/ui_ink_collect_tests.rs` (registered in `tools/theo-sim/src/ui_tests.rs`)

**Interfaces:**
- Consumes: `InkSession`, `encode`, `Schedule`, `Control::from_raw`.
- Produces: `InkBox` component reused by Task 13. Under `ink-collect`, the firmware boots into the collection screen (no Wi-Fi screen). Records reach `/theo.log` through the SD owner; `max_len` = the SD logger's record size. Stroke records are emitted nowhere else.

- [ ] **Step 1:** Sim tests `ink_box_forwards_asymmetric_point` (press at (0.25, 0.8) of the box → `ink-down(0.25, 0.8)`, then move and up forwarded), `ink_box_forwards_in_landscape`.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement; check the `ink` log target passes the log filter.
- [ ] **Step 4:** `just test`, `just lint`, `just build`, `just frame-check`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): collect a finger test set (t-403)`.
- [ ] **Step 6:** Ask the user to collect at least 3 writers (`just ink-collect`, which saves the serial log to a new `tools/ink-train/sessions/<start time>.log`; `/theo.log` rotates at 128 KiB and cannot hold a session); the last writer is gate-only. Continue with Tasks 9–13 meanwhile.

### Task 9: `ink-raster` host tool (t-404)

**Files:**
- Create: `tools/ink-raster/Cargo.toml` (`theo-ink = { workspace = true, features = ["classifier"] }`, `serde` derive, `serde_json`, `snafu` with `std`), `src/lib.rs`, `src/lib_tests.rs`, `src/main.rs`, `ARCHITECTURE.md`
- Modify: root `Cargo.toml` (`members` += `"tools/ink-raster"`), `justfile` (`lint`, `test`: `-p ink-raster`; recipe `ink-raster` builds it release)

**Interfaces:**
- Produces: `pub fn parse_line(line: &str, line_no: usize) -> Result<Strokes, InkRasterError>` for `{"strokes": [[[x, y], …], …], "mode": "abc"|"123"|"sym"?}` (`deny_unknown_fields`, line ≤ 1 MB, ≤ 64 strokes and ≤ 65 536 points before reduction); inputs over 8 strokes are an error (`TooManyStrokes`, counted by `ink-train` and excluded from training), inputs over `MAX_POINTS` points are resampled uniformly to `MAX_POINTS` total before `Strokes`.
- Produces: `InkRasterError` (snafu, `backtrace` in each variant): `Parse { line, source }`, `Empty { line }`, `TooLong { line }`, `TooManyStrokes { line }`, `Io { source }`.
- Produces: `main` subcommands: `raster` (stdin lines → 784 bytes per line), `eval` (stdin lines with mode → one JSON line `{"best": [c1, c2, c3]}` per input via `classify` + `select`); errors → non-zero `ExitCode` with the line number.

- [ ] **Step 1:** Tests: `parse_line_matches_strokes`, `raster_line_matches_rasterise`, `parse_line_malformed_json_is_parse_error`, `parse_line_empty_strokes_is_error`, `parse_line_too_long_is_error`, `parse_line_nine_strokes_is_error`, `parse_line_long_input_is_resampled_not_truncated`, `eval_line_matches_select`.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just lint`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ink): run the board's recognition code on the host (t-404)`.

### Task 10: Datasets, synthesis and coverage (t-405)

**Files:**
- Create: `tools/ink-train/ink_train/datasets.py`, `uji.py`, `hasy.py`, `emnist.py`, `synth.py`, `augment.py`, `coverage.py`, `tests/test_uji.py`, `test_synth.py`, `test_augment.py`, `test_datasets.py`, `test_coverage.py`, `tests/fixtures/uji_two_words.txt`, `tests/fixtures/evil.tar`, `tests/fixtures/evil.zip`
- Modify: `tools/ink-train/README.md`

**Interfaces:**
- Produces: `fetch(name) -> Path` with URL and SHA-256 pinned in `datasets.py` (UJI Pen Characters v2 — verify the UCI dataset id; HASYv2 Zenodo 259444; EMNIST — verify the licence); size cap per download; extraction per Global Constraints. Tests use local fixtures only (no network).
- Produces: `uji.load(path) -> list[Sample]`, `Sample(label, writer, strokes)`, label a class name; accented letters, `¿ ¡ ª º €` dropped; case folded; `.`→`dot`, `'`/`,`→`tick`, `-`→`dash`; UJI v2 is the primary source for ASCII symbols.
- Produces: `hasy.load(path)` (LaTeX names → classes: `\ast`→`*`, `\backslash`→`\`, `\{`→`{`, `\}`→`}`, `\#`→`#`, `\&`→`&`, `\%`→`%`, `\$`→`$`, `\sim`→`~`, `\wedge`→`^`, `|`, `/`, `[`, `]`, `<`, `>`, `+`, `=`, `(`, `)`, `!`, `?`, `;`, `:`, `@` where present, `-`→`dash`), images cropped to ink bbox and placed like `rasterise`; `emnist.load(path)` (letters and digits, transposed, re-cropped the same way). `numpy.load(..., allow_pickle=False)`.
- Produces: `synth.make(samples, rng)`: `=` from two `-` strokes, `:` and `;` from dots/ticks, `"` from two ticks, `_` (dash below baseline), `` ` `` (tick slanted).
- Produces: `augment.strokes(sample, rng)` (rotation ±12°, scale 0.8–1.2, shear ±0.2, jitter σ 0.01, point drop 0–30 %), `augment.image(raster, rng)` (affine, dilation/erosion 0–1 px).
- Produces: `coverage.report(samples) -> dict[class, dict[source, int]]`; `coverage.check(report, minimum=200)` raises on any class below the minimum.

- [ ] **Step 1:** Tests: `test_uji_parses_two_word_blocks`, `test_uji_drops_accented_letters`, `test_uji_maps_comma_to_tick`, `test_synth_equals_has_two_strokes`, `test_synth_underscore_is_below_baseline`, `test_augment_keeps_points_in_box`, `test_augment_is_seed_reproducible`, `test_fetch_rejects_bad_hash`, `test_extract_rejects_parent_paths`, `test_extract_rejects_links`, `test_coverage_fails_on_empty_class`.
- [ ] **Step 2:** `just ink-test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just ink-test`, `just ink-audit`. Expected: PASS.
- [ ] **Step 5:** Fetch the datasets; record the coverage table and the licences (UJI CC BY 4.0, HASYv2 ODbL with the reasoning that the model is not a derived database, EMNIST's verified terms) in the README, plus the note that Python dependencies are audited by `just ink-audit`, not `just audit`.
- [ ] **Step 6:** Commit `feat(ink): load and synthesise the training data (t-405)`.

### Task 11: Training, export and evaluation (t-406)

**Files:**
- Create: `tools/ink-train/ink_train/train.py`, `evaluate.py`, `finger.py`, `tests/test_evaluate.py`, `tests/test_finger.py`
- Modify: `justfile` (`ink-train`, `ink-eval` recipes), `crates/theo-ink/model/ink.tflite`, `ink.json`

**Interfaces:**
- Consumes: Tasks 1, 9, 10; `crates/theo-ink/tests/fixtures/record.txt`.
- Produces: split by writer (10 fixed UJI writers held out); seed 0; UJI rasters through `ink-raster raster`.
- Produces: `evaluate.report(results) -> dict` from `ink-raster eval` outputs (in-mode top-1, top-3, per-class top-1 with sample counts; classes under 10 samples flagged inconclusive); `python -m ink_train.evaluate --finger <log> --writers <ids>` prints PASS/FAIL/INCONCLUSIVE against the gate and fills `metrics.finger`.
- Produces: `finger.load(log_path) -> list[Sample]`: reassembles parts per the `encode` join rule; ignores other lines; rejects logs over 64 MB, records over 64 KB, `n` > 64, duplicate or missing parts, coordinates outside 0..1000.
- Allowed iteration knobs (Step 5): augmentation ranges, channel widths (8/16/32 up to 16/32/64), an extra 3×3 conv before pooling, epochs and learning rate; ops limited to those MicroFlow supports; model ≤ 60 KB.

- [ ] **Step 1:** Tests: `test_evaluate_counts_in_mode_top1_top3`, `test_evaluate_flags_inconclusive_class`, `test_split_has_no_writer_overlap`, `test_finger_parses_rust_fixture`, `test_finger_reassembles_split_stroke`, `test_finger_ignores_other_lines`, `test_finger_rejects_oversized_record`, `test_finger_rejects_duplicate_part`.
- [ ] **Step 2:** `just ink-test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just ink-test`. Expected: PASS.
- [ ] **Step 5:** `just ink-train`; iterate with the allowed knobs until held-out UJI (via `ink-raster eval`) reaches top-1 ≥ 93 % and top-3 ≥ 98 %, at most 5 iterations; past that, stop and report the numbers to the user. Export one probe per class from held-out samples (margin rule); `just test` passes; add `classify_select_smoke_on_probe_strokes` (real classifier + rasteriser + select on a held-out sample per mode).
- [ ] **Step 6:** Commit `feat(ink): train the handwriting model (t-406)` with the metrics in the message.

### Task 12: Extract `TextField` from the keyboard (t-407)

**Files:**
- Create: `ui/components/text_field.slint` (`TextInput`, eye, length line, idle clear, BOOT/PWR focus hooks, `reset()`, `masked`, exactly as in `keyboard.slint`)
- Modify: `ui/components/keyboard.slint`, `ui/components.slint` (export `TextField`)

- [ ] **Step 1:** Pure refactor, no behaviour change: `ui_keyboard_tests.rs`, `ui_keyboard_touch_tests.rs`, `ui_wifi_tests.rs`, `keys_tests.rs` pass unchanged; `just sim-static` shows the same Wi-Fi screen.
- [ ] **Step 2:** `just test`, `just lint`, `just build`. Expected: PASS.
- [ ] **Step 3:** Commit `refactor(ui): extract the text field from the keyboard (t-407)`.

### Task 13: Handwriting component and simulator binding (t-408)

**Files:**
- Create: `ui/components/handwriting.slint`, `tools/theo-sim/src/bind_ink.rs`, `tools/theo-sim/src/ui_handwriting_tests.rs` (registered in `ui_tests.rs`)
- Modify: `ui/components.slint` (export `Handwriting`), `ui/screens/wifi.slint` (shows `Handwriting` when `Pod.handwriting`, else `Keyboard`), `tools/theo-sim/Cargo.toml` (`theo-ink = { workspace = true, features = ["classifier"] }`), `tools/theo-sim/src/main.rs` (wiring; gallery page "Écriture" next to "Clavier"), `tools/theo-sim/src/keys.rs` (BOOT/PWR route to the gallery on the handwriting page too: `HANDWRITING_PAGE`), `keys_tests.rs`, `tools/theo-sim/ui/gallery.slint`, `docs/design/README.md`

**Interfaces:**
- Consumes: `InkSession`, `Control::from_raw`, `InkBox`, `TextField`, `Pod.ink-*`.
- Produces: `Handwriting` with `Keyboard`'s outward interface: `text`, `secret`, `masked`, `ready`, `max-length`, `placeholder`, `key(string)`, `erase()`, `accepted()`, `cancelled()`, `reset()`, `boot()`, `pwr()`. Portrait layout of the spec sketch; landscape: box left, controls in a right column; ⌫ hold 500 ms → `EraseHeld`; ✓ dimmed until `ready` but always sends `Accept` (the flush may make it ready); `accepted()` fires on `Pod.ink-done` change when `ready`; candidates hidden while `secret && masked`; the idle-clear timer sends `IdleClear`.
- Produces: `bind_ink.rs` (≤ 100 lines): holds an `InkSession` in a `RefCell`, maps `Pod.ink-*` to it, a 50 ms `slint::Timer` calls `poll` with an injectable clock, forwards `Edit`s to the key queue and returns whether the field took them, bumps `ink-done` after the drain.

- [ ] **Step 1:** Sim tests (controlled clock): `handwriting_stroke_then_pause_types_one_character`, `handwriting_candidate_tap_replaces_last_character`, `handwriting_candidates_hidden_while_masked`, `handwriting_shift_capitalises_next_letter`, `handwriting_shift_double_tap_locks`, `handwriting_erase_hold_clears_field`, `handwriting_accept_with_pending_character_includes_it`, `handwriting_accept_dimmed_until_ready`, `handwriting_max_length_stops_emitting`, `handwriting_landscape_box_left_of_controls`, `handwriting_boot_pwr_route_on_gallery_page`, `wifi_uses_keyboard_while_handwriting_false`, `gallery_keyboard_page_unchanged`.
- [ ] **Step 2:** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `just test`, `just lint`. Expected: PASS. `just sim-static` checked against `docs/design/README.md` in both orientations.
- [ ] **Step 5:** Update `docs/design/README.md` (handwriting component). Commit `feat(ui): add the handwriting component (t-408)`.

### Task 14: Firmware glue (t-409)

Only after Task 4 Step 2 passed.

**Files:**
- Create: `src/ink_ui.rs`
- Modify: `src/pod.rs` (hold an `InkBinding` next to `keys`, connect it in `connect`), `src/main.rs` (call `ink.poll` once per UI pass after `update_timers_and_animations`, before `drain_keys`, and before the `drain_keys` calls on the button and touch paths, respecting the `audio-bench` guards; while `ink.is_pending()`, cap the UI wait at 50 ms through the existing `with_timeout`), root `Cargo.toml` (`[features] handwriting = ["dep:theo-ink"]` sets `Pod.handwriting = true`), `justfile` (`lint` builds `--features handwriting`)

**Interfaces:**
- Produces: `pub struct InkBinding` (≤ 100 lines, `RefCell<InkSession<…>>` in a `static_cell::StaticCell` so `Strokes` is off the stack) with `connect(&'static self, pod: &Pod<'_>, keys: &keyboard_ui::Queue)`, `poll(&self, pod: &Pod<'_>, now_ms: u64)`, `is_pending(&self) -> bool`; under `ink-bench` only, a log of µs per character (no characters, no candidates).

- [ ] **Step 1:** `just build`, `just lint`, `just frame-check` pass with and without `handwriting`; `cargo build --features handwriting,ink-collect` fails with the `compile_error!`.
- [ ] **Step 2:** Commit `feat(ink): recognise handwriting on the board (t-409)`.
- [ ] **Step 3:** Ask the user to flash with `handwriting` and run `just stack-watch`, then write a 20-character password mixing all modes and `i t = : % ! . , '`; tune `END_OF_CHAR_MS` from their feedback (one change within 400–900 ms, then re-test).

### Task 15: Gate and keyboard grid removal (t-410)

**Files:**
- Delete: `ui/components/keyboard.slint`, `tools/theo-sim/src/ui_keyboard_tests.rs`, `ui_keyboard_touch_tests.rs` (field behaviour covered by Task 13)
- Modify: `ui/components.slint`, `ui/screens/wifi.slint` (internal `close-keyboard`, `keyboard-failure`, `keyboard-open` names kept), `ui/main.slint`, `ui/pod.slint` (remove `handwriting`; keep `keyboard-key`/`keyboard-erase`), root `Cargo.toml` and `justfile` (remove `handwriting`; `theo-ink` becomes a plain dependency), `src/pod.rs`, `src/main.rs`, `src/keyboard_ui.rs` and `tools/theo-sim/src/bind_keyboard.rs` (kept as the key bridge), `tools/theo-sim/src/main.rs` (lines ~261–375 button routing, ~454–466 keyboard wiring: gallery "Clavier" page removed), `tools/theo-sim/src/keys.rs` and `keys_tests.rs` (`KEYBOARD_PAGE` removed, `HANDWRITING_PAGE` kept), `tools/theo-sim/src/ui_tests.rs` (keyboard modules removed), `tools/theo-sim/src/ui_wifi_tests.rs` (`type_text`/`ok`/`keyboard()` helpers type through `Pod.keyboard-key` and tap the handwriting ✓ by element id; `gallery_wifi_pages_show_list_then_handwriting`), `tools/theo-sim/ui/gallery.slint`, `tools/theo-sim/ARCHITECTURE.md`, `crates/theo-text/ARCHITECTURE.md`, `README.md` (password entry), `docs/adr/NNNN-handwriting-input.md` (Accepted, final numbers), `docs/adr/0056-*.md`, `0049-*.md`, `0054-*.md` (superseded notes), `docs/design/README.md` (item 6)

- [ ] **Step 1:** Only if `just ink-eval` on the gate writer prints PASS. Otherwise iterate on Tasks 10–11 (at most 3 rounds), then report to the user and stop. Ruling (user, 2026-12-19): the first gate scored 63/82 %, so the dev finger writers (1, 2) are trained on (`just ink-train --finger … --finger-writers 1,2`, `FINGER_COPIES`, `FINGER_SHARE`); a round is checked by training on one dev writer and scoring the other; writer 3 is refused by training and scored once per final model.
- [ ] **Step 2:** Ask the user to re-run `just ink-bench` and `just stack-watch` with the final model; update the ADR numbers (µs, flash, stack, finger metrics).
- [ ] **Step 3:** Delete the grid; `just test`, `lint`, `build`, `frame-check` pass; recheck the ADR number against `origin/main`.
- [ ] **Step 4:** Commit `feat(ui): replace the keyboard with handwriting (t-410)`.

## Deferred

- Adaptive end of character (shorter than 600 ms once the writer's rhythm is known).
- Domain gap between HASYv2/EMNIST images and finger strokes beyond augmentation.
- Finger datasets: numeral gestures (Kaggle, CC0, digits only), MobileTouchDB (licence by agreement), HCMYO-A (CC BY 4.0, tried in t-437: no gain on w2); see `tools/ink-train/README.md`.
- Renaming `keyboard_ui.rs`/`bind_keyboard.rs` to an edit bridge.
- A touch lost without an `up` event recovers only by the next `down` or the 60 s idle clear.
