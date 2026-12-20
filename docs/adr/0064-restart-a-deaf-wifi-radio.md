# ADR-0064: Restart a deaf Wi-Fi radio

- Status: Accepted; board check pending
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
- **The firmware restarts the driver.** `RestartRadio` cuts the running
  job, leaves the network, then calls `WifiController::restart()`, which
  stops and starts the driver (`esp_wifi_stop`, `esp_wifi_start`), keeping
  mode and station configuration, then sets the TX power again. Stopping
  turns the PHY off; starting powers and calibrates it again. A scan
  already queued is dropped: the session's rescan follows the restart.
- **esp-radio gains `restart()`.** Upstream only stops and starts inside
  `set_config` when the mode changes, so the vendored copy (ADR-0027)
  adds the method; `THEO-PATCH.md` lists it, and it must be ported or
  replaced if the copy is dropped.
- **The diagnostics stay.** `wifi-wait-watch` (the blob's forever waits,
  sliced and reported past 1 s with their caller) and `wifi-scan-stress`
  (a drop every 20 s) remain features, off by default, to chase the
  watchdog reset further.

## Consequences

- A deaf radio costs about three minutes offline instead of lasting
  until a reboot.
- Where no usable network is in range (none, or only hidden or
  enterprise ones), the radio restarts every three minutes while
  offline; each restart costs one scan's time.
- A failed restart is only logged; failed scans count as deaf, so the
  next restart comes three scans later.
- `esp_wifi_stop` and `esp_wifi_start` are synchronous blob calls on the
  core0 executor, shared with the UI loop, and cannot be bounded with
  `with_timeout` (ADR-0009). If the blob stalls in them, the watchdog
  resets the pod, as for any blob stall; `wifi-wait-watch` would show
  which wait.
- Not yet checked on the board: that a restart revives a deaf radio and
  that scans after it find networks.
- The watchdog reset is not explained by this; t-453's run did not show a
  stalled scan start. If it returns, `just wifi-wait-watch` logs which
  wait of the blob stalls and from where.
