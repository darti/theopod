# ADR-0046: Tell the UI the alarm edge cases

- Status: Accepted; firmware sources pending (t-261, t-273)
- Date: 2026-12-13
- Related: t-338, ADR-0034 (UI contract), ADR-0035 (time from the network),
  ADR-0036 (alarm crate), ADR-0044 (coral marks attention)

## Context

The design (docs/design/README.md §5f, mockup 12) covers three alarm edge
cases: no episode ready (the built-in tone plays), the wall time not set
yet, and a battery that may not last until the next ring. The contract
(`ui/pod.slint`) carried the Wake playlist's next episode but neither the
time's state nor the battery risk; the UI could not tell the last two.

## Decision

- **`clock-synced: bool`** (`in`, default `true`) joins `Pod`: the wall time
  is set. While false, `alarm-next-day`/`alarm-next-minute` are -1 and
  nothing rings; the schedule stays editable. The status bar shows
  `--h--`, Réveil a corail banner in portrait ("Heure pas encore réglée…")
  in place of the next-alarm card, and the chip reads "heure ?".
- **`alarm-low-battery-risk: bool`** (`in`) joins `Pod`: the next ring is
  within 12 h, the battery under 20 % and unplugged. The rule is
  `theo_alarm::low_battery_risk`, host-tested, so the firmware reuses it.
  The UI shows a corail two-line banner ("9 % : branche-moi, sinon pas de
  réveil mardi 7h05") that outranks the low-battery one and cannot be
  closed, and circles the next-alarm chip in corail.
- **The tone** needs no new member: `Lookup.wake-tone()` (no `next` row in
  `wake-playlist`) warns on Réveil's Playlist row, and the ring card says
  "Aucun épisode prêt dans la playlist".
- **Sim first.** theo-sim computes both: the clock is unsynced in the
  "no Wi-Fi" scenario until the network comes online, and stays synced
  after. The firmware keeps the defaults (synced, no risk) until it has a
  time source (t-261) and a battery gauge (t-273).
- The design's card "En attente de l'heure" is dropped: the mockup shows
  the banner alone, which says more.
- `clock-synced` means "set since boot": losing the network keeps it true;
  only a reboot (in the simulator, a scenario switch) clears it. An RTC
  that was never set reports false.
- The `true` default is deliberate (user decision): until t-261 the
  firmware has no way to know, and a false default would hide every alarm.
- The risk banner outranks the closable low-battery banner on purpose: it
  names the ring at stake. It stays up while ringing or snoozed, as long
  as a next ring exists.

## Consequences

- Two members with no firmware source yet; `pod.slint` marks them.
- Defaults keep today's firmware behaviour: nothing changes on the board
  until t-261 and t-273 set them.
- The 12 h / 20 % thresholds live in `theo-alarm`; changing them changes
  the simulator and, later, the firmware together.
- The rule is a heuristic: it ignores the drain rate, so a fresh 19 %
  battery 11 h before the ring warns as an old one would.
- The "nothing rings without the time" rule lives in the simulator's
  backend only. The firmware (t-261) must gate `AlarmClock::due` and
  `next` on the clock being set, and pass `None` to `low_battery_risk`.
- The jump of the wall time at the first sync (a ring "missed" between the
  unset and the real time) is not modelled; t-261 tests it against the
  late-grace rule of ADR-0036.
