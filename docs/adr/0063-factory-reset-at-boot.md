# ADR-0063: Factory reset at the next boot

- Status: Accepted; checked on the board 2026-12-20 (main 4e69fa0)
- Date: 2026-12-20
- Related: t-445; ADR-0009 (watchdog), ADR-0015 (catalogue never reset at
  boot), ADR-0021 (provisioning), ADR-0051 (settings in flash), ADR-0060
  (rare screens built on demand)

## Context

During development the pod must go back to a blank state (no Wi-Fi
network, no language, no show, no episode) without reflashing or
re-provisioning the card. A live reset would have to stop the network
task, the playback lease, a running sync or download and every UI cache.

## Decision

- **Paramètres › Réinitialiser l'appareil** opens a confirmation built on
  demand (ADR-0060), with the shared `Confirm` layout of Supprimer tous
  les épisodes: Annuler focused, the confirm button touch only; BOOT,
  PWR, the header and 30 s cancel. It does not wait for the card.
- **The confirmation only restarts.** `Pod.factory-reset` stores a request
  in persistent RTC fast RAM, `[MAGIC, !MAGIC]`, then calls
  `software_reset`. Nothing is drained first: LittleFS and redb survive a
  cut write.
- **The next boot wipes.** `Board::init` takes the request right after
  `esp_hal::init`, before it counts watchdog starts or mounts the card.
  It counts only when the pair matches exactly and the reset reason is
  `CoreSw`, so power-on garbage, deep sleep and a watchdog reset never
  wipe; it is cleared before anything is erased, so a reset never repeats.
  Then:
  - the SD owner's boot mount formats the catalogue region
    (`RegionBackend::format`, as provisioning does) before the first open.
    This is the one exception to ADR-0015. The media units come back free
    because only the catalogue claims them. The log volume is kept;
  - `settings::open` erases the `nvs` store: networks and language go,
    and the welcome opens.
- **Best effort.** No card, a card that fails to start or to mount within
  its 2 s, a legacy or refused layout, no PSRAM scratch or a failed erase
  are logged at `error` and the boot goes on: the settings are erased, the
  catalogue may not be. The format itself is two sector writes, well
  within the mount budget. A failed
  format leaves podcasts offline instead of reopening the old catalogue.

## Consequences

- A power cut between the `nvs` erase and the format, or the other way
  round, leaves a partial reset; confirming again finishes it.
- Only the card in the pod at the next boot is formatted (the card is
  mounted once per boot).
- The simulator resets its backend to an empty library and shows the
  welcome, since it does not restart.
- A reset loses the session's logs in RAM but not the SD log volume.
