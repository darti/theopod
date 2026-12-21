# ADR-0051: Store Wi-Fi networks in the internal flash

- Status: Accepted; hardware confirmation pending (Task 0 spike); amended
  by ADR-0061 (settings owner)
- Date: 2026-12-16
- Related: t-342 (parent t-340); supersedes ADR-0018's compiled
  credentials; amends ADR-0034 (UI contract) and ADR-0049 (keyboard);
  ADR-0009 (bounded UI waits), ADR-0029 (job restart), ADR-0035 (time from
  the network)
- Spec: `docs/superpowers/specs/2026-12-14-wifi-settings-design.md`

## Context

The only Wi-Fi credentials were compiled into the firmware: `build.rs` read
an ignored `config/wifi.local.toml` into compile-time SSID and password
variables behind the `local-network` feature (ADR-0018). A released image had none, so
a released pod never went online, and a local image carried a password in
its binary.

Théo, 11, must pick the pod's network himself from Paramètres › Wi-Fi and
type its password on the on-device keyboard (ADR-0049), at home, at his
grandparents' or on a phone hotspot, and the pod must reconnect without
asking again. The list has to survive a card swap and be available before
the SD card or the clock.

## Decision

- **Internal flash, `nvs` partition.** The known networks live in the
  `data/nvs` partition of the default table, unused by this firmware (no
  ESP-IDF NVS). `src/device/settings.rs` (ADR-0061) finds it at run time from the
  partition table (`esp-bootloader-esp-idf`), so no custom `partitions.csv`
  is needed and a custom table moves the store without a code change.
  Writes go through `esp-storage` with `multicore_auto_park` (the second
  core is parked for a write).
- **`sequential-storage`, one key.** `crates/theo-wifi` (HAL-independent,
  `embedded-storage-async` only, host-tested on a mock flash including power
  loss) keeps the whole list as one map record under one key: a version
  byte, the count, then per network its SSID, passphrase and security
  class, oldest first (the order is the recency rank). Wear levelling and
  power-loss safety come from `sequential-storage`. A corrupt record is
  erased at boot with one log line; the pod starts with no network.
- **5 networks, least recently used evicted.** SSID 1..=32 bytes of UTF-8;
  passphrase 8..=63 printable ASCII or 64 hex digits (a raw PSK), empty for
  an open network.
- **Stored after DHCP.** A network is written only once association and DHCP
  on that association succeed. A failure never stores and never updates a
  stored entry's rank; a wrong password is never stored. While playback or
  a job runs, the write waits for them to end (no cache stall under audio).
  The network task checks this again right before writing: its last
  `Busy` can be 5 s old, so a `Save` that meets fresh playback is fed back
  as `SaveDeferred` and written once `Busy(false)` arrives.
- **Plaintext.** Passwords are stored as is. No flash encryption, no eFuse
  key (see Consequences).
- **Security class stored against evil twins.** Each entry keeps the
  security it joined with (Open < WPA2 < WPA2/WPA3 = WPA3). A stored
  password is never handed to a network that now advertises a weaker class
  (it reads « Réseau injoignable »), and the reconnect choice skips it.
- **The radio starts at boot**, independent of the SD card and the clock:
  the network task lives for the whole session, scans and joins without
  `Recover` or `Clock::now()`. Only catalogue work (sync, covers, downloads)
  waits for the card and the trusted time. `network::link()` reads `Online`
  while associated and waiting for the time (`WaitingForTime`), so the
  banner and the Wi-Fi screen say « Connecté » without the USB `TIME`.
