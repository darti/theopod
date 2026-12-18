# Forget a known network out of range (t-389)

## Intent

The Wi-Fi screen offers « Oublier » only on networks the last scan found
and on the joined network. A stored network that is not around (the office,
a holiday flat) cannot be forgotten from the screen, and it keeps one of
the five slots (`MAX_KNOWN`).

## Goals, non-goals

- Goal: every stored network can be forgotten from the Wi-Fi screen.
- Non-goal: a separate « Réseaux enregistrés » section, renaming or
  reordering stored networks, joining a network that is out of range.
- Anti-goal: calling every stored network « Hors de portée » before the
  first scan has answered.

## Approaches

- **End of the nearby list (picked by the user).** Stored networks the last
  scan did not find follow the nearby rows: dimmed name, star, lock if
  secured, « Hors de portée » instead of signal bars, and « Oublier ». One
  list, no duplicate rows.
- Separate « Réseaux enregistrés » section listing all five: clearer to
  manage, but a stored network in range shows twice.

## Design

- `theo-wifi`: `View` gains `away: heapless::Vec<Away, MAX_KNOWN>`: the
  stored networks absent from the last completed scan, minus the joined
  network and the one being tried, most recent first. Empty until a first
  scan has completed; a rescan keeps the previous result until it ends.
  `Away` carries the SSID and whether it is secured.
- `Shown.rows` grows to `MAX_NEARBY + MAX_KNOWN`; away rows come after the
  nearby rows with `known: true`, `bars: 0`.
- Contract (`ui/pod.slint`): `WifiNetwork.bars == 0` means out of range.
  No new member.
- `ui/screens/wifi.slint`: a row with `bars == 0` shows its name in galet,
  « Hors de portée » (galet, small, under the name, no bars) and « Oublier ».
  Touching the row itself does nothing.
- Forgetting is the existing `wifi-forget(ssid)`; the row disappears with
  the next view.
- theo-sim's fake backend follows the same rule (`backend_wifi.rs`: a stored `Bureau` the air never has).
- `docs/design/README.md` (Wi-Fi paragraph) and the contract comment in
  `ui/pod.slint` say it.

## Left to the builder

Exact spacing of « Hors de portée » within the 80 px row; test names.
