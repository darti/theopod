# Wi-Fi settings: choose a network, store its credentials (t-342)

- Task: t-342 (parent t-340). Date: 2026-12-14.
- Builds on: t-341 (Paramètres, keyboard; ADR-0049), ADR-0034 (UI contract,
  simulator), ADR-0016/0018 (network task), ADR-0035 (time from the network).

## Intent

Théo, 11, picks the pod's Wi-Fi himself, from Paramètres › Wi-Fi: he sees
the current network and its state, scans, picks a network, types its
password on the on-device keyboard and connects. The pod remembers the
networks that worked, so it reconnects at home, at his grandparents' or on a
phone hotspot without asking again. No parental lock: everything is
reachable by the child.

Today the only credentials are compiled into the firmware
(`build.rs` → `THEO_WIFI_SSID`/`THEO_WIFI_PASSWORD`, `local-network`
feature); a released image has none, so a released pod never goes online.

## Goals

- Wi-Fi screen: current network and connection state; nearby networks from
  a scan; known networks marked; pick one → password on the keyboard →
  connect.
- Several known networks, stored in the internal flash, used to reconnect
  automatically.
- Failure handled in a way a child can recover from alone.
- Association no longer waits for the trusted time.
- ADR recording the credential storage (next free number on `origin/main`;
  0051 locally at the time of writing, recheck before merging).

## Non-goals

- Hidden SSIDs (typing an SSID), WPA-Enterprise, WEP, captive portals.
- Flash encryption, eFuse keys: a USB flash dump reveals the passwords; the
  ADR says so.
- Editing a stored password in place (forget, then reconnect instead).
- NTP / the RTC (t-233): this task only stops association from waiting for
  the clock.

## Anti-goals (a failure even if it works)

- A mistyped password is stored, or leaves the pod offline when it was
  online before.
- The child must retype the whole password after one wrong letter.
- The UI loop waits on the network (ADR-0009: `with_timeout`, no unbounded
  wait).
- A secret in the firmware image or in the repository.
- "Connexion…" that never ends because the clock is not set.

## Constraints

- `no_std`/`no_main`; ESP code in `src/device/`; HAL-independent logic in a
  host-tested crate.
- `ui/pod.slint` is the UI ↔ firmware contract (ADR-0034); the simulator
  (`tools/theo-sim`) drives the same contract, so the screen is developed
  and tested on the host first.
- Keyboard contract (ADR-0049): the owner calls `reset()` on open and edits
  `text` inside `typed`/`erased`, through `theo-text`. An SSID is at most 32
  bytes, a WPA passphrase 8..=63 ASCII characters (or 64 hex digits).
- esp-radio has 2 event-channel subscriber slots; `scan_async` takes one, and
  the disconnect watch during a job takes one (`network.rs`, t-172). A third
  subscriber panics. Scans and connects must be serialised by the network
  task, never issued from the UI.
