# ADR-0034: Simulate the UI on the host

- Status: Accepted; amended by ADR-0061 (language members)
- Date: 2026-12-05
- Related: t-209, ADR-0006 (rotation), ADR-0008 (BOOT long press),
  ADR-0007 (regression tests), t-223 (RUSTSEC-2026-0620)

## Context

Iterating on the UI meant flashing the board for every change. The firmware
UI (`ui/main.slint`) has no data source yet; the podcast runtime is not wired
to it.

## Decision

- **Host simulator.** `tools/theo-sim` opens `ui/main.slint` in a winit window
  with the software renderer, next to a control window (scenarios, speed,
  rotation, Wi-Fi, charging, BOOT, snapshots). `just sim` enables Slint live
  preview (reload on save, separate `target/sim-live` dir); `just sim-static`
  embeds the UI like the firmware.
- **`Pod` global as the contract.** `ui/pod.slint` is the UI <-> firmware
  interface. The backend sets every property and the UI only calls callbacks
  and never computes domain state. Ids are opaque, backend-defined ids
  (>= 0; the simulator uses its catalogue ids), -1 means none. Bounds: 50
  shows (the catalogue's subscription limit), 50 episodes of the selected
  show, in a backend-defined order (the simulator: catalogue order);
  properties change at most 4 times a second (only the simulator's 250 ms
  tick pushes, so fast input cannot exceed it). `network`,
  `battery-percent`, `charging` and `storage-ready` are sim-first: no
  firmware source exists yet.
- **Own `slint` dependency.** The workspace entry carries
  `unsafe-single-threaded` and firmware-only features. theo-sim declares its
  own with `std`, `backend-winit-x11`, `renderer-software` and
  `software-renderer-systemfonts`; `live-preview` is only enabled from the
  command line. The winit event hook comes from a direct
  `i-slint-backend-winit` dependency (pinned to slint's exact version) rather
  than `unstable-winit-030`, which implies `backend-winit` and with it the
  Wayland stack (quick-xml and ttf-parser advisories). On Linux the simulator
  therefore needs X11 or XWayland.
- **Fake backend.** It is a UX-only duplicate of the `theo-podcasts` rules
  (scenarios, download states, played marking). It is never copied back into
  the firmware, which stays the source of truth.
- Amendment (t-342, 2026-12-16): **Wi-Fi members and `TextEdit`.** The
  contract gains the `wifi-*` members (`wifi-current`, `wifi-attempt`,
  `wifi-state`, `wifi-scanning`, `wifi-failed-ssid`, `wifi-failure`,
  `wifi-attempt-id`, `wifi-networks` with `rejected`, `wifi-scan`,
  `wifi-connect`, `wifi-forget`, `wifi-cancel`; ADR-0051) and the pure `TextEdit` global (`append`, `erase`,
  `passphrase-valid`; ADR-0049), plus the keyboard's `ready` property.
  Unlike the podcast rules, the Wi-Fi rules are not duplicated: the
  simulator's fake radio and the firmware both run `theo_wifi::Session`
  and map its view with `theo_wifi::Shown`, so they push the same states.
  The firmware binds them in `src/wifi_ui.rs`.
- Amendment (t-415, 2026-12-19): **language members and `Tr`.** The
  contract gains `enum Language { fr, en }`, `language` (in-out),
  `language-chosen` (false shows the welcome screen) and
  `choose-language(Language)` (ADR-0061). Strings go through the pure
  `Tr` global (`ui/tr.slint`), and each screen exports a `<Screen>Copy`
  global of pure functions that the UI tests read in place of
  accessible labels. The simulator keeps the language in memory and can
  start in either state.

## Consequences

- The firmware compiles an unused `Pod` contract: the release ELF grew from
  64682276 to 64851244 B (+168968); the figure includes debug info, the
  flashed image grows by less.
- Live preview compiles at runtime with system fonts, while `sim-static`
  embeds like the firmware. Spike (host, 2026-12-05): window basics fine;
  Return in the device window reaches the UI; a reload keeps Rust-set globals,
  models, callbacks and window size; a syntax error keeps the previous UI and
  prints the error; accented text renders alike in both modes (no frame-dump
  comparison made).
- Struct, enum and callback signature changes reload and then the process
  exits: restart it.
- No RGB565 quantisation: colours differ slightly from the panel.
- Amendment (t-230, 2026-12-17): **`live-preview` is a theo-sim
  feature.** As a bare `--features slint/live-preview` its packages were
  missing from Cargo.lock, so every `just sim` rewrote the lockfile.
  theo-sim now declares an opt-in `live-preview = ["slint/live-preview"]`
  feature, which `just sim` enables, and Cargo.lock records its packages.
  It supersedes the 2026-12-05 plan's "never in a `Cargo.toml`" rule. It
  never goes into `default`, and `check`, `lint` and `test` never use
  `--all-features`: the normal host build stays without the live-preview
  stack.
- Amendment (t-225, 2026-12-17): **fidelity limits.** The simulator
  validates layout and state flow (what each screen shows for a `Pod`
  state, navigation, focus), not what the board draws:
  - fonts: live preview uses system fonts, so a character missing from the
    embedded faces (not in ASCII, a `.slint` literal or `Charset`) shows on
    the host and not on the board; only `just sim-static` embeds like the
    firmware;
  - text fit: elision and wrapping follow the fonts in use, so judge a
    tight fit in `sim-static`, not in live preview;
  - performance: the host renders far faster than the ESP32-S3, with no
    PSRAM bandwidth, stack or heap limit; render time and memory are
    measured on the board.
  The final UI gate stays the board: a frame dump (`just flash-dump`) or
  the panel itself.
- The tool uses `std::fs` (snapshots under `target/sim`); it is host-only.
- `just audit` fails on the existing RUSTSEC-2026-0620 (curve25519-dalek 4.1.3
  via ed25519-dalek), tracked as t-223; this ADR adds no dependency issue.
- `deny.toml` needed no change: the new dependencies' licences were already
  allowed.
- Follow-up: a shared view-model crate or `PodSource` trait once the firmware
  wires `Pod`.
