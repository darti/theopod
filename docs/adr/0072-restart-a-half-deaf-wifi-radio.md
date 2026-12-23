# ADR-0072: Restart a half-deaf Wi-Fi radio

- Status: Accepted; board check pending
- Date: 2026-12-23
- Related: t-464; amends ADR-0064 (deaf radio) and ADR-0065 (refused
  stored secrets); t-456 (backoff out of range)

## Context

A drop-every-20-s stress run (`just wifi-wait-watch` with
`wifi-scan-stress`) on the ADR-0064 firmware showed the radio going
half-deaf after leaving a network: scans heard 0 to 7 distant networks
but not the home router at -47 dBm, and joins to it ended in
`FourWayHandshakeTimeout`, three times in one run. Under the old rules:

- a scan that heard anything reset the deaf count, so the radio was
  never restarted;
- each handshake timeout counted as a refusal of the stored secret
  (ADR-0065), and the third rejected the home network for 10 minutes.

One outage lasted 13.4 minutes and ended only when the rejection expired.

## Decision

- **A scan hearing only networks not stored can be deaf.** Offline, a
  scan that fails or hears nothing is deaf, as before. One that hears
  networks but none stored (nor the attempt's target, which a typed
  network is not) is deaf only while armed. A drop or a heard stored
  network arms it; a deaf restart disarms it. A pod booted away from
  home, or still away after one restart, keeps a healthy radio instead
  of restarting it every three minutes. Without stored networks, only
  an empty or failed scan is deaf.
- **No deaf restart during a join.** The count holds while an attempt is
  joining or associated; the restart would cut it.
- **A refused stored secret restarts the radio.** `AuthFailed` on a
  stored secret, unless that refusal rejects the network, emits
  `RestartRadio` before the rescan.
- **A refusal counts only on a restarted radio.** The session tracks
  whether the radio restarted (or booted) since the last join or counted
  refusal. The first refusal after a join retries as `Unreachable`
  without counting; the restart it asks for makes the next one count.
  `fail()` returns whether to restart, so the count and the restart
  cannot drift apart.

## Consequences

- A half-deaf radio is restarted within three scans of a drop, or at the
  first refused join to its own router.
- A really changed passphrase is rejected at the fourth refusal after a
  join instead of the third, with three radio restarts on the way.
- An outage from a half-deaf radio that one restart does not cure, where
  the radio hears no stored network, is not restarted again until a
  stored network is heard: the refusal restart and the minute rescans
  remain. Seen on the board, one restart has cured it.
- Where nothing at all is in range, the radio still restarts every three
  minutes (ADR-0064); backing off is t-456.
- Why leaving a network makes the radio half-deaf is not known.
