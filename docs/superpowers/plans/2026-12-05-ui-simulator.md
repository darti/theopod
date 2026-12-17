# UI Simulator Implementation Plan

> Superseded on one point by the ADR-0034 amendment (t-230): `live-preview`
> is now the opt-in `theo-sim/live-preview` feature, enabled by `just sim`.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A macOS simulator (`just sim`) that runs the firmware's `ui/main.slint` at panel size, live-reloads it, and feeds it a fake podcast backend through a shared Slint contract.

**Architecture:** `tools/theo-sim` is a `std` host crate with its own `slint` dependency (winit backend, software renderer). Its library target (`backend`, `catalogue`, `boot`, `clock`, `rotation`) is pure Rust and Slint-free; its binary compiles `tools/theo-sim/ui/sim.slint`, which re-exports the firmware's `MainWindow` and adds a sim-only `ControlWindow`. The contract is a `Pod` global in `ui/pod.slint`, exported by `ui/main.slint`, so the firmware compiles it too. A `Timer` ticks the backend and mirrors it into `Pod`; `Pod` callbacks become `Intent`s applied to the backend. Keys typed in either window go through one router, and BOOT goes through `theo_drivers::LongPress`.

**Tech Stack:** Rust 2024 (stable, host), Slint `1.18` (`backend-winit`, `renderer-software`, `software-renderer-systemfonts`, `unstable-winit-030`, `live-preview` on the command line), `theo-drivers`, `png`, `snafu`, speculoos, `just`.

**Spec:** `docs/superpowers/specs/2026-12-05-ui-simulator-design.md`

## Global Constraints

- Oku task `t-209` (`oku cli -a http://127.0.0.1:50051 task <info|comment|done> --project theo-pod --id t-209`); branch `t-209-feature/ui-simulator` from `main`, in a worktree (the main checkout holds t-208 work). Read `docs/agents/host-build-and-worktrees.md` first. Move the spec and this plan into the worktree and commit them in Task 1.
- Host commands (`$HOST`): `RUSTUP_TOOLCHAIN=stable cargo <cmd> --target $(rustc +stable -vV | sed -n 's/^host: //p')`. In the sandbox prefix cargo with `RUSTC_WRAPPER= CARGO_BUILD_BUILD_DIR=$PWD/target/build-dir`. Never use `--workspace` (it would unify the sim's `slint` features with the firmware's).
- The workspace `slint` entry and the firmware's `Cargo.toml` stay unchanged. `theo-sim` declares `slint = { version = "1.18", default-features = false, features = ["compat-1-2", "std", "backend-winit", "renderer-software", "software-renderer-systemfonts", "unstable-winit-030"] }` itself (the workspace entry carries `unsafe-single-threaded`); every other dependency uses `.workspace = true`.
- `live-preview` is only ever enabled on the command line: `SLINT_LIVE_PREVIEW=1 … --features slint/live-preview`. Never in a `Cargo.toml`.
- Panel sizes: 368x448 portrait, 448x368 landscape, scale factor 1 (`SLINT_SCALE_FACTOR=1` in the recipes; the sim warns on stderr if `window().scale_factor() != 1.0`).
- Volume range `0..=100`, step 5, starting at `61` (mirrors `es8311::DEFAULT_VOLUME`; a local `const DEFAULT_VOLUME: u8 = 61` with a comment pointing to `src/device/es8311.rs`).
- BOOT long press: `2000` ms, actions on release (ADR-0008). The firmware's `LONG_PRESS_MS` lives in the bin crate (`src/input.rs`), so `boot.rs` defines `pub const LONG_PRESS_MS: u32 = 2000;` with a comment pointing to it; only the state machine (`LongPress`) is shared.
- Integer conversions: `u32`/`usize` -> Slint `int` via `i32::try_from(..).unwrap_or(i32::MAX)`, Slint `int` -> ids via `u32::try_from(..)` (negative = ignored); seek arithmetic in `i64`; time arithmetic saturating. No `as` casts.
- `just build` (firmware) must pass after the contract lands; `just audit` after the dependency change.
- Tests: side-by-side `*_tests.rs` registered with `#[cfg(test)] mod x_tests;`, speculoos `assert_that!`, names `<unit>_<scenario>_<expected_result>`. No `.unwrap()`/`.expect()` outside tests and `build.rs`; `main` returns `Result<(), slint::PlatformError>`.
- `std::fs` is used in `snapshot.rs`: acceptable in a host tool, recorded in the ADR.
- Commits: Conventional Commits with `(t-209)`, a `Review-waived: branch reviewed before merge` trailer on intermediate commits, **no** `Co-Authored-By` line. The squash commit carries `Reviewed-by: …` after `/review`.
- Never flash or monitor the board.

## Review Focus

