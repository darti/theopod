# ADR-0064: Restart a deaf Wi-Fi radio

- Status: Accepted
- Date: 2026-12-20
- Related: t-453; ADR-0027 (vendored esp-radio), ADR-0009 (watchdog)

## Context

On the board, with a link dropped every 20 s to rescan often
(`just wifi-wait-watch`), one drop left the radio deaf: the reconnect
failed with `NoAccessPointFound` (RSSI -128) and every scan after it
returned no network at all, the pod's own and the neighbours' included:
16 scans in a row, one a minute, until the run was stopped. The driver's
task still woke for each scan; only reception was gone. The pod stayed
offline until rebooted.

A failed connect alone can cause it: once, at boot, the first scan heard
11 networks, the connect to the stored one was refused at once
(`NoAccessPointFound`, RSSI -128), and every scan after it heard nothing.

The watchdog reset t-453 was opened for (the main thread stalled after
`StartScan`, following the router's inactivity drop) did not reproduce in
that run; `esp_wifi_scan_start` always returned.

## Decision

- **The session counts deaf scans, offline only.** `theo-wifi`'s
  `Session` counts scans in a row that heard nothing (`ScanDone` with no
  usable network) or failed, while no network is joined; joined, the
  radio evidently hears, and a busy or timed-out scan must not cut a
  working link. At
  `DEAF_SCANS` (3) it emits `Action::RestartRadio`, then a rescan, and
  starts counting again; any scan that hears a network resets the count.
  Offline, scans run once a minute, so a deaf radio restarts within about
  three minutes.
- **The firmware reinitializes the driver.** `RestartRadio` cuts the
  running job, leaves the network, then calls
  `WifiController::reinit()`: `esp_wifi_deinit` frees the blob's state,
  then the init `WifiController::new` runs is repeated (blob init,
  supplicant, callbacks), and the boot settings are applied again
  (country, power saving, station mode with no network, which starts the
  driver, TX power). The init-only settings (RX/TX buffers, queues) keep
  their boot values; the firmware passes the same `controller_config()`
  as at boot. A scan already queued is dropped: the session's rescan
  follows.
- **A stop and start is not enough.** On the board, a deaf radio stayed
  deaf after `esp_wifi_stop` then `esp_wifi_start`, twice, and again
  after clearing the station's network before them; the first scan after
  a reinit heard 9 networks and the pod rejoined.
- **esp-radio gains `reinit()`.** Upstream can only deinit by dropping the
  controller, which the network stack borrows for the session, so the
  vendored copy (ADR-0027) adds the method; `THEO-PATCH.md` lists it, and
  it must be ported or replaced if the copy is dropped.
- **The diagnostics stay.** `wifi-wait-watch` (the blob's forever
  waits, sliced and reported past 1 s with their caller) and
  `wifi-scan-stress` (a drop every 20 s, every third one a forced
  `RestartRadio`) remain features, off by default, to chase the watchdog
  reset further.

## Consequences

- A deaf radio costs about three minutes offline instead of lasting
  until a reboot.
- Where no usable network is in range (none, or only hidden or
  enterprise ones), the radio restarts every three minutes while
  offline; each restart costs one scan's time.
- A failed reinit is only logged and leaves the driver down; its scans
  fail, failed scans count as deaf, so the next reinit comes three scans
  later. A failed stop or supplicant deinit is logged and the init still
  runs; a failed blob deinit skips the init, so the blob is never
  initialized twice. The deinit runs under the driver's state lock, as
  dropping the controller does.
- Rebooting the pod would also cure a deaf radio, but it stops playback
  and costs the UI state; the reinit costs neither.
- The deinit and init are synchronous blob calls on the core0 executor,
  shared with the UI loop, and cannot be bounded with `with_timeout`
  (ADR-0009). If the blob stalls in them, the watchdog resets the pod, as
  for any blob stall; `wifi-wait-watch` would show which wait.
- A reinit on a hearing radio (forced by `wifi-scan-stress` every third
  drop) rescans and rejoins, and left the internal heap free unchanged
  over four reinits.
- Why the radio goes deaf, and what of the blob's state the reinit
  clears that a stop and start keeps, is not known.
- The watchdog reset is not explained by this; t-453's run did not show a
  stalled scan start. If it returns, `just wifi-wait-watch` logs which
  wait of the blob stalls and from where.