- A flash write disables the cache (flash and PSRAM) for both cores. Core 1
  runs the SD card and the audio decoder (ADR-0023, ADR-0026). Writes stay
  rare (only after a successful connect or a "forget") and the builder must
  check how `esp-storage` handles the other core (see "Left to the
  builder").

## Approaches considered

- **A. Internal flash, NVS partition, `sequential-storage` (chosen).** The
  default partition table probably has an `nvs` data partition (24 KB at
  `0x9000`, unused today; see "Partition" below). A host-tested crate keeps the list
  over `embedded-storage` traits; the firmware binds it to `esp-storage`
  (already in `Cargo.lock`). Available at boot without the SD card or core 1,
  survives a card swap or re-provisioning and a normal reflash (only
  `erase-flash` clears it). Wear levelling and power-loss safety from
  `sequential-storage`.
- **B. SD card, in the redb catalogue.** No new dependency, but the networks
  follow the card (`sd-provision-v3` erases them), wait for recovery, and
  anyone reading the card on a PC reads the passwords. Encrypting it only
  helps with a key the software cannot read (an eFuse HMAC key: an
  irreversible burn and a per-device provisioning step); a compiled key is
  public with the GitHub releases (ADR-0013), a MAC-derived one is on air.
  Rejected.
- **C. ESP-IDF NVS format (`esp-nvs`).** Compatibility with Espressif tools
  we do not use; heavier and less proven than `sequential-storage`.
  Rejected.

Compiled credentials: **removed** (user's decision). No fallback, no dev
seed: `build.rs`'s Wi-Fi part, `config/wifi.*.toml`, `THEO_WIFI_CONFIG` in
the `Justfile` and `THEO_WIFI_*` go. A freshly erased dev board is set up on
screen like a released one.

## Decisions

### Known networks (user: several; the rest is my call)

- Up to **5** networks: SSID (≤ 32 bytes), passphrase (≤ 64 bytes), and a
  "last used" counter. Open networks are stored with an empty passphrase.
- A network is stored **only after a successful connect** (associated and
  DHCP up). A wrong password is never stored.
- When full, connecting to a new network evicts the least recently used one.
  The child never has to manage the list.
- A known network can be forgotten from the Wi-Fi screen.
- Reconnect (boot, drop, after a failed attempt): scan, then the most
  recently used known network in range, else the strongest known one.

### Failure (my call)

- Connect bounded at 20 s (association) + 20 s (DHCP), as today.
- Wrong password (auth failure reported by the driver) → « Mot de passe
  incorrect » in coral; timeout or no AP → « Réseau injoignable ».
- After a failure the keyboard reopens with the typed text kept, so one
  wrong letter is one fix.
- The pod then reconnects to the previous known network if it had one
  (auto-reconnect resumes); it does not stay offline because of a typo.

### Clock decoupling (my call; required by the anti-goal)

- `network::start` associates and gets DHCP without the trusted time; only
  sync, covers and downloads (TLS) wait for `Clock::now()`. The UI state
  `connected` therefore no longer depends on the USB time setup.
- `network::link()` / `status()` gain the distinction "associated, waiting
  for the time" so the banner and the Wi-Fi screen stay truthful.

### Screen (my call; follows docs/design/README.md §5)

```
← Wi-Fi
┌──────────────────────────────┐
│ wifi  Maison-Box             │   current network
│       Connecté               │   or Connexion… / Hors ligne / error (coral)
└──────────────────────────────┘
  Réseaux à proximité     ⟳      rescan; "Recherche…" while scanning
  Mamie              ★  ▂▄▆      known networks first
  Livebox-12AB       🔒 ▂▄
  iPhone de Papa     🔒 ▂
```

- Rows 80 px (as Paramètres), signal as 1–3 bars, a lock for secured
  networks, a mark for known ones; the connected one is not repeated in the
  list. At most 12 rows, deduplicated by SSID (strongest kept).
- Tap a known network → connect directly (no keyboard). Tap an unknown
  secured network → keyboard screen (`secret`, title = SSID, BOOT = OK, PWR =
  Retour). Tap an open network → connect.
- A known network row (or the current card) has « Oublier » (tap target
  ≥ 48 px; ADR-0043). Forgetting the connected network disconnects.
- Opening the screen triggers a scan; empty result → « Aucun réseau trouvé »
  and the rescan button.
- Navigation: PWR = back (keyboard → list → Paramètres); BOOT on the
  keyboard = OK; no focus on the list (as Paramètres today).
- Paramètres' « Wi-Fi » row becomes enabled; the `MVP: t-342` markers go.

### Contract (ui/pod.slint, my call on the shape)

State pushed by the backend, requests as callbacks; nothing blocks:

- `wifi-current` (SSID or ""), `wifi-state` (enum: `offline`, `connecting`,
  `connected`, `wrong-password`, `unreachable`), `wifi-scanning` (bool),
  `wifi-networks` (array of `{ ssid, secured, known, bars }`).
- Callbacks: `wifi-scan()`, `wifi-connect(ssid, password)` (password "" for
  known/open), `wifi-forget(ssid)`.
- The password typed by the child stays in the screen's own property until
  `wifi-connect`; it is cleared when the screen closes or on success.

### Code layout

- New crate `crates/theo-wifi` (name is the builder's call), `no_std`,
  HAL-independent: the known-network list (LRU, 5 slots, validation of SSID
  and passphrase lengths), its encoding in `sequential-storage`, the
  reconnect choice from a scan, scan deduplication / bars. Host tests
  against `sequential-storage`'s mock flash, including power loss.
- `src/device/`: flash binding (`esp-storage`, partition found with
  `esp-bootloader-esp-idf`'s partition table reader), the network task
  serving scan/connect/forget requests between jobs, the UI binding in
  `src/pod.rs`.
- `tools/theo-sim`: a fake Wi-Fi backend (scan list, wrong password, slow
  connect, unreachable) and a gallery page, with tests.

### Further decisions (builder check; all my calls)

- **Radio independent of the SD card.** Today `network::start` waits for
  `Command::Recover` before creating the controller. The radio part
  (controller, stack, scan, connect, known networks) no longer waits for
  the card; only the catalogue work (sync, covers, downloads) does. Without
  a card the Wi-Fi screen still works, and the alarm will need the network
  time without a card too (ADR-0035).
- **The network task lives for the whole session**, even with no known
  network: it then keeps the radio off and idle until the Wi-Fi screen asks
  for a scan. With known networks but none in range it rescans every 60 s.
  `stop()`/`STOPPED` keep their meaning. Switching network reconfigures the
  existing controller (`set_config`, reconnect), without rebuilding the
  stack.
- **Scan or connect during a job:** the UI request wins. A running
  download/sync is aborted and resumes afterwards (ADR-0029); connecting to
  another network cancels the job. Playback of downloaded episodes is not
  affected (no streaming).
- **Partition:** the builder reads the table from the image. If no free
  `nvs` data partition exists, add a custom partition CSV with one (a
  one-time full reflash is acceptable). `erase-flash` or a table change
  forgets the networks; a normal reflash keeps them.
- **During « Connexion… »** (≤ 40 s): PWR or the header's back cancels the
  attempt and returns to the list; the auto-reconnect then resumes.
  Leaving the screen cancels too; the typed password lives only in the
  screen and is dropped when it closes. The "keyboard reopens with the text"
  rule applies while the child is on the screen.
- **Reconnect edge cases:** after a failed manual attempt, the normal
  reconnect rule applies (most recent known in range, else strongest; none
  → offline, 60 s rescans). A known network that later fails auth is
  **kept** and shown as « Mot de passe incorrect » on its row; tapping it
  opens the keyboard (empty), and a success replaces the stored password.
  Its last-used rank is not updated by a failure. "Last used" is a
  monotonic counter stored with the entry (no clock needed).
- **Secrets:** passwords never appear in logs, `LinkState`, the simulator's
  output or panics; a host test checks the `Debug` of the stored entry
  hides it. Plaintext in flash is accepted and recorded in the ADR.
- **Auth modes** from the scan: open → no auth; WPA2, WPA/WPA2, WPA2/WPA3
  mixed and WPA3 only → `Wpa2Personal` (corrected at build time:
  esp-radio 1.0.0-beta.1 has no WPA3 station config, so `Wpa2Personal` is
  the floor and the driver negotiates SAE itself; the evil-twin risk this
  leaves is accepted in ADR-0051). WEP and Enterprise networks are not listed. A
  64-character all-hex password is passed as a raw PSK if esp-radio accepts
  it, otherwise refused with « Mot de passe incorrect ».
- **List:** scrolls by touch (as the episode list), at most 12 rows; no
  focus (as Paramètres).
- **Serial provisioning (user's decision):** a USB setup command
  `wifi <ssid> <password>` in the existing setup task (`src/podcasts.rs`,
  next to `time`/`follow`) connects like the screen and stores the network
  on success, so a freshly erased board goes online unattended. Parsed in
  the host-tested setup parser; the password is never echoed or logged.
- **`local-network` feature:** removed with the compiled credentials; the
  network task is always built. `frame-check` and the `flash-monitor` /
  `run` recipes lose `THEO_WIFI_CONFIG`.

## Left to the builder

- `sequential-storage` version and API (check docs), key/value layout,
  migration story (none needed: first version).
- How a scan request interrupts a running job (abort and let ADR-0029
  resume, or wait for the job's end) within the 2-subscriber limit.
- `esp-storage` and the second core: whether writes need core 1 parked or
  run from IRAM safely; measure the stall during a download and audio.
- Exact Slint layout, landscape variant, icon for signal bars.
- Status codes and log lines in `network.rs`.
- Tests named per the guidelines; regression tags per ADR-0007.