1. Play on an episode that is not downloaded (queued, downloading, failed, unknown id) while another plays: nothing changes (Task 3 `backend_play_not_downloaded_keeps_current_playing`).
2. Return held with auto-repeat, typed into either window, or with focus lost mid-press: one press reaches the device, the long press fires once, the device never keeps a stuck press (Task 5 `boot_*` tests, Task 4 key-router manual check).
3. Fast-forward (30x) crosses thresholds in one timer tick: downloads still fail at exactly 40 %, episodes end at their duration, Wi-Fi connects at 3 s (Task 3 `backend_large_tick_equals_many_small_ticks`, `backend_fast_tick_still_fails_at_forty_percent`).
4. Seek with extreme values or to the exact end: clamped, no overflow, the end finishes the episode (Task 3 seek tests).
5. Scenario switch while playing: everything resets, including volume, selection, charging and carries (Task 3 `backend_scenario_switch_resets_everything`).

## File Map

- Create `tools/theo-sim/Cargo.toml`, `build.rs`, `ARCHITECTURE.md` (under 50 lines: modules, data flow, key routing).
- Create `tools/theo-sim/ui/sim.slint`: re-exports `MainWindow` and the contract; defines `ControlWindow`.
- Create `tools/theo-sim/src/lib.rs`: module table of contents (`backend`, `catalogue`, `boot`, `clock`, `rotation`).
- Create `tools/theo-sim/src/backend.rs` (+ `backend_tests.rs`), `catalogue.rs` (+ `catalogue_tests.rs`), `boot.rs` (+ `boot_tests.rs`), `clock.rs` (+ `clock_tests.rs`), `rotation.rs` (+ `rotation_tests.rs`).
- Create `tools/theo-sim/src/main.rs` (thin wiring), `bind.rs` (+ `bind_tests.rs`), `keys.rs`, `snapshot.rs` (+ `snapshot_tests.rs`).
- Create `ui/pod.slint`: the contract. Modify `ui/main.slint`: one export line.
- Modify `Cargo.toml` (workspace `members`, `snafu = "0.8"` in `[workspace.dependencies]`), `Cargo.lock`, `deny.toml`, `Justfile` (`sim`, `sim-static`, host lines in `check`/`lint`/`test`).
- Create `docs/adr/00NN-simulate-the-ui-on-the-host.md` (next free number after a fetch). Modify `docs/adr/README.md`, `AGENTS.md`.

---

### Task 1: Crate skeleton and live-preview spike

The gate for the whole plan. If a **gate** check in Step 6 fails, stop and report to the user: the fallback is approach B (no live preview, `cargo watch -x run`), which they must accept. Checks marked *observe* are recorded, not gating.

**Files:**
- Create: `tools/theo-sim/{Cargo.toml,build.rs,ui/sim.slint,src/lib.rs,src/main.rs}`
- Modify: `Cargo.toml`, `Cargo.lock`, `deny.toml`, `Justfile`

**Interfaces:**
- Produces: `just sim`, `just sim-static`; generated `MainWindow`, `ControlWindow` in the `theo-sim` binary; an empty `theo_sim` library.

- [ ] **Step 1: Worktree.** Create the worktree on `t-209-feature/ui-simulator`, move the spec and this plan in, run `just opencore-aacdec` (a fresh worktree lacks `target/opencore-aacdec`, which the firmware `build.rs` needs), comment "started" on t-209. Record the firmware ELF size (`ls -l target/xtensa-esp32s3-none-elf/release/theo-pod` after `just build`) and save `cargo tree --offline --target xtensa-esp32s3-none-elf -e features -i slint` to `$TMPDIR/slint-tree-before.txt`.
- [ ] **Step 2: Manifest.** `[package] name = "theo-sim"`, `version = "0.1.0"`, `publish = false`, `edition.workspace`, `rust-version.workspace`, `license.workspace` (copy the `tools/aacdec-fuzz` header). `[lib] path = "src/lib.rs"`, `[[bin]] name = "theo-sim"`. Dependencies: the own `slint` (Global Constraints), `theo-drivers`, `png`, `snafu` (all `.workspace = true`; add `snafu = "0.8"` to the workspace). Build: `slint-build.workspace = true`. Dev: `speculoos.workspace = true`. Add the crate to workspace `members`. Check that `release-plz.toml` skips `publish = false` packages; if not, add a `[[package]]` entry that disables it.
- [ ] **Step 3: Build script and windows.** `build.rs` uses the firmware's configuration: `slint_build::compile_with_config("ui/sim.slint", CompilerConfiguration::new().embed_resources(EmbedResourcesKind::EmbedForSoftwareRenderer).with_style("fluent".into()))`. `sim.slint`: `import { MainWindow } from "../../../ui/main.slint"; export { MainWindow }` plus `export component ControlWindow inherits Window { title: "Theo Pod — contrôles"; }`. `main.rs`: `BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select()?` before any window, shows both, sizes `MainWindow` to `PhysicalSize::new(368, 448)`, warns if the scale factor is not 1, runs `slint::run_event_loop()`.
- [ ] **Step 4: Recipes** (in `Justfile`; the live build gets its own target dir so switching recipes does not rebuild Slint):
  ```
  sim:
      SLINT_LIVE_PREVIEW=1 SLINT_SCALE_FACTOR=1 RUSTUP_TOOLCHAIN=stable cargo run -p theo-sim --features slint/live-preview --target {{host_target}} --target-dir target/sim-live
  sim-static:
      SLINT_SCALE_FACTOR=1 RUSTUP_TOOLCHAIN=stable cargo run -p theo-sim --target {{host_target}}
  ```
  Also add the host line `RUSTUP_TOOLCHAIN=stable cargo check -p theo-sim --target {{host_target}}` to `check`, and `-p theo-sim` to the host `clippy` line in `lint` and the host `test` line, now (so every later task is linted).
