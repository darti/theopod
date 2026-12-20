# Factory reset from Paramètres (t-445)

## Intent

A development tool: bring the pod back to a blank state (no show, no
episode, no Wi-Fi network, no language) from the menu, without
reflashing or re-provisioning the card (`just sd-provision-v3`).

- Goals: one row in Paramètres, a confirmation, then a restart into the
  first-boot state (« Bonjour · Hello », empty Library).
- Non-goals: erasing the SD log volume (kept for debugging), alarms (not
  persisted), IMU calibration (a constant), a live reset without restart.
- Anti-goals: a reset that a stray BOOT press triggers; a reset that
  repeats at every boot; erasing a card other than the one in the pod at
  the reset.

## Approaches

1. **RTC flag + restart (chosen).** The confirmation sets a flag in
   persistent RTC fast RAM and calls `software_reset`. The next boot
   takes (reads and clears) the flag first, then erases the `nvs` store
   and formats the catalogue region before its first open. Nothing races
   a download, playback or sync; little new code.
2. Live reset: a `FactoryReset` runtime command dropping the runtime,
   formatting, reopening, plus a live `nvs` erase. Needs the network
   task, the playback lease and the UI caches coordinated, and a restart
   is still the simplest way to a clean UI. Rejected.
3. A `just` recipe only. Not what was asked (a menu entry). Rejected.

## Design

- **UI.** Paramètres gains a last row « Réinitialiser l'appareil » /
  "Reset the device". It opens a confirmation built on demand
  (ADR-0060), with the same behaviour as Supprimer tous les épisodes:
  Annuler focused (BOOT, PWR, header and 30 s cancel), the confirm button
  touch only. It does not wait for the SD card. The shared layout is
  extracted from `erase.slint` into one confirmation component.
- **Contract.** `Pod` gains `callback factory-reset()`. The simulator
  records it; the firmware calls `restart::request_factory_reset()`.
- **Flag.** A `static mut [u32; 2]` in RTC fast RAM (`persistent`) like
  the reboot counters: a magic value with its complement, so power-on
  garbage and deep sleep read as "no reset"; only a `CoreSw` reset counts.
  Taken once in `Board::init` right after `esp_hal::init`, before the
  watchdog cap and the card mount.
- **Flash.** `settings::open` erases the whole store when asked
  (`theo_wifi::Store::erase`): networks and language go, the welcome
  screen opens.
- **SD.** The storage owner's first mount of the boot formats the
  database region (`RegionBackend::format`, as `provision_v3` does)
  before opening the catalogue; the next open creates the tables, and the
  media units are free since only the catalogue claims them. The log
  volume is untouched. No card, or a non-v3 card: nothing is erased
  (logged). A later mount in the same boot never formats.
- **Failures.** A failed erase or format is logged; the boot goes on and
  a failed format leaves podcasts offline. The flag is already cleared,
  so a reset never loops.

## Left to the builder

Names, file placement within `src/device/`, the exact log lines, and the
ADR text.
