# theo-sim architecture

Host simulator of the firmware UI (ADR-0034). It opens `ui/main.slint` in a
winit window with the software renderer, plus a control window and the
design-system gallery (ADR-0037).

## Library vs binary

- `src/lib.rs` is pure and unit-tested: `backend` (fake podcast state;
  `backend_alarm` rings, `backend_periods` years and months, t-286), `alarm`
  (`theo-alarm` clock and Wake playlist, t-232), `catalogue`, `clock`,
  `rotation`, `boot` (BOOT state machine), `snapshot` (PNG).
- The binary is the Slint glue: `main.rs` (windows, timers, winit events),
  `bind.rs`/`bind_alarm.rs` (backend onto the `Pod` global),
  `bind_keyboard.rs` (the gallery keyboard's text, edited with `theo-text`
  like the firmware will, ADR-0049), `keys.rs` (keys to actions), `zoom.rs`
  (window sizes, pure and tested).

## Fidelity

The simulator checks layout and state flow, not what the board draws
(ADR-0034, t-225). Live preview renders with system fonts: glyph coverage
and tight text fits are judged in `just sim-static`, which embeds fonts like
the firmware. Render time, memory and RGB565 colours are not simulated; the
board (`just flash-dump` or the panel) stays the final UI gate.

## Data flow

Every 250 ms (4 Hz, the contract's cap) `Sim::tick` advances the clock,
ticks the backend and pushes into `Pod`; it is the only pusher. `Pod`
callbacks and simulator actions mutate state without pushing; the next tick
shows the result. The UI never computes domain state.

## Windows

The tick also calls `fit_windows`: the device and the gallery keep the board
size of the current orientation, the control window its zoom (`control_fit`,
from the native scale factor). It undoes live-reload and manual resizes. `g` (or
*Galerie*) shows or hides the gallery; closing it only hides it. Its page 4
(« Clavier », t-341) shows the on-screen keyboard: while it is shown, BOOT
(on release) and PWR go to it (`keys::button_target`), not to the device,
unless the device sleeps (BOOT then wakes it). A BOOT release goes where
its press went (`keys::BootRouter`).

## Alarm

A simulated clock (`Backend::now`, from Monday 2026-12-07 16:00) asks
`theo_alarm::AlarmClock` each second whether a ring is due and plays it.

## Keys and BOOT

Mapped keys become `Action`s and are consumed; others reach the UI. Return
never does: it feeds `boot::Boot`, which forwards presses as the firmware's
Return key, and turns a press held `LONG_PRESS_MS` into `Stop` (deep sleep:
device window hidden, backend frozen except the clock and the alarm). Asleep,
only `keys::allowed_while_asleep` actions run; BOOT, Wake or a ring wake it.
Losing focus resets BOOT. `Esc` (or *PWR*) sends short PWR as an Escape
press and release; `ui_tests.rs` drives `MainWindow` headless with both.

`1`-`6` scenario, `f` speed x1/x30, `r` rotate, `+`/`=` `-` volume, `w`
Wi-Fi, `c` charging, `s` snapshot, `a` next alarm, `n` ring now, `g`
gallery, `Return` BOOT, `Esc` PWR. Snapshots (`device`, and `gallery` when
shown) go to `target/sim/snapshot-<window>-<ms>.png`, never overwriting;
errors go to stderr and the summary. Host only (`std::fs`).