- [ ] **Step 5: Spike scaffolding (temporary, removed in Step 7).** In `sim.slint` add `export struct SpikeRow { label: string }` and `export global Spike { in property <string> label; in property <[SpikeRow]> rows; callback ping(); }`, shown in `ControlWindow` (label, row count, a ping area). `main.rs` sets `label`, a 3-row `VecModel`, and `on_ping` logging to stderr. Register `MainWindow.window().on_winit_window_event` (`slint::winit_030::WinitWindowAccessor`) logging every `KeyboardInput` and `MouseInput`.
- [ ] **Step 6: Spike checks** with `just sim` (and `just sim-static` for the first two), each recorded as an Oku comment on t-209:
  - **gate** `MainWindow` logs `size() == 368x448` on the Retina screen.
  - **gate** A fixed string with accents and punctuation (`« Épisode 12 — Ça déménage ! »`) renders in both recipes with identical glyphs and widths (screenshot both). If `target/frame.log` exists, also compare with `just frame-png`; otherwise record "frame dump not compared" and say so in the final report.
  - **gate** Editing `ui/main.slint` (Click-me text) and `sim.slint` reloads without a restart; afterwards `Spike.label`, the 3 rows and `ping` still work, and `MainWindow` is still 368x448.
  - **gate** A syntax error keeps the previous UI; fixing it reloads.
  - **gate** With the device window focused, Return is seen by the winit hook (so the key router of Task 4 can intercept it); `dispatch_event(KeyPressed/Released Return)` on the inactive `MainWindow` reaches its `FocusScope` (Click-me increments). If not, dispatching `WindowEvent::WindowActiveChanged(true)` first is acceptable.
  - *observe* Whether `.slint`-internal state (the Click-me counter) survives a reload.
  - *observe* Changing a struct field or callback signature needs a restart (expected: yes).
- [ ] **Step 7: Clean up and verify.** Remove the `Spike` global and the logging hook. Run `just build`; diff `cargo tree … -i slint` against the saved file (expected identical); `$HOST tree -p theo-sim -e features -i skia-bindings` (expected empty). Run `just audit`: add `[[licenses.exceptions]]` entries for `i-slint-backend-winit` and any other `i-slint-*` crate it reports, with the same rationale as the existing slint entries; any other failure goes to the user.
- [ ] **Step 8: Commit** `feat(sim): open the firmware UI in a host simulator (t-209)` with the spec, plan, `Cargo.lock` and `deny.toml`.

### Task 2: The contract

**Files:**
- Create: `ui/pod.slint`
- Modify: `ui/main.slint` (export line only), `tools/theo-sim/ui/sim.slint` (re-export)

**Interfaces:**
- Produces (Slint, visible in Rust as `Pod`, `Show`, `Episode`, `DownloadState`, `PlaybackState`, `NetworkState`):

```slint
export enum DownloadState { queued, downloading, downloaded, failed }
export enum PlaybackState { stopped, playing, paused }
export enum NetworkState { offline, connecting, online }

export struct Show { id: int, title: string, unplayed: int }
export struct Episode {
    id: int, show-id: int, title: string,
    duration-s: int, position-s: int, played: bool,
    download: DownloadState, download-percent: int,
}

export global Pod {
    in property <bool> storage-ready;
    in property <[Show]> shows;
    in property <int> selected-show: -1;
    in property <[Episode]> episodes;
    in property <PlaybackState> playback;
    in property <int> now-playing: -1;
    in property <string> now-playing-title;
    in property <int> position-s;
    in property <int> duration-s;
    in property <int> volume;
    in property <NetworkState> network;
    in property <int> battery-percent;
    in property <bool> charging;
    callback select-show(int);
    callback play(int);
    callback pause();
    callback resume();
    callback seek-by(int);
    callback volume-up();
    callback volume-down();
    callback mark-played(int);
}
```

