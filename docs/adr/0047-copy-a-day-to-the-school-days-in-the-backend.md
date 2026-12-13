# ADR-0047: Copy a day to the school days in the backend

- Status: Accepted; firmware binding pending (t-273)
- Date: 2026-12-13
- Related: t-339, ADR-0034 (UI contract), ADR-0036 (alarm crate)

## Context

The day editor (docs/design/README.md §5b, mockup 08) has "Copier sur les
jours d'école": the day's time and state go to Monday-Friday of the same
week, confirmed by a 2 s banner. The contract had only per-day edits
(`alarm-set-day-time`, `alarm-toggle-day`). The UI could emulate the copy
with up to ten of them, but it only knows the backend's copy of the week,
which lags the editor's own steps (up to 250 ms), and the toggles flip
rather than set.

## Decision

- **`alarm-copy-to-school-days(week, day)`** joins `Pod`: one call, the
  backend copies its own state of `day`. The editor's steps reach the
  backend in order before the copy, so the copy sees the time shown.
- The rule is `theo_alarm::Week::copy_to_school_days` (time and enabled
  flag, Monday-Friday), wrapped by `AlarmClock::copy_to_school_days`,
  which moves the handled mark like every edit: a copy never rings a time
  already past.
- A disabled day copies too: it turns the school days off, keeping their
  new time.
- The banner is the UI's alone: "Copié sur lun–ven", with "(sem. A)" or
  "(sem. B)" when the weeks alternate. It overlays the top steppers under
  the header for 2 s, restarted by a new copy. It takes their touches and
  a tap closes it: a hidden step would change the day after the copy, and
  Monday-Friday would no longer match the time shown.

## Consequences

- One more callback for the firmware binding (t-273); the simulator binds
  it now. That binding must apply `alarm-set-day-time` and the copy in
  call order: coalescing may delay saving a step, never applying it after
  a later copy.
- The banner is optimistic, like every alarm edit: the copy is an
  in-memory change that cannot fail. Until t-273 binds it, the board
  shows the banner without copying, as its other alarm edits do nothing.
- Monday-Friday is fixed: other "school days" would need a contract change.
