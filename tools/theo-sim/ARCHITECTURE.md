# theo-sim architecture

Host simulator of the firmware UI (ADR-0034). It opens `ui/main.slint` in a
winit window with the software renderer, plus a small control window.

## Library vs binary

- `src/lib.rs` is pure and unit-tested: `backend` (fake podcast state and
  scenarios), `catalogue`, `clock` (speed), `rotation`, `boot` (BOOT button
  state machine), `snapshot` (PNG).
- `src/main.rs` is the glue: windows, timers, winit events. `bind.rs` maps
  the backend onto the `Pod` global; `keys.rs` maps keys to actions.

## Data flow

- Data goes down: the backend owns the state; every 250 ms (4 Hz, the
  contract's update cap) `Sim::tick` advances the clock, ticks the backend and
  pushes properties and models into `Pod` (`bind::push`). The tick is the
  only pusher, which is what enforces the 4 Hz cap.
- Intents go up: `Pod` callbacks (`play`, `seek-by`, ...) call
  `bind::apply`, and simulator actions mutate state, without pushing; the
  next tick shows the result. The UI never computes domain state.

## Key router

Winit events of the device window go through `Sim::device_event`. Mapped keys
(scenarios, speed, rotate, volume, Wi-Fi, charging, snapshot, BOOT) become
`Action`s and are consumed; unmapped keys propagate to the UI. Return never
reaches the UI directly.

## BOOT path

The BOOT key (Return, or the control window's BOOT button) feeds
`boot::Boot`. It forwards every press at once; a press held for
`LONG_PRESS_MS` yields `Stop` instead of a click, and its release is not
forwarded. Forwarded events reach the device window as the firmware's Return
key. `Stop` pauses playback, freezes the backend (the clock keeps running, so
there is no position jump) and hides the device window (deep sleep). While
asleep, a BOOT press wakes the device (window shown, backend ticking, playback
still paused) and its release is swallowed; the Wake button does the same.
Losing focus resets the state machine, since the key-up would never arrive;
it also releases the pointer, so a deferred rotation still applies. The long
press is polled on the 250 ms tick, so `Stop` comes up to 250 ms late.
While asleep only BOOT, the Wake button, snapshots and closing the window act
(`keys::allowed_while_asleep`).

## Keys

`1`-`6` scenario, `f` speed x1/x30, `r` rotate, `+`/`=` and `-` volume, `w`
Wi-Fi, `c` charging cable, `s` PNG snapshot (`target/sim/`), `Return` BOOT.
Letters match in either case. The control window shows the same legend. A
snapshot error (full `snafu::Report` chain) goes to stderr and stays in the
summary until the next action. Same-millisecond snapshots get a `-<n>` suffix
instead of overwriting.

Snapshots use `std::fs`: this is a host tool only, never copy that code into
the firmware.