- [ ] **Step 1: Write `ui/pod.slint`** as above, with a semantics header:
  - "UI <-> firmware contract (t-209). The backend sets every property; the UI only calls callbacks and never computes domain state."
  - "Ids are per-session handles (>= 0) assigned by the backend, not catalogue ids (`u64` in `theo-podcasts`); -1 means none. Every callback takes such an id."
  - "Bounds: `shows` at most 32 rows; `episodes` holds the selected show only, at most 50 rows (newest first). Properties change at most 4 times a second."
  - "`download-percent` is 0 for queued/failed, 100 for downloaded."
  - "Sim-first, no firmware source yet: `network`, `battery-percent`, `charging`, `storage-ready`."
- [ ] **Step 2: Export** from `ui/main.slint`: `export { Pod, Show, Episode, DownloadState, PlaybackState, NetworkState } from "pod.slint";`, and the same list from `sim.slint`.
- [ ] **Step 3: Verify.** `just build`, `just check`, `just lint` pass (no new warning from the unused generated code); record the new firmware ELF size next to the Task 1 value (delta goes in the ADR); `$HOST check -p theo-sim` passes and `ui.global::<Pod>()` compiles.
- [ ] **Step 4: Commit** `feat(ui): define the Pod contract shared with the simulator (t-209)`.

### Task 3: Fake backend state machine

Pure Rust in the library, no Slint types. Time is injected. This is a deliberate, UX-only stand-in for the firmware's `theo-podcasts` rules (recorded in the ADR); it is never copied back into the firmware.

**Files:**
- Create: `tools/theo-sim/src/{backend.rs,backend_tests.rs,catalogue.rs,catalogue_tests.rs}`, modify `lib.rs`

**Interfaces:**
- Produces:

```rust
pub enum Scenario { Normal, NoWifi, DownloadFailure, EmptyLibrary, LowBattery, NoCard }
impl Scenario {
    pub const ALL: [Scenario; 6];
    pub fn from_index(index: i32) -> Option<Scenario>;   // 1..=6, in ALL order
    pub fn name(self) -> &'static str;
}
pub enum Download { Queued, Downloading(u8), Downloaded, Failed }
pub enum Playback { Stopped, Playing, Paused }
pub enum Network { Offline, Connecting, Online }
pub struct Show { pub id: u32, pub title: String }
pub struct Episode { pub id: u32, pub show_id: u32, pub title: String, pub duration_s: u32,
                     pub position_s: u32, pub played: bool, pub download: Download }
pub struct Backend { /* private */ }
impl Backend {
    pub fn new(scenario: Scenario) -> Self;
    pub fn scenario(&self) -> Scenario;
    pub fn set_scenario(&mut self, scenario: Scenario);   // full reset, even to the same scenario
    pub fn tick(&mut self, elapsed: Duration);            // simulated time (already × speed)
    pub fn select_show(&mut self, id: u32);
    pub fn play(&mut self, episode: u32);
    pub fn pause(&mut self);
    pub fn resume(&mut self);
    pub fn seek_by(&mut self, seconds: i32);
    pub fn volume_up(&mut self);
    pub fn volume_down(&mut self);
    pub fn mark_played(&mut self, episode: u32);
    pub fn set_wifi(&mut self, available: bool);          // sim control: Wi-Fi drops
    pub fn set_charging(&mut self, charging: bool);       // sim control: cable
    // Read side
    pub fn storage_ready(&self) -> bool;
    pub fn shows(&self) -> &[Show];
    pub fn unplayed(&self, show: u32) -> usize;
    pub fn selected_show(&self) -> Option<u32>;
    pub fn episodes_of_selected(&self) -> Vec<&Episode>;
    pub fn episode(&self, id: u32) -> Option<&Episode>;
    pub fn playback(&self) -> Playback;
    pub fn now_playing(&self) -> Option<&Episode>;
    pub fn volume(&self) -> u8;
    pub fn network(&self) -> Network;
    pub fn battery_percent(&self) -> u8;
    pub fn charging(&self) -> bool;
}
pub fn catalogue::seed(scenario: Scenario) -> (Vec<Show>, Vec<Episode>);
```

Transition table (the tests pin every row):

