# theo-alarm

Alarm schedule and wake rules of Theo Pod (ADR-0036). `no_std`, no
dependencies, no allocation, no clock: the caller passes local wall time.
Unit-tested on the host (`just test`); `just check` builds it for the ESP
target. Used by the simulator (`tools/theo-sim`) and, from t-233, by the
firmware.

## Contents

- `time.rs`: `LocalTime` (seconds since 1970-01-01 local; day, minute,
  Monday-based week, saturating arithmetic) and `Weekday`.
- `schedule.rs`: `AlarmTime`, `DayAlarm`, `Week` (7 days, Monday first;
  `copy_to_school_days` copies one day to Monday-Friday, ADR-0047),
  `WeekId` (A/B), `Periodicity` (every week, or every other week from a
  reference A week) and `Schedule::next_alarm` (first enabled time at or
  after `now`, 15-day search).
- `wake.rs`: `pick` (what a ring plays: next unplayed downloaded Wake
  episode after the last ring's, wrapping, else the tone), `ramp_volume`
  (10 % to the set volume over 30 s), `SNOOZE_SECONDS`,
  `WAKE_PLAYLIST_MAX`.
- `clock.rs`: `AlarmClock`, the ring lifecycle (`Ring`: idle, ringing,
  snoozed). `due` says when a scheduled alarm or a snooze end rings;
  `ring`, `snooze`, `stop`, `toggle` and the schedule edits move the
  handled mark so no alarm rings twice. Checks up to `LATE_GRACE_SECONDS`
  late still ring; a mark in the future (clock set back) is ignored.
- `risk.rs`: `low_battery_risk` (unplugged, under `RISK_BATTERY_PERCENT`
  and the next ring within `RISK_WINDOW_SECONDS`; ADR-0046).

## Boundaries

- The Wake playlist (ids, played and downloaded flags) stays with the
  caller; it passes `pick`'s choice to `AlarmClock::ring`.
- Playback, the tone, the RTC and the UTC to local conversion (DST) are
  the caller's. Persisting the clock (`handled`, `last`) is the
  firmware's (t-233, t-234).
- Battery, charging and whether the clock is set are the caller's: without
  the time it passes no next ring to `low_battery_risk` and asks no `due`
  (ADR-0046).

## Rules

- Keep it pure and HAL-independent: no `alloc`, no `embassy`, no I/O.
- Side-by-side `*_tests.rs`; regressions tagged `// Regression (t-N)`.