- **Requests are queued, never blocking.** The UI and the USB `WIFI`
  command queue `Scan`, `Connect`, `Forget` and `Cancel` for the network
  task. The queue holds `MAX_KNOWN + 1` = 6 entries with tickets; `Cancel`
  and `Forget` are never refused. A `Cancel` drops every queued `Connect`
  (and its ticket), so a `Connect` queued before it never leaves the
  current network; the screen's wait still ends on the `Cancel`'s later
  ticket. The screen holds its view until its own `Connect` is handled,
  bounded to 90 s (360 pushes at 4 a second; ADR-0009). A UI request
  cuts a running job, which restarts afterwards (ADR-0029); scans and
  connects are serialised by the task (esp-radio's two event subscribers).
- **WPA3 joins at a WPA2 floor.** esp-radio 1.0.0-beta.1 has no WPA3
  station config, so WPA2, WPA2/WPA3 and WPA3 networks are all joined with
  `Wpa2Personal`, which sets the minimum accepted mode; the driver (PMF
  capable, SAE) still negotiates WPA3 with a WPA3 access point. This
  corrects the spec's "Auth modes" line, which assumed `Wpa2Wpa3Personal`
  and `Wpa3Personal` configs.
- **Wrong-password detection (provisional).** Disconnect reasons 15
  (`FourWayHandshakeTimeout`), 202 (`AuthenticationFailed`) and 204
  (`HandshakeTimeout`), plus any named SAE auth failure (esp-radio names
  none today; the driver reports a refused SAE exchange as 202), read as
  « Mot de passe incorrect »; every other reason and every timeout reads as « Réseau
  injoignable ». To be confirmed on hardware: 15 and 204 can also mean a
  weak signal.
  Amended by ADR-0065 (t-455): a stored secret is rejected only after
  three refusals without a join between them, and a rejection expires after ten minutes.
- **USB `WIFI` command.** The setup task (`src/podcasts.rs`) accepts
  `WIFI <ssid> <password>` (uppercase, split at the last space): it joins
  like the screen and stores the network on success, so a freshly erased
  board goes online unattended. The password is never echoed or logged.
  It refuses an empty password, so it cannot join an open network; the
  screen can.
- **Contract additions** (`ui/pod.slint`, ADR-0034): `wifi-current`,
  `wifi-attempt`, `wifi-state`, `wifi-scanning`, `wifi-networks` (with
  `rejected` for a known network whose password was refused this
  session), `wifi-failed-ssid`, `wifi-failure`, `wifi-attempt-id`, and the
  callbacks `wifi-scan`, `wifi-connect`, `wifi-forget`, `wifi-cancel`; the
  `TextEdit` global and the keyboard's `ready` (ADR-0049). The simulator and
  the firmware run the same `theo_wifi::Session` and `Shown` mapping.
- Amendment (t-415, 2026-12-19): **a settings owner, two keys.** The
  store moves from the network task to `src/device/settings.rs`, its only
  owner (ADR-0061); the network task loads and saves through it. Key 0
  holds the networks as above, key 1 the interface language
  (`[LANGUAGE_VERSION, code]`). A corrupt network record removes key 0
  only; the whole partition is erased only if that fails. **Sleep-time
  exception:** `flush_before_sleep` runs `write_pending(at_sleep = true)`,
  which defers a pending language only for a running job, not for
  playback. The write parks core 1 (`multicore_auto_park`), so the last
  moments of audio before sleep may stall; kept, since the choice
  otherwise waits for the next boot. A choice still unwritten is logged
  as a warning ("not kept across sleep").

## Rejected

- **SD card, in the redb catalogue.** No new dependency, but the networks
  would follow the card (`sd-provision-v3` erases them), wait for recovery,
  and be readable by anyone who puts the card in a PC. Encrypting them only
  helps with a key the software cannot read (an eFuse HMAC key: an
  irreversible burn and a per-device step); a compiled key is public with
  the releases (ADR-0013), a MAC-derived one is on the air.
- **ESP-IDF NVS format (`esp-nvs`).** Compatibility with Espressif tools we
  do not use; heavier and less proven than `sequential-storage`.
- **A compiled fallback or dev seed.** Any compiled credential puts a
  secret in an image and in a build path; a freshly erased dev board is set
  up on screen or with `WIFI` like a released one. `build.rs`'s Wi-Fi part,
  `config/wifi.*.toml`, the Justfile's config path variable and the
  `local-network` feature are removed; the network task is always built.

## Consequences

- A USB flash dump (`espflash read-flash`) reveals every stored password,
  in plaintext. Accepted for a child's pod at home; flash encryption would
  be the fix.
- `erase-flash` or a partition table change forgets the networks; a normal
  reflash keeps them.
- Evil twin, accepted: a WPA3 or WPA2/WPA3 network is joined by SSID
  alone at the WPA2 floor, so the driver accepts a same-SSID access point
  offering WPA2 with a stronger signal, hands it the stored password's
  handshake, and that handshake can be captured for an offline dictionary
  attack (no SAE protection). The stored security class only checks what
  the scan saw before joining; it stops a network that advertises nothing
  stronger than open or WPA2, not the driver's choice of access point.
  This risk is ranked below the plaintext-in-flash one; pinning the BSSID
  of the network stored is the future fix.
- Passwords never reach logs, `Debug`, panics, the simulator's output or
  the USB echo. Our `Passphrase` has a redacted `Debug` and zeroizes on
  drop, the store's scratch buffer is `Zeroizing`, and the request queue is
  cleared when the network task exits. Removals from the request queue,
  the pending actions and the known list go through `theo_wifi::wipe`,
  which zeroes the slot `heapless::Vec::remove` leaves holding a stale
  copy. esp-radio's `Password` (in the station config) and Slint's
  `SharedString` copies of the typed password are **not** zeroized: they
  are freed without wiping.
- Hardware findings pending: the Task 0 spike has not run. The second-core
  stall of a flash write during playback and a download (hence the deferral
  of the write while busy), the disconnect reasons of a wrong password and
  the stale lease on a network switch are to be confirmed on hardware; the
  mapping above and the deferral stand until then.
- Dev boards lose their compiled network: each must be set up once on
  screen or with `WIFI`. `just stack-watch` and `just network-map` build a
  plain image; `just build-network` is gone (`just build` is the same
  image); `just frame-check` checks the radio and sync path of the plain
  release image. Its deepest chain is the exact longest simple path (call
  cycles condensed, each searched exhaustively), independent of Python's
  hash seed: on the t-342 image the SD owner reads 40,048 B of 43,008 B
  and the network task 69,152 B of 73,652 B.