| Area | Rule |
|---|---|
| Time | `tick` adds to a carry and applies whole simulated seconds one by one, so one 3 s tick equals thirty 100 ms ticks; `tick(0)` changes nothing. |
| Network | Wi-Fi available in every scenario but `NoWifi`. Available: `Connecting`, then `Online` 3 s later. `set_wifi(false)`: `Offline` at once; `set_wifi(true)`: `Connecting`, `Online` 3 s later. |
| Downloads | Only while `Online`, one at a time in catalogue order: the first `Downloading` gains 5 per second; `>= 100` becomes `Downloaded`. With none downloading, the first `Queued` becomes `Downloading(0)`. Under `DownloadFailure`, an episode reaching `>= 40` becomes `Failed` and the queue moves on. `Failed` stays `Failed` (no retry in this contract). |
| Battery | 80 % at start (`LowBattery`: 5 %). Every 60 simulated s: −1 (floor 0), or +1 while charging (cap 100). `charging` starts false. |
| Playback | `play(id)`: ignored unless `id` exists and is `Downloaded`; ignored if `id` is already playing; otherwise the current episode keeps its position, `id` starts from its saved `position_s` and becomes `Playing`. `pause` only from `Playing`; `resume` only from `Paused`. While `Playing` the position advances 1/s. Reaching `duration_s`: `played = true`, `position_s = 0`, `Stopped`, `now_playing` = none. A played episode replays from 0. |
| Seek | Ignored while `Stopped`. While `Playing`/`Paused`: new position = clamp(position + seconds, 0, duration) in `i64`; reaching `duration` finishes the episode as above. |
| Volume | ±5, clamped to `0..=100`: 61 → 66 … 96 → 100; 100 → 95; 61 → 56 … 1 → 0. |
| Mark played | `played = true`, `position_s = 0`; if it is the playing/paused episode, playback stops. Idempotent; unknown ids ignored. |
| Selection | Starts at none; unknown ids ignored; never affects playback. |
| Storage | `NoCard`: `storage_ready() == false`, no shows. `EmptyLibrary`: storage ready, no shows. |
| Reset | `set_scenario` restores everything to `new(scenario)`: volume 61, no selection, nothing playing, charging off, carries cleared, network per scenario. |
| Catalogue (`Normal`, `DownloadFailure`, `LowBattery`, `NoWifi`) | 4 shows with French titles, 3–6 episodes each, unique ids, durations 8–45 min, `position_s <= duration_s`, at least one each of downloaded / downloading / queued, exactly one partially played. |

- [ ] **Step 1: Write the failing tests.** `catalogue_tests.rs`: `catalogue_normal_respects_invariants` (every catalogue row above), `catalogue_empty_and_no_card_are_empty`, `scenario_from_index_maps_one_to_six`, `scenario_from_index_out_of_range_is_none`. `backend_tests.rs`, one test per behaviour:
  - Time: `backend_tick_zero_is_noop`, `backend_tick_accumulates_subsecond_remainders`, `backend_large_tick_equals_many_small_ticks`.
  - Network: `backend_connecting_before_three_seconds`, `backend_normal_connects_after_three_seconds`, `backend_no_wifi_stays_offline`, `backend_wifi_drop_goes_offline_and_back`.
  - Downloads: `backend_tick_online_advances_download_five_percent_per_second`, `backend_download_reaching_hundred_is_downloaded`, `backend_queued_starts_when_none_downloading`, `backend_offline_tick_keeps_downloads`, `backend_download_failure_fails_at_forty_percent`, `backend_fast_tick_still_fails_at_forty_percent`, `backend_failed_stays_failed_and_queue_moves_on`.
  - Battery: `backend_battery_unchanged_before_sixty_seconds`, `backend_battery_drains_one_percent_per_minute`, `backend_battery_floors_at_zero`, `backend_low_battery_starts_at_five`, `backend_charging_raises_battery_up_to_hundred`.
  - Playback: `backend_play_downloaded_resumes_saved_position`, `backend_play_not_downloaded_keeps_current_playing` (queued, downloading, failed and unknown id, while another plays: same `now_playing`, position, state), `backend_play_same_episode_is_noop`, `backend_play_other_keeps_previous_position`, `backend_play_played_episode_starts_at_zero`, `backend_tick_playing_advances_position`, `backend_end_of_episode_marks_played_and_stops` (asserts `played`, position 0, `Stopped`, no `now_playing`), `backend_overshooting_tick_ends_at_duration`, `backend_pause_freezes_position`, `backend_pause_and_resume_when_stopped_are_noops`.
  - Seek: `backend_seek_when_stopped_is_ignored`, `backend_seek_before_start_clamps_to_zero`, `backend_seek_to_duration_minus_one_keeps_playing`, `backend_seek_to_end_finishes_episode`, `backend_seek_extremes_do_not_overflow` (`i32::MIN`, `i32::MAX`), `backend_seek_while_paused_moves_position`.
  - Volume: `backend_volume_up_sequence_from_sixty_one`, `backend_volume_down_from_hundred_is_ninety_five`, `backend_volume_down_sequence_reaches_zero`.
  - Other: `backend_mark_played_updates_unplayed_count`, `backend_mark_played_clears_position_and_is_idempotent`, `backend_mark_played_on_playing_stops`, `backend_select_show_lists_only_its_episodes`, `backend_select_unknown_show_is_ignored`, `backend_select_show_does_not_touch_playback`, `backend_no_card_has_no_storage_and_no_shows`, `backend_empty_library_has_storage_and_no_shows`, `backend_scenario_switch_resets_everything` (compares every read-side value with `Backend::new(scenario)`, also for the same scenario).
