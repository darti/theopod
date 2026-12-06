# ADR-0036: Compute the alarm in a pure crate

- Status: Accepted
- Date: 2026-12-05
- Related: t-232 (alarm contract), t-233 (firmware alarm), t-241 (alarm
  screens), ADR-0034 (UI contract and simulator), ADR-0035 (RTC and
  wake-up)

## Context

The pod gets an alarm clock (t-232): a per-weekday schedule for a week A
and a week B, weeks that may alternate, a master switch, snooze and a
Wake playlist of podcast episodes. The UI shows the next alarm; the
firmware (t-233) must arm the RTC for it and play something when it
rings; the simulator (ADR-0034) must show the same behaviour on the host.
The rules (which week is A, what "next" means at the exact alarm minute,
which episode wakes the user) must be the same in all three places and
must be testable on the host.

## Decision

- A `no_std` crate without dependencies, `crates/theo-alarm`, holds the
  schedule, the next-alarm computation, the Wake pick, the volume ramp
  and the ring lifecycle (`AlarmClock`: due, ring, snooze, stop, master
  switch). It allocates nothing; the Wake playlist itself stays with the
  caller (a `Vec` in the simulator, the store in the firmware).
  It is pure: it never reads a clock, the caller passes the time. The
  firmware (t-233) and the simulator both use it; `just check` builds it
  for the ESP target to keep it `no_std`.
- It works in local wall time (`LocalTime`, seconds since 1970-01-01
  local). Converting from the RTC's UTC to Europe/Paris, DST included,
  is the firmware's job (ADR-0035), which recomputes the next alarm after
  each conversion; the crate never sees a time zone.
- Weeks start on Monday. With "every other week", the user names the
  week of today (A or B); the crate stores the Monday-based week number
  that is A, and a week is A when its distance to it is even (before it
  too). "Every week" always uses week A; week B is kept, not cleared.
- The next alarm is the first enabled day time at or after `now`, so an
  alarm due this very second is still next. It searches 15 days, enough
  for any A/B schedule; none when the master switch is off or no day is
  on.
- `AlarmClock` keeps a handled mark: every alarm at or before it has rung
  or was absorbed, and none rings twice. A ring, snooze, stop or schedule
  edit moves it to `now`, so an alarm that falls inside a ring or a
  snooze does not ring again afterwards, and an edit never rings a time
  already past. A check up to 10 minutes late (RTC wake-up latency) still
  rings the alarm; later, it is missed. A mark in the future (clock set
  back) is ignored. The firmware persists the mark across deep sleep.
- The Wake playlist is an ordered list of episode ids (at most 50, no
  duplicates). A ring plays, starting after the episode of the last ring
  and wrapping, the first downloaded unplayed episode, else the first
  downloaded one, else a built-in tone; so an empty or fully undownloaded
  playlist still wakes the user.
- A ring ramps the volume linearly from 10 % to the set volume over 30 s;
  snooze rings the same choice again 5 minutes later.
- `ui/pod.slint` exposes this as properties (both weeks as 7 rows Monday
  first, periodicity and the week of today, next alarm day and minute or
  -1, ring state idle/ringing/snoozed, Wake playlist rows with the one the
  next ring plays) and intents (set a day's time, toggle a day, set the
  periodicity, master switch, stop, snooze, add/remove/move a Wake
  episode); the UI never computes the next alarm.

## Consequences

- The simulator and the firmware share the rules and the ring lifecycle;
  what plays the ring (playback, the tone, waking the device) is each
  one's own, so t-233 still has to wire the crate to the RTC and the
  audio pipeline and test that wiring on the board.
- The alarm screens (t-241) are built against the contract in the
  simulator first.
- A schedule in local time means a DST change moves no alarm: 07:00 stays
  07:00. An alarm in the skipped hour of a spring-forward day is the
  firmware's to place (t-233).
- Left to t-233: the local-to-UTC conversion and its DST policy, how long
  an unattended ring lasts and whether snoozes are capped, persisting the
  handled mark and the last rung episode, and the built-in tone itself.
