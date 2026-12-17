# UI simulator design (t-209)

> Superseded on one point by the ADR-0034 amendment (t-230): `live-preview`
> is now the opt-in `theo-sim/live-preview` feature, enabled by `just sim`.

## Intent

Theo Pod is becoming a podcast player for a very bright 11-year-old. Its
UX has to be designed by trying flows, not by flashing the board after
every change. The simulator runs the firmware's own `ui/main.slint` in a
macOS window, fed by a fake backend, and reloads the `.slint` live, so a
screen or a flow can be changed and tried within seconds.

It comes first: the player screens (library, episode list, now playing,
Wi-Fi setup, volume) are designed afterwards, inside it.

## Goals

- Run `ui/main.slint` unmodified on the host, at the panel's pixel size
  (368x448 portrait, 448x368 landscape).
- Live reload: saving a `.slint` file updates the running window without
  losing the fake backend's state (position, scenario).
- A fake backend that behaves like the device over time: playback
  progress advances, downloads progress and can fail, Wi-Fi drops, the
  battery drains.
- Reproduce the device's inputs: touch (mouse), BOOT (one key, with the
  firmware's semantics), rotation, and the volume changes the firmware
  will support.
- Define the UI <-> firmware contract (Slint properties, models and
  callbacks) in one place that both the simulator and the firmware use.

## Non-goals

- Simulating the hardware (display driver, DMA flush, SD, radio, audio).
- Playing real audio or real network traffic.
- Designing the player screens: that is the next brainstorm, done in the
  simulator.
- Wiring the contract into the firmware: a later task, once the screens
  exist.

## Anti-goals

- A simulator whose look differs from the device: same `.slint`, same
  fonts, same software renderer, same sizes. If it looks right on the Mac
  and wrong on the board, the tool has failed.
- A contract the firmware cannot fulfil cheaply (unbounded models, data
  the catalogue does not hold, per-frame property churn).
- Any effect on firmware builds: no new dependency or feature reaches the
  xtensa build.

## Constraints

- `.cargo/config.toml` forces the xtensa target; host crates build with
  `RUSTUP_TOOLCHAIN=stable cargo … --target <host>` (see
  `docs/agents/host-build-and-worktrees.md`), as `frame-png` does.
- The workspace `slint` dependency is `default-features = false` with
  `renderer-software`; the simulator adds a desktop backend (winit) for
  its own package only. Firmware builds never select the simulator
  package, so features do not unify into them.
- Live preview is Slint's `live-preview` feature, enabled on the command
  line only (`--features slint/live-preview` with `SLINT_LIVE_PREVIEW=1`),
  never in a `Cargo.toml`, per Slint's docs.
- The firmware's input semantics, which the simulator must copy:
  - BOOT reaches Slint as `Key.Return`; actions fire on release; a long
    press (2 s, `LONG_PRESS_MS`) stops the pod and only sends the press
    (ADR-0008).
  - Rotation resizes the window between portrait and landscape; the
    layout must center itself in either (`ui/main.slint` header).
  - A rotation during a touch is applied once the finger lifts.

## Approaches

- **A. `slint-viewer --auto-reload` with JSON data.** No code, instant
  reload, but static: nothing reacts to Play, no fake downloads, no BOOT
  long press. Fine for layout, too weak for flows.
- **B. A Rust crate `tools/theo-sim` with a fake backend.** Behaves like
  the device and fixes the contract, but every `.slint` change needs a
  rebuild of a few seconds.
- **C. B plus Slint live preview.** B's behaviour and contract, with A's
  reload speed; costs a command-line feature, hidden behind `just sim`.

**Chosen: C** (by the user). Flows matter more than static screens for
this user (picking an episode, resuming, understanding that an episode is
not downloaded yet), and the contract C fixes is reused by the firmware.

## Design

### Shape