- [ ] **Step 2: Run** `$HOST test -p theo-sim`. Expected: FAIL (types missing).
- [ ] **Step 3: Implement** `backend.rs` and `catalogue.rs` to the interfaces and table above.
- [ ] **Step 4: Run** `$HOST test -p theo-sim`. Expected: PASS.
- [ ] **Step 5: Commit** `feat(sim): fake podcast backend (t-209)`.

### Task 4: Binding, clock, control window, keys, rotation

**Files:**
- Create: `tools/theo-sim/src/{bind.rs,bind_tests.rs,clock.rs,clock_tests.rs,rotation.rs,rotation_tests.rs,keys.rs}`
- Modify: `tools/theo-sim/src/{main.rs,lib.rs}`, `tools/theo-sim/ui/sim.slint`

**Interfaces:**
- Consumes: `Backend`, `Scenario` (Task 3), `Pod` and contract types (Task 2).
- Produces:

```rust
// bind.rs (binary; `use theo_sim::backend as fake;`, never `use *`, so fake::Episode and the generated Episode stay distinct)
pub enum Intent { SelectShow(i32), Play(i32), Pause, Resume, SeekBy(i32), VolumeUp, VolumeDown, MarkPlayed(i32) }
pub fn apply(backend: &mut fake::Backend, intent: Intent);           // negative ids ignored
pub fn show_row(backend: &fake::Backend, show: &fake::Show) -> Show;
pub fn episode_row(episode: &fake::Episode) -> Episode;
pub fn download_state(download: &fake::Download) -> (DownloadState, i32);
pub fn summary(backend: &fake::Backend, speed: u32) -> String;
pub struct PodModels { shows: Rc<VecModel<Show>>, episodes: Rc<VecModel<Episode>> }
impl PodModels { pub fn install(pod: &Pod<'_>) -> Self; }            // sets the models once
pub fn push(backend: &fake::Backend, models: &PodModels, pod: &Pod<'_>);
pub fn connect(backend: Rc<RefCell<fake::Backend>>, models: Rc<PodModels>, ui: &MainWindow);
// clock.rs (lib)
pub struct Clock { /* speed 1 or 30, last instant */ }
impl Clock { pub fn new(now: Instant) -> Self; pub fn toggle_speed(&mut self); pub fn speed(&self) -> u32;
             pub fn advance(&mut self, now: Instant) -> Duration; }      // real elapsed clamped to 1 s, × speed
// rotation.rs (lib)
pub enum Orientation { Portrait, Landscape }
impl Orientation { pub fn size(self) -> (u32, u32); }                // (368, 448) / (448, 368)
pub struct Rotation { /* orientation, pointer down, pending */ }
impl Rotation { pub fn new() -> Self; pub fn orientation(&self) -> Orientation;
                pub fn request(&mut self) -> Option<Orientation>;    // None while the pointer is down
                pub fn pointer(&mut self, down: bool) -> Option<Orientation>; } // applies a pending request on release
```
`ControlWindow`: properties `scenario-name: string`, `speed: int`, `summary: string`, `device-awake: bool`; callbacks `scenario(int)`, `toggle-speed()`, `rotate()`, `volume-up()`, `volume-down()`, `wifi()`, `charge()`, `snapshot()`, `wake()`, `boot-pressed()`, `boot-released()`, `boot-focus-lost()`.

