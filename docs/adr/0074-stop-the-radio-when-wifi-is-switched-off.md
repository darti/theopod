# ADR-0074: Stop the radio when Wi-Fi is switched off

- Status: Accepted; board check pending
- Date: 2026-12-24
- Related: t-493; amends ADR-0051 (Wi-Fi session and settings store);
  ADR-0064 and ADR-0072 (`reinit`)

## Context

Paramètres › Wi-Fi gets a switch that turns Wi-Fi off, to save power.
Leaving the network is not enough for that: the driver stays started and
the session keeps scanning to find a network again.

Two ways to power the radio down were possible:

- stop it live, and bring it back with `WifiController::reinit()`, already
  proven on the board against the deaf radio (ADR-0064);
- store the choice and reboot without starting the driver. Off would then
  cost no radio start at boot, but each change would cut playback.

## Decision

- **Off stops the radio live.** The shared `Session` takes
  `Request::Power(false)`, forgets the scan and the attempt, and asks for
  `Action::StopRadio`: the driver cuts the running job, leaves the network
  and calls `esp_wifi_stop` through `WifiController::stop()`, added to the
  vendored esp-radio. While off, the session ignores scans, joins, minute
  ticks and late radio events. Forgetting and saving still work.
- **On is `RestartRadio` then `StartScan`**: a full `reinit`, as for a deaf
  radio, not a bare `esp_wifi_start`, which was seen to leave a radio deaf.
- **Off beats what is queued.** `Power(false)` drops queued joins, and
  `StopRadio` drops the radio actions waiting before it. A scan already
  running (10 s at most) ends first.
- **The choice is a third record of the settings store** (`[version, on]`),
  written like the language, once the flash is free or before sleep. Both
  records cost at most one sector erase, so the sleep budget is unchanged.
  No record, or an unreadable one, reads as on; a factory reset turns
  Wi-Fi back on.
- **The toggle shows the choice, not the radio**, so it answers at once.
- **Off is not a fault**: the « Hors ligne » banner stays hidden, and the
  status bar keeps its crossed icon.
- **No entropy while off.** `RF_READY` is lowered before the stop and raised
  by a successful `reinit` or by an association; TLS only runs with the link up.
- The USB setup command that joins a network is refused while off.

## Consequences

- Playback is not interrupted and the clock is unaffected (ADR-0062);
  downloads stop until Wi-Fi is back on.
- When the pod starts with Wi-Fi off, the driver starts and is stopped at
  once: a short radio start at each boot.
- Every return to on is a `reinit`, which blocks the network core for its
  duration; one blocked for good once (t-492) and the watchdog reset the pod.
- The power saved and the stop itself are not measured on the board yet.
