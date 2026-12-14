# ADR-0050: The contract carries the wall clock

- Status: Accepted; firmware source pending (t-233)
- Date: 2026-12-14
- Related: t-261, t-351, ADR-0034 (UI contract), ADR-0035 (time from the
  network), ADR-0046 (alarm edge cases)

## Context

The status bar shows the time in its centre (docs/design/README.md §2),
and the alarm screens need today: the Réveil tile of today, the ring
screen's time and date (§5e), the dated Périodicité preview (§5c). The
contract only said whether the clock was set (`clock-synced`, ADR-0046),
so the status bar stayed empty once synced.

## Decision

- `Pod` gains **`clock-day`** (days since 1970-01-01, local wall time) and
  **`clock-minute`** (minute of the day, 0..=1439), both -1 while unknown
  and always while `clock-synced` is false. The backend pushes both in the
  same update, on the minute boundary.
- Two integers rather than formatted strings: the screens need the
  weekday, the date of later weeks and the hour in different forms, all
  derived in pure Slint functions from the same two numbers (the date
  functions come with the screens that use them, t-353, t-354). Rejected:
  a preformatted `clock` string (one form only), a `today` struct with
  year, month and day (the 4-week preview would still need date
  arithmetic) and one count of seconds (Slint's `int` is 32 bits: it
  ends in 2038, and every screen would split it anyway).
- `clock-synced` stays the gate (ADR-0046): a backend without a clock
  (the firmware today) leaves it at its default, true, and the time
  unknown; `Format.status-clock` then shows nothing rather than "--h--".
  Synced with -1 thus means "no clock": the screens that read the day gate
  on `clock-day >= 0`, not on `clock-synced` alone.

## Consequences

- The status bar shows "7h05" in écume once synced, "--h--" in corail
  before.
- The firmware does not push the clock yet (t-233, with the RTC and NTP of
  ADR-0035). When it does, `clock-synced` defaults to false so the bar
  shows "--h--" until the first sync, and the backend bounds the time it
  accepts (a minute out of 0..=1439 shows nothing).
- The time zone and DST stay in the backend: at a DST change the minute
  can repeat or jump, so no screen assumes it only grows.
- Local means after the time zone and DST: the backend owns the offset,
  as `theo_alarm::LocalTime` does.