- `tools/theo-sim`: a host binary in the workspace, `std`, depending on
  `slint` with `backend-winit` and `renderer-software`, and on
  `slint-build` to compile `tools/theo-sim/ui/sim.slint`, which imports and
  re-exports `../../../ui/main.slint` (same `EmbedForSoftwareRenderer`
  resources and style as the firmware's `build.rs`).
- `theo-sim` declares its own `slint` dependency (same version, with
  `std`, `backend-winit`, `renderer-software`, without
  `unsafe-single-threaded`) instead of `slint.workspace = true`; the
  workspace entry, and so the firmware, stays unchanged.
- The window is forced to scale factor 1, so one window pixel is one
  panel pixel (368x448) even on a Retina screen. RGB565 quantisation is
  not simulated (accepted gap; the AMOLED's colours are checked on the
  board).
- Live preview risk: the plan starts with a spike proving that live
  preview works with `backend-winit` + `renderer-software`, keeps the
  Rust-set global models and callbacks across a reload, and loads the
  same fonts. If it fails, fall back to B with an automatic rebuild
  (`cargo watch` or similar) and say so to the user.
- `just sim`: runs it with live preview
  (`SLINT_LIVE_PREVIEW=1 cargo run -p theo-sim --features slint/live-preview`
  on the host target). `just sim-static` (or a flag) runs without live
  preview, which is also what `just check`/`lint` build.
- Added to `just check`, `lint` and `test` host package lists.

### The contract

- Lives in `.slint` files under `ui/`: exported structs (episode,
  subscription, playback state, download state, network state, battery)
  and a global (e.g. `Pod`) holding properties, models and callbacks.
  Globals are reachable from Rust in both builds and survive live reload
  better than properties scattered through components.
- Data flows down (backend -> properties/models), intents flow up
  (callbacks: play, pause, seek, select episode, volume up/down, mark
  played, …). The UI never computes domain state.
- Bounded by what the device holds: models sized by the catalogue's own
  limits; progress updated at most a few times a second.
- `ui/main.slint` imports the contract global; the firmware compiles it
  too (the generated code grows, nothing feeds it yet, the Click-me
  screen stays). "No effect on firmware builds" means no new dependency
  or feature, not an untouched `ui/`: `just build` must still pass.
- The simulator opens a second, sim-only window (`tools/theo-sim/ui/`,
  never compiled by the firmware) showing the contract's live state and
  scenario controls, so the backend can be checked before any real
  screen exists.
- Volume: a `volume` property (0..=100) plus `volume-up` /
  `volume-down` callbacks; whether those come from hardware buttons or a
  touch control is decided with the screens.
- The first version of the contract covers what exists or is planned in
  the backlog: subscriptions, episodes with download state and saved
  position, playback (playing/paused/stopped, position, duration),
  volume, Wi-Fi status, battery level. Screens may ask for more; the
  contract grows then.

### Fake backend

- Plain Rust in `tools/theo-sim`, driven by a Slint `Timer` (no threads
  touching the UI).
- Seeded with a fixed fake catalogue (a handful of shows, episodes with
  varied titles, lengths, download states, some partially played),
  readable French-language titles.
- Implements the callbacks: play advances the position in real time
  (with a speed-up key), downloads progress and complete, volume clamps
  to the firmware's 0..=100 range.
- Scenarios switchable at runtime by key: normal, no Wi-Fi, download
  failure, empty library, low battery, SD missing. Selecting a scenario
  resets the fake state.

### Inputs

- Mouse = touch.
- Return = BOOT, with the firmware's semantics: press/release forwarded
  as `Key.Return`; held 2 s = "stop": the device window is hidden (the
  panel sleeps) and the control window offers to wake it, instead of
  quitting. Return typed in either window goes through one key router
  (a winit hook on the device window) and reaches the device only through
  the long-press logic; key auto-repeat is ignored. The long press reuses `theo_drivers::LongPress` (the
  firmware's HAL-independent state machine) so the two cannot drift.
- `R` = rotate (portrait <-> landscape: window resize).
- `+` / `-` = volume buttons, calling the same callbacks the firmware
  will call.
- Number keys = scenarios; `F` = fast-forward time.
- `S` = screenshot of the window as PNG into `target/sim/`, for sharing
  mockups.

### Testing

- Unit tests (speculoos) for the fake backend's state machine: play,
  pause, seek, download progress, scenario reset, volume clamping.
- No UI snapshot tests in this task.

## Left to the builder

- Exact names and fields of the contract structs and global, within the
  scope above.
- Fake catalogue content.
- Whether `sim-static` is a separate recipe or a flag.
- Key bindings other than Return = BOOT.

## Calls made without the user

- Contract lives in `.slint` globals rather than Rust traits (shared by
  both builds, survives live reload).
- Own `slint` dependency for the sim; scale factor 1; no RGB565
  simulation.
- Live-preview spike first, fallback B + auto-rebuild.
- Sim-only debug window; Click-me screen untouched on the device.
- Long press shared through `theo_drivers::LongPress`.
- Sim in the host `check`/`lint`/`test` lists; macOS-first, no CI GUI
  requirement (it only needs to compile and run its unit tests).
- Keyboard mappings, scenario list and the screenshot key.
- The first screens are not part of this task.
