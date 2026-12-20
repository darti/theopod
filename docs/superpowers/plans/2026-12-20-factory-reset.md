# Factory reset Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** a Paramètres row that restarts the pod into a blank state.

**Architecture:** the UI raises `Pod.factory-reset`; the firmware stores a
reset request in persistent RTC fast RAM and resets. The next boot takes the
request in `Board::init` right after `esp_hal::init` (before the watchdog
cap and the SD mount), passes it to the boot mount, which formats the
catalogue region before its first open, and returns it in
`Board.factory_reset` for `settings::open`, which erases the `nvs` store.

**Tech Stack:** Slint (`ui/`), esp-hal (`src/device/`), theo-drivers (host
tested codec), theo-sim UI tests.

**Spec:** `docs/superpowers/specs/2026-12-20-factory-reset-design.md`

## Global Constraints

- Every user-facing string goes through `Tr.pick` (ADR-0061); the gate is
  `strings_ui_tree_is_fully_translated`.
- The confirmation is built only while shown (ADR-0060).
- Labels: row « Réinitialiser l'appareil » / "Reset the device"; question
  « Réinitialiser l'appareil\u{a0}? » / "Reset the device?"; body
  « Réseaux Wi-Fi, langue, émissions et épisodes seront effacés. » /
  "Wi-Fi networks, language, shows and episodes will be erased." followed
  by « L'appareil redémarre. » / "The device restarts."; button
  « Réinitialiser » / "Reset". The row is the last of Paramètres.
- No unbounded wait in the UI loop (ADR-0009). No `unwrap` on the wipe path.

## Review Focus

- BOOT on the confirmation never resets (Annuler focused, confirm touch
  only): UI test.
- Power-on, deep sleep or a watchdog reset never wipes: the request is an
  exact `[MAGIC, !MAGIC]` pair (host tests on garbage, zeros, ones, a torn
  pair, a reboot count) and requires `reset_reason() == CoreSw`.
- A reset does not loop: the request is cleared before anything is erased,
  and taken before `Board::init` can stop on the watchdog cap.
- The card is mounted once per boot (`card.take()`), so only the boot after
  the request formats, and only the card in the pod then.
- A wipe that cannot run (no card, legacy or refused layout, no PSRAM
  scratch, format error) is logged at `error`; a failed format leaves
  podcasts offline rather than reopening the old catalogue.

---

### Task 1: Formatting a used catalogue region empties it (done)

- [x] `catalogue_create_tests::reformatted_region_opens_without_shows_or_episodes`
- [x] `unfollow_tests::reformatted_region_frees_every_media_unit`

### Task 2: Reset request codec (theo-drivers)

**Files:** Create `crates/theo-drivers/src/reset_request.rs` and
`reset_request_tests.rs`; re-export from `lib.rs`.

- [x] Tests: `is_reset_request_encoded_pair_is_true`, `..._zeros_is_false`,
  `..._ones_is_false`, `..._magic_alone_is_false`,
  `..._wrong_complement_is_false`, `..._swapped_pair_is_false`,
  `..._reboot_count_is_false` (`encode_resets(1)`).
- [x] `pub const fn encode_reset_request() -> [u32; 2]` and
  `pub const fn is_reset_request(raw: [u32; 2]) -> bool` (exact match).

### Task 3: Firmware request and boot wipe

**Files:** `src/device/restart.rs`, `src/device/mod.rs`, `sd.rs`,
`sd_worker.rs`, `sd_request.rs`, `sd_mount.rs`, `settings.rs`,
`src/main.rs`, `src/pod.rs`.

- [x] `RtcCount` gains raw `load`/`store`; one more persistent
  `static mut FACTORY_RESET: [u32; 2]`.
- [x] `restart::request_factory_reset() -> !`: store the request, then
  `software_reset`.
- [x] `restart::take_factory_reset() -> bool`: request present and reset
  reason `CoreSw`; always stores `[0; 2]`. In `Board::init` right after
  `esp_hal::init`; returned as `Board.factory_reset`.
- [x] `sd::mount(device, wipe)` →
  `Command::Mount { wipe }` → `mount_owner(.., wipe)`: in the v3 +
  allocated arm, `RegionBackend::format(&mut db)` before `open_podcasts`;
  error → log, podcasts offline. Other arms log the skipped wipe.
- [x] `settings::open(flash, erase: bool)`: erase before loading; failure
  logged at `error`.
- [x] `pod.on_factory_reset(|| device::request_factory_reset())`.

### Task 4: UI and simulator

**Files:** Create `ui/screens/confirm.slint` (layout extracted from
`erase.slint`), `ui/screens/reset.slint` (`ResetCopy`, `Reset`); modify
`erase.slint`, `settings.slint`, `main.slint` (`Screen.reset`), `pod.slint`
(`callback factory-reset()`); `tools/theo-sim`: `ui_tests.rs` logs
`factory-reset`, new `ui_reset_tests.rs` (declared next to
`ui_erase_tests`), `backend.rs`, `main.rs`.

- [x] UI tests: confirm logs exactly `["factory-reset"]`; Annuler, BOOT,
  PWR, header and 30 s log nothing and return to Paramètres; the row works
  with `storage-ready` false; the existing erase tests pass unmodified.
- [x] Confirm calls `Pod.factory-reset()` then shows the welcome
  (`Screen.welcome`): every earlier navigation already assigned
  `root.screen`, so `language-chosen` alone would not move it, and the
  firmware restarts anyway.
- [x] The erase tests' ids move to the shared `Confirm::…` ids; their
  behaviour is unchanged.
- [x] Sim: `Backend::factory_reset` (test
  `backend_factory_reset_restores_initial_state`); `on_factory_reset`
  resets the backend, resyncs the models as a scenario switch does, and
  sets `language-chosen` false.

### Task 5: ADR and verification

- [x] ADR-0063 (next free number on `origin/main`, rechecked before merging):
  boot-time wipe, best effort (power loss between the `nvs` erase and the
  format leaves a partial reset), logs kept, no quiesce before the reset
  (LittleFS and redb are power-loss safe), media units freed through the
  catalogue.
- [x] `just fmt check test lint build test-catalogue-bounds frame-check`.