- [ ] **Step 1: Failing tests.** `clock_tests.rs`: `clock_advance_returns_real_elapsed`, `clock_advance_clamps_to_one_second`, `clock_fast_multiplies_by_thirty`. `rotation_tests.rs`: `rotation_request_flips_immediately_without_touch`, `rotation_request_during_touch_waits_for_release`, `rotation_sizes_match_panel`. `bind_tests.rs` (plain struct construction, no window): `download_state_maps_all_four_states` (queued 0, downloading p, downloaded 100, failed 0), `episode_row_maps_every_field`, `show_row_counts_unplayed`, `rows_saturate_large_ids`, `apply_maps_each_intent_to_its_backend_method` (one assertion per `Intent` variant), `apply_negative_id_is_ignored`, `summary_names_scenario_network_battery_playback`.
- [ ] **Step 2: Run** `$HOST test -p theo-sim`. Expected: FAIL.
- [ ] **Step 3: Implement** `clock.rs`, `rotation.rs` and the pure part of `bind.rs`.
- [ ] **Step 4: `push` and `connect`.** `push` writes every scalar property (Slint skips equal values) and diffs the models: `set_vec` when the length or the id sequence changes, otherwise `set_row_data` only for rows that differ (generated structs are `PartialEq`). `connect` registers each `Pod` callback as `let ui = ui.as_weak(); move |id| { { backend.borrow_mut()…apply(Intent::Play(id)) }; if let Some(ui) = ui.upgrade() { push(&backend.borrow(), &models, &ui.global::<Pod>()) } }`: the mutable borrow ends before `push`, no strong handle is captured.
- [ ] **Step 5: Timer.** In `main.rs`, a `slint::Timer` kept alive in a binding until `run_event_loop()` returns, every 250 ms (4 Hz, the contract's update cap): `backend.tick(clock.advance(Instant::now()))`, `push`, refresh `ControlWindow` (`scenario-name`, `speed`, `summary`), and `boot.poll` (Task 5).
- [ ] **Step 6: `ControlWindow` UI** (sim-only, no `std-widgets`: buttons are `Rectangle` + `TouchArea`, so they never take focus or react to Return): scenario buttons 1–6, speed, rotate, volume −/+, Wi-Fi, charge, snapshot, wake (visible when `!device-awake`), and the `summary` text. One `FocusScope` with `forward-focus` handles keys; it returns `accept` without acting on `event.repeat`, and `changed has-focus` calls `boot-focus-lost()` when focus is lost.
- [ ] **Step 7: Key router (`keys.rs`)** — the single mapping from a key to an action, used by the `ControlWindow` `FocusScope` and by a `on_winit_window_event` hook on `MainWindow`: `1`–`6` scenario (`Scenario::from_index`), `f` speed, `r` rotate, `+`/`-` volume, `w` Wi-Fi, `c` charge, `s` snapshot, Return press/release → BOOT (Task 5). On `MainWindow` the hook returns `PreventDefault` for these keys (so Return never reaches the firmware UI without `Boot`), and reports `MouseInput` press/release to `Rotation::pointer` (`Propagate`, so touch still works). It also forwards `Focused(false)` to `boot-focus-lost`.
- [ ] **Step 8: Wire every `ControlWindow` callback**: `scenario(i)` → `set_scenario`; `toggle-speed` → `Clock::toggle_speed`; `rotate` → `Rotation::request`; `volume-up/down` → `apply(Intent::VolumeUp/Down)` (the same path as `Pod`); `wifi` → `set_wifi(!online-or-connecting)`; `charge` → `set_charging(!charging)`; `snapshot`, `wake`, `boot-*` → Task 5. Each ends with `push`. A rotation result resizes `MainWindow` to `Orientation::size`.
- [ ] **Step 9: Manual check** with `just sim`: each scenario key updates the summary; Wi-Fi and charge toggle; with the device window focused, `r` and `+` still work and Return does not increment Click-me directly; rotating during a mouse press waits for the release; the landscape window is 448x368 and the Click-me layout is centred.
- [ ] **Step 10: Run** `$HOST clippy -p theo-sim --all-targets -- -D warnings`, `$HOST test -p theo-sim`. Expected: clean, PASS.
- [ ] **Step 11: Commit** `feat(sim): drive the Pod contract from the fake backend (t-209)`.

### Task 5: BOOT button and snapshot

**Files:**
- Create: `tools/theo-sim/src/{boot.rs,boot_tests.rs,snapshot.rs,snapshot_tests.rs}`
- Modify: `tools/theo-sim/src/{main.rs,lib.rs}`

**Interfaces:**
- Consumes: `theo_drivers::{LongPress, ButtonEvent}`; the key router and `ControlWindow` callbacks (Task 4).
- Produces:

```rust
pub const LONG_PRESS_MS: u32 = 2000;   // mirrors src/input.rs (ADR-0008)
pub enum BootAction { Forward(ButtonEvent), Stop }
pub struct Boot { /* LongPress + down flag */ }
impl Boot {
    pub fn new(hold_ms: u32) -> Self;
    pub fn pressed(&mut self, now_ms: u64) -> Option<BootAction>;   // ignored while down (auto-repeat)
    pub fn released(&mut self, now_ms: u64) -> Option<BootAction>;  // clears down
    pub fn poll(&mut self, now_ms: u64) -> Option<BootAction>;      // Stop once, at now >= deadline; calls held()
    pub fn reset(&mut self) -> Option<BootAction>;                  // focus lost: Released if a forwarded press is open
}
// snapshot.rs
pub fn file_name(unix_ms: u128) -> String;                          // "snapshot-<unix-ms>.png"
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, SnapshotError>;
pub fn save(window: &slint::Window, dir: &Path) -> Result<PathBuf, SnapshotError>;
pub enum SnapshotError { Capture { .. }, Encode { .. }, Write { .. } }   // Snafu, lowercase messages, backtrace
```

- [ ] **Step 1: Failing tests.** `boot_tests.rs` (only what `Boot` adds over `LongPress`): `boot_short_press_forwards_press_then_release`, `boot_repeated_press_forwards_once_and_keeps_deadline`, `boot_release_without_press_is_ignored`, `boot_poll_one_ms_before_deadline_does_nothing`, `boot_poll_at_deadline_stops`, `boot_poll_after_stop_does_not_stop_twice`, `boot_repeat_after_stop_is_ignored`, `boot_release_after_stop_is_not_forwarded`, `boot_press_after_stop_and_release_is_forwarded`, `boot_reset_while_down_forwards_release`, `boot_reset_after_stop_forwards_nothing`. `snapshot_tests.rs`: `snapshot_file_name_uses_unix_ms`, `snapshot_encode_png_keeps_dimensions` (decode the header: 368x448), `snapshot_encode_png_rejects_short_buffer`.
- [ ] **Step 2: Run** `$HOST test -p theo-sim`. Expected: FAIL.
- [ ] **Step 3: Implement** `Boot` over `LongPress::changed`/`deadline_ms`/`held`, and the pure part of `snapshot.rs`.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Wire BOOT.** The router's Return press/release and `boot-focus-lost` call `Boot` with milliseconds since start; the 250 ms timer calls `poll` (Stop granularity: 250 ms, accepted). `Forward(e)` dispatches `WindowEvent::KeyPressed`/`KeyReleased { text: Key::Return.into() }` to `MainWindow` (with the activation workaround if the spike needed it). `Stop` hides `MainWindow` and sets `device-awake = false`; `wake` shows it, re-applies `Rotation::orientation().size()` and sets `device-awake = true`. Return while asleep still goes through `Boot` (the press is forwarded to the hidden window, as the firmware does after sleep).
- [ ] **Step 6: Wire snapshots.** `snapshot()` and `s` call `save(MainWindow.window(), dir)` with `dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sim")` (`create_dir_all` first); `take_snapshot` on a hidden window maps to `Capture`. Success prints the path; an error prints it to stderr and appears in the summary for one tick. Nothing panics.
- [ ] **Step 7: Manual check** with `just sim`: Return (from either window) increments Click-me on release; holding 2 s hides the device window and wake restores it at the right size and orientation; Cmd-Tab while holding Return leaves no stuck press; `s` writes a 368x448 PNG (448x368 in landscape); `s` while asleep reports an error.
- [ ] **Step 8: Commit** `feat(sim): forward BOOT with the firmware's long press, add snapshots (t-209)`.

### Task 6: Integration, docs, ADR

**Files:**
- Create: `docs/adr/00NN-simulate-the-ui-on-the-host.md`, `tools/theo-sim/ARCHITECTURE.md`
- Modify: `AGENTS.md`, `docs/adr/README.md`

- [ ] **Step 1: Verify.** Run `just fmt`, `just check`, `just test`, `just lint`, `just build`, `just audit`. Expected: all pass. (`just frame-check` is not needed: no SD owner, podcast runtime or network change.)
- [ ] **Step 2: Manual Review Focus 5 and reload:** in `just sim`, save a syntax error in `ui/main.slint`; the previous UI stays and the summary keeps updating; fix it, the UI reloads with the backend state intact.
- [ ] **Step 3: `ARCHITECTURE.md`** (under 50 lines): library vs binary, data down / intents up, the 4 Hz push, the key router, BOOT path.
- [ ] **Step 4: ADR** (next free number after `git fetch`, `git ls-tree --name-only origin/main docs/adr/`). Context: UX iteration without flashing. Decision: host simulator with live preview; `Pod` global as the UI <-> firmware contract with its semantics (session ids, bounds, 4 Hz, sim-first properties); own `slint` dependency (why the workspace entry cannot be reused); the fake backend is a UX-only duplicate of `theo-podcasts` rules, never copied back. Consequences: the firmware compiles an unused contract (ELF size delta from Task 2); live preview compiles at runtime with system fonts while `sim-static` embeds like the firmware (spike result); struct, enum and callback signature changes need a restart; no RGB565 quantisation; `std::fs` in a host tool; the spike's observed results; follow-up: a shared view-model crate / `PodSource` trait when the firmware wires `Pod`. Add it to the ADR README index.
- [ ] **Step 5: AGENTS.md:** under Verification: "`just sim` runs the UI on the host with live reload (`just sim-static` without); `ui/pod.slint` is the UI <-> firmware contract (see ADR-00NN)."
- [ ] **Step 6: Commit** `docs(sim): record the UI simulator decision (t-209)`.
- [ ] **Step 7: `/review`, squash-merge into `main`** per the local-merge rule (squash locally, push main), recheck the ADR number before merging, close t-209 and its sub-tasks.
