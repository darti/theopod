# theo-wifi architecture

`no_std` crate, no allocation, HAL-independent: the Wi-Fi rules of the
Settings screen (t-342). Passwords never reach `Debug`, logs or panics, and
every type holding one zeroes it on drop (`zeroize`).

- `credentials`: `Ssid` (1..=32 bytes of UTF-8), `Passphrase` (8..=63 printable
  ASCII or 64 hex digits, or open), `CredentialError`.
- `known`: `Security`, `Seen`, `KnownNetwork`, `KnownNetworks` (at most 5,
  ranked by recency; `choose` picks the network to join and refuses a weaker
  security than stored).
- `nearby`: `Nearby`, `nearby()` and `bars()` turn a scan into at most 12 rows.
- `session` (+ `session_rules`): `Session`, the connection state machine
  shared by the simulator and the firmware. `Request`s, `Event`s and
  `tick_minute` go in, `Actions` (`StartScan`, `Connect`, `Disconnect`,
  `Save`, `RestartRadio`, `StopRadio`) and a `View` come out. Offline, `DEAF_SCANS`
  deaf scans in a row restart the radio (ADR-0064): empty or failed, or,
  after a drop, hearing no stored network (ADR-0072). A refused stored
  secret restarts it too, and counts only on a restarted radio. One attempt at a time, manual or auto; only
  a manual attempt that gets DHCP is stored; a refused known network is
  skipped by auto attempts for the session. Not tied to the store.
- `session_power`: `Request::Power` (ADR-0074). Off stops the radio, empties
  the `View` and ignores scans, joins and radio events; networks can still be
  forgotten and saved. On restarts the radio and scans.
- `queue`: the bounded queue of `Request`s from the UI to the radio task. A
  `Cancel`, a `Forget` or a `Power` is never dropped; `Cancel` and
  `Power(false)` drop the queued `Connect`s.
- `language`: `Language` (`Fr`, `En`) and its stable flash code.
- `pending`: `Pending<T>`, the last chosen value waiting for a free flash;
  a choice equal to the stored value is skipped.
- `store` (feature `store`): the known networks (key 0), the language
  (key 1, `[version, code]`) and whether Wi-Fi is on (key 2,
  `[version, 0 or 1]`) in flash. `remove_networks` keeps the two others and
  needs a `MultiwriteNorFlash`; `erase` clears all three.

Tests: side-by-side `src/*_tests.rs` (`just test`).
