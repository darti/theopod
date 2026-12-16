# Wi-Fi Settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the child pick a Wi-Fi network on the pod (scan, password on the keyboard, connect), remember up to 5 networks in the internal flash, and drop the compiled credentials.

**Architecture:** A new HAL-independent crate `theo-wifi` holds the rules (credential validation, known-network list, scan list, reconnect choice, the connection `Session`) and, behind its `store` feature, the flash encoding over `sequential-storage`. The simulator and the firmware both drive the same `Session`. `ui/pod.slint` gains a Wi-Fi contract, `ui/screens/wifi.slint` the screen. The firmware's network task is split: the radio part runs from boot without the SD card or the clock, the catalogue part (sync, covers, downloads) waits for both and runs only while connected.

**Tech Stack:** Rust `no_std`, embassy, esp-radio 1.0.0-beta.1 (vendored), `sequential-storage` 8.0.x (`MapStorage`, `MapConfig`, `Cache::new_uncached()`, `Value` trait), `esp-storage` 0.10 (`FlashStorage::new(..).multicore_auto_park()`), `embassy-embedded-hal` (`BlockingAsync`), `esp-bootloader-esp-idf` 0.6 (partition table), `zeroize`, Slint 1.18, `theo-text`.

**Spec:** `docs/superpowers/specs/2026-12-14-wifi-settings-design.md`

## Global Constraints

- Oku task t-342 stays open until merged; one Oku sub-task per plan task, closed as each lands.
- Branch `342-feature/wifi-settings`; commits `feat(<scope>): … (t-342)`; the hook needs `Reviewed-by:` or `Review-waived:`; no `Co-Authored-By`.
- At most 5 known networks; SSID 1..=32 bytes of valid UTF-8; passphrase empty (open, only via `Passphrase::OPEN`) or 8..=63 printable ASCII (0x20..=0x7E), or exactly 64 hex digits (raw PSK).
- A network is stored only after association **and** DHCP on that association succeed; a failure never stores, and never updates a stored entry's rank.
- Connect bounds: 20 s association, 20 s DHCP (as today); scan bounded at 10 s. Rescan every 60 s while known networks exist and none is connected.
- At most 12 nearby rows, deduplicated by SSID (strongest kept), the current network excluded, hidden (empty) and non-UTF-8 SSIDs dropped, `Unsupported` security hidden. Scan input capped at 32 results, strongest kept.
- Signal bars: RSSI ≥ -60 → 3, ≥ -70 → 2, else 1.
- Copy (French, exact): « Wi-Fi », « Connecté », « Connexion… », « Hors ligne », « Mot de passe incorrect », « Réseau injoignable », « Réseaux à proximité », « Recherche… », « Aucun réseau trouvé », « Oublier ». "Connected, waiting for the time" shows « Connecté » on the Wi-Fi screen; the banner keeps its existing "waiting for the time" copy.
- Passwords never in logs, `Debug`, panics, simulator output, or USB echo. Every type holding a password has a redacted `Debug` and zeroes it on drop (`zeroize`). `SetupCommand` keeps no `Debug`.
- No unbounded wait in the UI loop (ADR-0009); UI callbacks only record a request.
- esp-radio: at most 2 event subscribers; scans and connects run only in the network task, after the job (and its disconnect watch) has ended.
- Flash writes use `multicore_auto_park()`; a `Save` is deferred while playback or a download runs (Task 0 decides whether that deferral is needed; the `save_pending` mechanism exists either way).
- `theo-wifi` stays HAL-independent (`embedded-storage-async` traits only), host-tested, ≤ 500 lines per file, side-by-side `*_tests.rs`, speculoos `assert_that!` with exact values (no bare `is_ok()`/`is_err()`: assert the variant), test names `<unit>_<scenario>_<expected_result>`. No `rstest` (not in the workspace): table tests loop over a `const` array.
- Errors: Snafu with `default-features = false`, no backtrace (`no_std`), as `theo-text` does.
- New dependencies go in `[workspace.dependencies]` (`heapless`, `sequential-storage`, `embedded-storage-async`, `esp-storage` with `esp32s3`, `zeroize`, `embassy-embedded-hal`) and are used with `.workspace = true`; run `just audit` after adding them.
- No compiled credentials, no `local-network` feature, no dev seed.
- ADR: next free number from `git ls-tree --name-only origin/main docs/adr/` (0051 at the time of writing); recheck before merging.

## Review Focus

1. **Power loss while saving** a new network: the previous list survives intact (Task 2, swept over every write and erase).
2. **Corrupt or foreign flash contents** at boot: the pod boots, erases the area, starts with no known networks, logs why (Tasks 2 and 7).
3. **Wrong password on a known network, with another known network in range**: « Mot de passe incorrect » stays visible, the pod falls back to the other network, it never retries the rejected one by itself (Tasks 3 and 9).
4. **Child leaves the Wi-Fi screen or presses PWR during « Connexion… »**, including a late DHCP after the cancel: the attempt is cancelled, nothing is stored, auto-reconnect resumes (Tasks 3, 6 and 9).
5. **Scan or flash save during a download and playback**: no third esp-radio subscriber, no panic, no audio underrun beyond what Task 0 measured, the job resumes (Tasks 0, 3 and 9; manual check).

---

### Task 0: Hardware spike (throwaway; needs the user's explicit go to flash)

**Goal:** settle three facts the session design depends on before Task 1. Nothing from this task is merged.

**Files:** a throwaway branch `342-spike/wifi-hw` off this branch; findings go into `docs/superpowers/plans/2026-12-15-wifi-settings.md` (this file, "Spike findings" below) on the real branch.

- [x] **Step 1:** Read `docs/agents/serial-and-flash.md`. Check the image's partition table: `just build`, then `espflash partition-table` on the generated table (or the default one espflash uses for this chip and flash size). Record the `nvs` entry (offset, size) or its absence.
- [x] **Step 2:** Spike code (no tests, `stack-watch`-style log only):
  - a. at boot+30 s, while a podcast plays from the SD card and a download runs, write and erase one 4 KB sector in the `nvs` range with `FlashStorage::new(..).multicore_auto_park()`; log the stall duration and any `OtherCoreRunning` / audio underrun / SD error.
  - b. connect to a WPA2 network with a wrong password (compiled into the spike only, never committed); log the `DisconnectReason` and the `ConnectionError` variant `connect_async` returns. Repeat on a WPA3/transition network if one is at hand.
  - c. connect to network A, then switch to B with `set_config` + `connect_async`; log whether `wait_config_up` returns before B's DHCP (stale lease).
- [x] **Step 3:** Ask the user to flash; run with `perl -e 'setpgrp(0,0); exec @ARGV' just … &` and `kill -- -PID` (CLAUDE.local.md). Capture the log.
- [x] **Step 4:** Write the findings below (nvs range; stall and underrun; wrong-password reasons; stale lease yes/no), delete the spike branch, commit `docs(plan): Wi-Fi hardware spike findings (t-342)`.

**Spike findings** (run on 2026-12-16, after the merge; t-365):

- nvs partition: 0x9000, 0x6000 (24 KB), from the bootloader's partition table.
- Flash write: erasing, writing (16 × 256 B) and reading back the last `nvs` sector took 21.9-23.0 ms in total over 4 rounds (erase 16-17 ms, write 4.5 ms with the longest page 339 µs, read 0.9-1.2 ms), with every byte read back intact and no underrun. No round ran during playback and a download, so the audio impact is **not measured**: `Session` keeps deferring a `Save` while playback runs.
- Wrong password reasons: on WPA2, 3 attempts out of 3 failed with `ConnectionError::Failed` after 6.1-7.9 s, reason 15 (`FourWayHandshakeTimeout`), still 15 three seconds later (the driver does not retry). 15 is in the `AuthFailed` set; WPA3 not tested.
- Stale lease on switch: not measured (no second network). Task 9 waits for the link down either way.

### Task 1: `theo-wifi` crate: credentials, known networks, scan list

**Files:**
- Create: `crates/theo-wifi/Cargo.toml`, `ARCHITECTURE.md`, `src/lib.rs`, `src/credentials.rs`, `src/known.rs`, `src/nearby.rs` and side-by-side `credentials_tests.rs`, `known_tests.rs`, `nearby_tests.rs`
- Modify: `Cargo.toml` (members, workspace deps `theo-wifi`, `heapless`, `zeroize`), `Justfile` (`check`, `lint`, `test`: `-p theo-wifi` beside `theo-text`; `lint` and `test` also with `--features store` once Task 2 lands)

**Interfaces:**
- Produces (`lib.rs` re-exports each by name, no glob):
  - `pub struct Ssid(heapless::String<32>)`: `Ssid::new(&str) -> Result<Ssid, CredentialError>` (1..=32 bytes), `Ssid::from_bytes(&[u8]) -> Result<Ssid, CredentialError>` (scan input: invalid UTF-8 → `SsidEncoding`), `as_str()`. `Clone, PartialEq, Eq, Debug`.
  - `pub struct Passphrase(heapless::String<64>)`: `Passphrase::new(&str)` (rejects empty), `pub const OPEN`, `is_open()`, `expose() -> &str`, `pub(crate) fn from_stored(&str)` (accepts empty). `Clone`, `Zeroize + ZeroizeOnDrop`, `Debug` prints `Passphrase(***)`; no `PartialEq` on the secret beyond `is_open`.
  - `pub enum CredentialError { EmptySsid, SsidTooLong, SsidEncoding, PassphraseLength, PassphraseCharacter }`.
  - `pub enum Security { Open, Wpa2, Wpa2Wpa3, Wpa3, Unsupported }` with `Security::strength(self) -> u8` (Open 0 < Wpa2 1 < Wpa2Wpa3 2 = Wpa3 2; Unsupported none).
  - `pub struct Seen { pub ssid: Ssid, pub rssi: i8, pub security: Security }`.
  - `pub struct KnownNetwork { pub ssid: Ssid, pub passphrase: Passphrase, pub security: Security, pub rank: u32 }`; `Debug` redacts the passphrase.
  - `pub struct KnownNetworks` (≤ 5): `remember(ssid, passphrase, security)` (insert or replace; rank = `max + 1` saturating; on saturation renumber 1..=n keeping order; evicts the lowest rank when full), `forget(&Ssid) -> bool`, `find(&Ssid) -> Option<&KnownNetwork>`, `iter()`, `len()`, `is_empty()`, `pub(crate) from_entries(...)` (used by the store; renumbers ranks 1..=n by stored order).
  - `KnownNetworks::choose(&self, seen: &[Seen], skip: &[Ssid]) -> Option<&KnownNetwork>`: the highest-ranked known network in range, not in `skip`, whose seen security is not weaker than the stored one (`strength` lower → refused: evil-twin guard).
  - `pub struct Nearby { pub ssid: Ssid, pub security: Security, pub known: bool, pub bars: u8 }`; `pub fn nearby(seen: &[Seen], known: &KnownNetworks, current: Option<&Ssid>) -> heapless::Vec<Nearby, 12>`: drops `Unsupported` and `current`, dedupes by SSID keeping the strongest, sorts known first then by RSSI descending, truncates to 12.
  - `pub fn bars(rssi: i8) -> u8`.

- [ ] **Step 1: Write the failing tests**

```rust
// credentials_tests.rs
#[test] fn passphrase_new_empty_is_length_error() { assert_that!(Passphrase::new("")).is_err_containing(CredentialError::PassphraseLength); }
#[test] fn passphrase_new_lengths_follow_wpa_rules() {
    for (len, ok) in [(7, false), (8, true), (63, true), (65, false)] {
        assert_that!(Passphrase::new(&"a".repeat(len)).is_ok()).named(&format!("{len}")).is_equal_to(ok);
    }
}
#[test] fn passphrase_new_64_hex_is_accepted() { assert_that!(Passphrase::new(&"aB".repeat(32)).map(|p| p.expose().len())).is_ok_containing(64); }
#[test] fn passphrase_new_64_non_hex_is_length_error() { assert_that!(Passphrase::new(&"g".repeat(64))).is_err_containing(CredentialError::PassphraseLength); }
#[test] fn passphrase_new_non_ascii_is_character_error() { assert_that!(Passphrase::new("motdepassé")).is_err_containing(CredentialError::PassphraseCharacter); }
#[test] fn passphrase_new_control_character_is_character_error() { assert_that!(Passphrase::new("abc\ndefgh")).is_err_containing(CredentialError::PassphraseCharacter); }
#[test] fn passphrase_open_is_open_and_empty() { assert_that!(Passphrase::OPEN.is_open()).is_true(); assert_that!(Passphrase::OPEN.expose()).is_equal_to(""); }
#[test] fn passphrase_from_stored_empty_is_open() { assert_that!(Passphrase::from_stored("").map(|p| p.is_open())).is_ok_containing(true); }
#[test] fn passphrase_debug_hides_the_secret() { assert_that!(format!("{:?}", Passphrase::new("supersecret").unwrap())).is_equal_to("Passphrase(***)".to_string()); }
#[test] fn known_network_debug_hides_the_secret() { /* KnownNetwork with "supersecret": Debug does not contain it */ }
#[test] fn ssid_new_32_multibyte_bytes_is_accepted() { assert_that!(Ssid::new(&"é".repeat(16)).map(|s| s.as_str().len())).is_ok_containing(32); }
#[test] fn ssid_new_33_bytes_is_too_long() { assert_that!(Ssid::new(&"a".repeat(33))).is_err_containing(CredentialError::SsidTooLong); }
#[test] fn ssid_new_empty_is_empty_error() { assert_that!(Ssid::new("")).is_err_containing(CredentialError::EmptySsid); }
#[test] fn ssid_new_with_spaces_is_kept_verbatim() { assert_that!(Ssid::new("iPhone de Papa").map(|s| s.as_str().to_owned())).is_ok_containing("iPhone de Papa".to_owned()); }
#[test] fn ssid_from_bytes_invalid_utf8_is_encoding_error() { assert_that!(Ssid::from_bytes(&[0xff, 0x41])).is_err_containing(CredentialError::SsidEncoding); }

// known_tests.rs
#[test] fn known_remember_sixth_evicts_least_recent() { /* n0..n5: n0 absent, len 5 */ }
#[test] fn known_remember_existing_replaces_passphrase_and_raises_rank() { /* A, B, A' → A's passphrase is A', A rank > B rank, len 2 */ }
#[test] fn known_remember_at_rank_max_renumbers_and_keeps_order() { /* ranks u32::MAX-1, u32::MAX; remember C → C highest, order kept */ }
#[test] fn known_forget_unknown_returns_false() {}
#[test] fn known_forget_known_returns_true_and_removes() {}
#[test] fn known_choose_prefers_most_recent_in_range() { /* A(1), B(2); seen A,B → B */ }
#[test] fn known_choose_skips_listed_network() { /* A(1), B(2); seen A,B; skip [B] → A */ }
#[test] fn known_choose_refuses_weaker_security_than_stored() { /* B stored Wpa2; seen B Open → None */ }
#[test] fn known_choose_none_in_range_is_none() {}

// nearby_tests.rs
#[test] fn nearby_duplicate_ssid_keeps_strongest() { /* X -80, X -50 → one X, bars 3 */ }
#[test] fn nearby_excludes_current_and_unsupported() {}
#[test] fn nearby_known_first_then_by_rssi() { /* exact order of ssids */ }
#[test] fn nearby_more_than_12_is_capped_to_strongest() {}
#[test] fn nearby_bars_follow_rssi() {
    for (rssi, want) in [(-50, 3), (-60, 3), (-61, 2), (-70, 2), (-71, 1)] {
        assert_that!(bars(rssi)).named(&format!("{rssi}")).is_equal_to(want);
    }
}
```

The commented tests carry the stated assertions with exact values.

- [ ] **Step 2: Run** `just test`. Expected: compile failure, the types are missing.
- [ ] **Step 3: Implement** the types. `#![no_std]`, `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, module docs; `ARCHITECTURE.md` lists modules and the `store` feature.
- [ ] **Step 4: Run** `just test`, `just check`, `just lint`, `just audit`. Expected: pass; no new advisory.
- [ ] **Step 5: Commit** `feat(wifi): known networks and scan list rules (t-342)`.

### Task 2: `theo-wifi` flash store (feature `store`)

**Files:**
- Create: `crates/theo-wifi/src/store.rs`, `store_codec.rs` (encode/decode, pure), `store_tests.rs`, `store_codec_tests.rs`, `src/test_flash.rs` (`#[cfg(test)]` fault-injecting flash)
- Modify: `crates/theo-wifi/Cargo.toml` (`[features] store = ["dep:sequential-storage", "dep:embedded-storage-async"]`, off by default; dev: `embassy-futures` `block_on`), `Cargo.toml` (workspace deps)

**Interfaces:**
- Consumes: `KnownNetworks`, `KnownNetwork`, `Passphrase::from_stored` (Task 1).
- Produces (`#[cfg(feature = "store")]`):
  - `pub const STORE_BUFFER: usize = 640;`
  - `pub struct Store<F: NorFlash>`: `Store::new(flash: F, range: Range<u32>) -> Store<F>` (uses `MapStorage::<u8, F, NoCache>::new(flash, MapConfig::new(range), Cache::new_uncached())`).
  - `async fn load(&mut self) -> Result<KnownNetworks, StoreError>` (empty when nothing stored).
  - `async fn save(&mut self, known: &KnownNetworks) -> Result<(), StoreError>`.
  - `async fn erase(&mut self) -> Result<(), StoreError>` (`erase_all`).
  - `pub enum StoreError { Flash, Corrupt }`.
- Layout (`store_codec.rs`): one map key `0u8`; value `[version: u8 = 1][count: u8 ≤ 5]` then per entry `[ssid_len: u8][ssid][pass_len: u8][pass][security: u8]`, entries in rank order (lowest first; ranks rebuilt 1..=n on load). Max 2 + 5 × (1 + 32 + 1 + 64 + 1) = 497 bytes. Decode uses `split_first`/`get(..)` only (no indexing), re-validates every field through `Ssid::new`, `Passphrase::from_stored`, a known `Security` tag, rejects trailing bytes and duplicate SSIDs → `Corrupt`. Encode buffer lives in `Store` (no 640-byte stack array per call).

- [ ] **Step 1: Write the failing tests**
  - Codec (pure): `codec_round_trips_five_max_length_entries` (32-byte SSIDs, 64-hex passphrases, one open; exact equality of ssid, passphrase `expose()`, security, order); `codec_truncated_record_is_corrupt`; `codec_count_over_five_is_corrupt`; `codec_ssid_length_33_is_corrupt`; `codec_invalid_utf8_is_corrupt`; `codec_unknown_security_tag_is_corrupt`; `codec_duplicate_ssid_is_corrupt`; `codec_trailing_bytes_is_corrupt`; `codec_unknown_version_is_corrupt`; `codec_any_input_does_not_panic` (every byte string of length 0..=8 plus 10 000 seeded pseudo-random buffers up to 600 bytes: decode returns `Ok` or `Corrupt`).
  - Store, over `test_flash::FaultFlash` (in-RAM `NorFlash`, 4 KB erase size, 4-byte writes, `fail_after(n)` makes the n-th write or erase return an error and leave the partial word as on real flash): `store_load_fresh_flash_is_empty`; `store_save_then_load_round_trips_max_entries`; `store_save_many_times_survives_page_rollover` (200 saves over 2 pages, load equals the last); `store_power_loss_at_every_step_keeps_old_or_new_list` (for n in 0..=writes-of-one-save: fresh flash with list A saved, `fail_after(n)`, save B, reopen: load is exactly A or exactly B); `store_foreign_data_is_corrupt` (range filled with 0x5A); `store_erase_then_load_is_empty`.
- [ ] **Step 2: Run** `just test`. Expected: FAIL (no `Store`).
- [ ] **Step 3: Implement** codec and `Store` (`Value` impl for a borrowed encoded slice).
- [ ] **Step 4: Run** `just test`, `just check`, `just lint`, `just audit`. Expected: pass.
- [ ] **Step 5: Commit** `feat(wifi): store known networks in flash (t-342)`.

### Task 3: Connection session shared by the simulator and the firmware

**Files:**
- Create: `crates/theo-wifi/src/session.rs`, `session_tests.rs`

**Interfaces:**
- Consumes: Task 1 types (not the store).
- Produces:
  - `pub enum State { Offline, Connecting, Connected, WaitingForTime, WrongPassword, Unreachable }` (`WaitingForTime` is set by the firmware via `Event::TimeUnknown`/`TimeKnown`; the screen shows « Connecté » for both).
  - `pub enum Request { Scan, Connect { ssid: Ssid, passphrase: Option<Passphrase> }, Forget(Ssid), Cancel }` (`None`: the stored one, or open). `Debug` redacted.
  - `pub enum Event { ScanDone(heapless::Vec<Seen, 32>), ScanFailed, Associated, DhcpUp, AuthFailed, TimedOut, Dropped, TimeUnknown, TimeKnown, Busy(bool), Saved, SaveFailed }`.
  - `pub enum Action { StartScan, Connect { ssid: Ssid, passphrase: Passphrase, security: Security }, Disconnect, Save }`; `Debug` redacted.
  - `pub type Actions = heapless::Vec<Action, 3>;`
  - `pub enum Failure { WrongPassword, Unreachable }`.
  - `pub struct Session`: `new(known: KnownNetworks, storable: bool)`, `request(&mut self, Request) -> Actions`, `event(&mut self, Event) -> Actions`, `tick_minute(&mut self) -> Actions`, `view(&self) -> View`, `known(&self) -> &KnownNetworks`.
  - `pub struct View { pub current: Option<Ssid>, pub attempt: Option<Ssid>, pub state: State, pub scanning: bool, pub nearby: heapless::Vec<Nearby, 12>, pub rejected: heapless::Vec<Ssid, 5>, pub last_failure: Option<(Ssid, Failure)>, pub attempt_id: u32 }`. `Clone`.
- Rules:
  - Attempts are **manual** (from `Request::Connect`) or **auto** (from `choose`). Only one attempt at a time; a `Connect` while connecting or connected → `[Disconnect, Connect]`.
  - `Connect` to an SSID absent from the last scan → `[StartScan]`, the attempt is kept pending and issued on `ScanDone` if seen (else `Unreachable`). This is the serial `WIFI` path at boot.
  - `DhcpUp` (after `Associated` of the current attempt): `Connected`; manual or changed passphrase → `remember`, `Save` (or `save_pending` while `Busy(true)`, flushed as `Save` on `Busy(false)`); auto → no rank change, no save. Removes the SSID from `rejected`. Clears `last_failure`.
  - `AuthFailed` → `WrongPassword`, `last_failure = (ssid, WrongPassword)`; a stored network joins `rejected` (rank untouched); then `[StartScan]` for the fallback.
  - `TimedOut` / `ScanDone` without the target → `Unreachable`, `last_failure` set, `[StartScan]`.
  - `ScanDone` with no attempt pending and not connected → `choose(seen, rejected)`; found → auto `Connect`; none → `Offline`.
  - `ScanFailed` → `scanning = false`, state unchanged.
  - `Dropped` while connected → `Offline`, `[StartScan]`.
  - `Cancel` while connecting → `[Disconnect, StartScan]`, attempt dropped; later `Associated`/`DhcpUp`/`AuthFailed` for a dropped attempt (stale `attempt_id`) are ignored.
  - `Forget(current)` → `[Disconnect, Save, StartScan]`; `Forget(other)` → `[Save]`; `Forget(unknown)` → `[]`.
  - `last_failure` is sticky: cleared only by the next manual `Connect` or a successful connect, never by an auto attempt.
  - `tick_minute`: offline, no attempt, known non-empty → `[StartScan]`; otherwise `[]`.
  - `storable == false` (no flash): never emits `Save`.
  - `SaveFailed` → `save_pending` stays set, retried on the next `tick_minute` (at most once per minute).

- [ ] **Step 1: Write the failing tests** (each asserts the exact `Actions` and the `View` fields it touches)
  - `session_manual_connect_success_saves_and_is_connected`
  - `session_auto_connect_success_does_not_save`
  - `session_auth_failed_is_wrong_password_and_not_saved`
  - `session_auth_failed_on_known_marks_rejected_keeps_rank`
  - `session_rejected_known_is_not_chosen_again` (A rejected, B known in range → auto `Connect` B, never A)
  - `session_wrong_password_stays_visible_after_fallback_connects` (`last_failure` still `(A, WrongPassword)` once B is `Connected`)
  - `session_timeout_is_unreachable_then_reconnects_previous`
  - `session_cancel_while_connecting_disconnects_and_rescans`
  - `session_late_dhcp_after_cancel_is_ignored_and_not_saved`
  - `session_cancel_while_connected_is_noop`
  - `session_connect_while_connected_disconnects_then_connects`
  - `session_forget_current_disconnects_and_saves`
  - `session_forget_other_saves_only`
  - `session_dropped_while_connected_is_offline_and_rescans`
  - `session_connect_absent_from_scan_scans_first`
  - `session_connect_absent_after_scan_is_unreachable`
  - `session_save_while_busy_is_deferred_until_idle`
  - `session_save_failed_is_retried_on_tick`
  - `session_not_storable_never_saves`
  - `session_no_known_networks_tick_does_not_scan`
  - `session_known_but_offline_tick_scans`
  - `session_connected_tick_does_not_scan`
  - `session_connect_known_without_passphrase_uses_stored`
  - `session_connect_rejected_with_new_passphrase_replaces_on_success`
  - `session_scan_failed_clears_scanning`
  - `session_waiting_for_time_then_time_known_is_connected`
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** `Session` (split helpers into `session_rules.rs` if `session.rs` passes 500 lines).
- [ ] **Step 4: Run** `just test`, `just lint`. Expected: pass.
- [ ] **Step 5: Commit** `feat(wifi): connection session rules (t-342)`.

### Task 4: `WIFI` setup command

**Files:**
- Modify: `crates/theo-podcasts/src/setup.rs` (+ its tests file), `crates/theo-podcasts/Cargo.toml` (`theo-wifi.workspace = true`, no `store` feature)

**Interfaces:**
- Produces: `SetupCommand::Wifi { ssid: Ssid, passphrase: Passphrase }`; grammar `WIFI <ssid> <passphrase>` (keyword case as the existing commands), split at the **last** space (an SSID may hold spaces; a passphrase with spaces goes through the screen). Open networks are not settable over serial. `SetupInput` zeroes its line buffer after a `WIFI` line is parsed (accepted or not), and the invalid-line reply never echoes the line.

- [ ] **Step 1: Write the failing tests**
  - `parse_wifi_ssid_with_spaces_splits_at_last_space` (`WIFI iPhone de Papa secret123` → ssid `iPhone de Papa`, passphrase `secret123`)
  - `parse_wifi_my_net_takes_last_word_as_passphrase` (`WIFI My Net pass1234`)
  - `parse_wifi_without_passphrase_is_invalid`
  - `parse_wifi_short_passphrase_is_invalid`
  - `parse_wifi_33_byte_ssid_is_invalid`
  - `parse_wifi_max_length_line_fits` (32-byte SSID + 64-hex passphrase)
  - `setup_input_wifi_line_is_zeroed_after_parse`
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** the variant, the branch in `parse`, the wipe.
- [ ] **Step 4: Run** `just test`, `just lint`. Expected: pass.
- [ ] **Step 5: Commit** `feat(podcasts): WIFI setup command (t-342)`.

### Task 5: Contract and simulator backend

**Files:**
- Modify: `ui/pod.slint` (contract + header comment), `tools/theo-sim/Cargo.toml` (`theo-wifi`, no `store`), `tools/theo-sim/src/backend.rs` (own a `FakeWifi`; the existing network state derives from it), `tools/theo-sim/src/bind.rs` (callbacks, push), existing sim tests that use `Scenario::NoWifi` or the network timing (`backend_tests.rs`, `catalogue` tests, `ui_clock_tests.rs`, `ui_edge_tests.rs`, `bind_alarm_tests.rs`, `backend_alarm_tests.rs`)
- Create: `tools/theo-sim/src/backend_wifi.rs`, `backend_wifi_tests.rs`, `bind_wifi.rs` (`View` → Slint mapping), `bind_wifi_tests.rs`

**Interfaces:**
- Produces (in `ui/pod.slint`):
  - `export enum WifiState { offline, connecting, connected, wrong-password, unreachable }` (`WaitingForTime` maps to `connected`)
  - `export struct WifiNetwork { ssid: string, secured: bool, known: bool, rejected: bool, bars: int }`
  - `Pod` members: `in property <string> wifi-current`, `in property <string> wifi-attempt`, `in property <WifiState> wifi-state`, `in property <bool> wifi-scanning`, `in property <[WifiNetwork]> wifi-networks`, `in property <string> wifi-failed-ssid`, `in property <WifiState> wifi-failure` (sticky `last_failure`; `offline` = none), `in property <int> wifi-attempt-id`; callbacks `wifi-scan()`, `wifi-connect(string /* ssid */, string /* password, "" = stored or open */)`, `wifi-forget(string)`, `wifi-cancel()`.
  - `FakeWifi::new(scenario, clock: &dyn Fn() -> Duration)`: wraps a `Session` and an in-memory known list (`save` copies it; a test can read it). Fake air: « Maison-Box » (known, WPA2, -55), « Mamie » (WPA2, -68, times out after 20 s), « Livebox-12AB » (WPA2, -72), « Café » (open, -80), « Labo » (Enterprise, hidden), one hidden-SSID entry (dropped). Correct password of every secured network: `theo1234`; connect 3 s (`CONNECT_SECONDS`), scan 2 s. `Scenario::NoWifi`: empty air.
  - `bind_wifi::push(&View, &Pod)` (pure mapping, tested); never logs the password.
- The existing `NetworkState` of the sim follows `FakeWifi` (`connected` → online).

- [ ] **Step 1: Write the failing tests**
  - `backend_wifi_tests.rs`: `fake_wifi_boot_connects_known_maison_box`; `fake_wifi_wrong_password_is_wrong_password_and_reconnects_previous` (and `last_failure` kept); `fake_wifi_right_password_saves_livebox` (in-memory store holds it); `fake_wifi_mamie_is_unreachable_after_20_seconds` (injected clock, no sleep); `fake_wifi_no_wifi_scenario_scans_nothing`; `fake_wifi_enterprise_and_hidden_are_not_listed`; `fake_wifi_cancel_then_late_connect_is_not_saved`.
  - `bind_wifi_tests.rs`: `bind_wifi_waiting_for_time_maps_to_connected`; `bind_wifi_rejected_row_is_flagged`; `bind_wifi_last_failure_maps_to_failed_ssid`.
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** `FakeWifi`, the contract and the bind (callbacks record requests, the 250 ms tick pushes the `View`). Update the listed existing tests to the new timing.
- [ ] **Step 4: Run** `just test`, `just sim-static` (the UI still opens). Expected: pass.
- [ ] **Step 5: Commit** `feat(sim): Wi-Fi contract and fake backend (t-342)`.

### Task 6: Wi-Fi screen

Read `docs/design/README.md` first.

**Files:**
- Create: `ui/screens/wifi.slint`, `tools/theo-sim/src/ui_wifi_tests.rs`
- Modify: `ui/screens/settings.slint` (Wi-Fi row enabled, `callback wifi()`; drop line 3's `MVP: t-342`), `ui/main.slint` (`Screen.wifi`; `boot()`/`pwr()` branches; drop `t-342` from the `MVP` comment), `ui/text.slint`/`Charset` (lock, star, signal-bar glyphs if the font lacks them), `docs/design/README.md` (§5 Paramètres: the Wi-Fi screen; line 73), the sim gallery page (add the Wi-Fi screen in list, keyboard and error states), `tools/theo-sim/src/ui_settings_tests.rs` (row now enabled), `tools/theo-sim/src/bind_keyboard.rs` (extract the shared `theo_text::accepts` edit helper)

**Interfaces:**
- Consumes: Task 5 contract; `Keyboard` (ADR-0049).
- Produces: `export component Wifi { in property <bool> wide; callback back(); public function boot(); public function pwr(); }`. Internal mode: `list` or `password` (keyboard, `secret: true`, title = the SSID).
- Behaviour: opening calls `Pod.wifi-scan()`; current card shows `wifi-current` and the state copy; « Réseaux à proximité » with a rescan button and « Recherche… »; rows 80 px, scroll by touch; a row whose SSID is `wifi-failed-ssid` shows the failure copy in corail; tap known (not rejected) → `wifi-connect(ssid, "")`; tap unknown secured or rejected → keyboard (`reset()`, empty); tap open → connect; « Oublier » (≥ 48 px) on known rows and the current card; keyboard OK → `wifi-connect(ssid, text)`, back to the list. When `wifi-failure` becomes `wrong-password` for the SSID the child typed while the screen is open → keyboard reopens, `reset()`, then `text` set back to the kept password. PWR or back while `connecting` → `wifi-cancel()`; PWR on the keyboard → list; PWR on the list → Paramètres; leaving the screen clears the password text and cancels a pending attempt.

- [ ] **Step 1: Write the failing UI tests** (`ui_wifi_tests.rs`, find elements as `ui_keyboard_tests.rs` does)
  - `wifi_settings_row_opens_wifi_screen_and_scans`
  - `wifi_tap_unknown_secured_opens_keyboard_with_ssid_title`
  - `wifi_tap_known_connects_without_keyboard`
  - `wifi_wrong_password_reopens_keyboard_with_text_kept`
  - `wifi_wrong_password_copy_stays_after_fallback_connects`
  - `wifi_pwr_while_connecting_cancels`
  - `wifi_leaving_screen_drops_password`
  - `wifi_forget_known_row_calls_forget`
  - `wifi_no_networks_shows_aucun_reseau_trouve`
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3: Implement** the screen and the navigation.
- [ ] **Step 4: Run** `just test`, `just sim-static` portrait and landscape; screenshots into `docs/design/screens/` (`wifi-*.png`).
- [ ] **Step 5: Commit** `feat(ui): Wi-Fi screen (t-342)`.

### Task 7: Flash binding in the firmware

**Files:**
- Create: `src/device/wifi_store.rs`; `partitions.csv` and `espflash.toml` only if Task 0 found no usable `nvs`
- Modify: `Cargo.toml` (root: `esp-storage`, `embassy-embedded-hal`, `theo-wifi` with `store`), `src/device/mod.rs`

**Interfaces:**
- Produces:
  - `pub type Flash = embassy_embedded_hal::adapter::BlockingAsync<esp_storage::FlashStorage<'static>>;`
  - `pub struct Region { store: theo_wifi::Store<Flash> }` with `load`, `save`, `erase` forwarding.
  - `pub fn open(flash: esp_hal::peripherals::FLASH<'static>) -> Option<Region>`: reads the table with `esp_bootloader_esp_idf::partitions::read_partition_table`, finds `data/nvs`, checks it is page-aligned and ≥ 2 pages, wraps `FlashStorage::new(flash).multicore_auto_park()`; logs `wifi: credential store at 0x…, N KB` or `wifi: no nvs partition; networks not stored` and returns `None`.
  - `pub async fn load_or_reset(region: &mut Region) -> KnownNetworks`: `Corrupt` → `erase`, log `wifi: credential store corrupt; erased`, empty list; `Flash` → log, empty list.

- [ ] **Step 1:** Implement `open` and `load_or_reset`, with the nvs range from Task 0's findings.
- [ ] **Step 2: Run** `just check`, `just lint`, `just build`, `just audit`. Expected: pass.
- [ ] **Step 3: Commit** `feat(device): credential store on the nvs partition (t-342)`.

(The `Corrupt` → erase → empty path is covered on the host by Task 2's codec tests and Task 3's `session_not_storable_never_saves`; `load_or_reset` is a thin match.)

### Task 8: Radio from boot

**Files:**
- Modify: `src/device/network.rs` (`start` split: controller and stack built at boot, no `Recover`, no `Clock`; the catalogue loop waits for `Recover` and the clock and runs only while connected), `Justfile` (drop the `local-network` gating from `stack-watch`, `build-network`, `network-map`; `frame-check` builds a plain release image)
- Create: `src/device/network/catalogue.rs` if the split pushes `network.rs` past 500 lines

**Interfaces:**
- Produces: `network::start(spawner, radio, flash)` spawns the radio task at boot; `network::catalogue_ready()` (signal raised on `DhcpUp` and the trusted time, lowered on link down); the catalogue loop (sync, covers, downloads) awaits it with `with_timeout`-bounded selects as today.

- [ ] **Step 1:** Implement the split with the radio idle (no known network → radio off until a scan request).
- [ ] **Step 2: Run** `just fmt`, `check`, `lint`, `test`, `build`, `test-catalogue-bounds`, `frame-check`. Expected: pass; frame-check within its bounds.
- [ ] **Step 3: Commit** `refactor(network): start the radio from boot (t-342)`.

### Task 9: Request loop and esp-radio mapping

**Files:**
- Create: `src/device/network/wifi.rs` (request queue, `View` snapshot, the `Session` loop), `crates/theo-wifi/src/radio.rs` + `radio_tests.rs` (pure mappings)
- Modify: `src/device/network.rs` (hand over to `wifi.rs`)

**Interfaces:**
- Consumes: `Session` (Task 3), `wifi_store` (Task 7), the split (Task 8).
- Produces:
  - In `theo-wifi::radio` (host-tested): `pub fn security(auth: AuthTag) -> Security` over a local `AuthTag` enum mirroring esp-radio's `AuthMethod` (open → `Open`; WPA2 → `Wpa2`; WPA/WPA2 → `Wpa2`; WPA2/WPA3 → `Wpa2Wpa3`; WPA3 → `Wpa3`; WPA, WEP, WAPI, Enterprise, unknown → `Unsupported`); `pub fn disconnect_failure(reason: u16) -> Failure` (Task 0's wrong-password reasons → `WrongPassword`, else `Unreachable`); `pub fn scan_results(raw) -> heapless::Vec<Seen, 32>` (drops empty and non-UTF-8 SSIDs, keeps the 32 strongest).
  - `network::wifi::request(Request)`: non-blocking push into a `Channel<_, Request, 4>`; when full, the oldest `Scan` is dropped first, never a `Cancel`/`Forget`.
  - `network::wifi::view() -> View`: copy under a critical-section mutex (read by the 250 ms tick).
  - Loop: `select(request, radio event, minute tick)`. Before `scan_async`/`connect_async`/`disconnect_async`, abort the running job (existing `Abort` path; ADR-0029 resumes) and await its end with `with_timeout`. Scan bounded at 10 s (timeout → `ScanFailed`). Network switch: `disconnect_async`, wait for link down on the stack (bounded 5 s) before `connect_async`, so DHCP cannot return the previous lease. `Busy` events from the player and the download job. `Save` → `Region::save` → `Saved`/`SaveFailed`.
- No password in any log line, including `LinkState` and the request queue.

- [ ] **Step 1: Write the failing tests** (`radio_tests.rs`): `radio_security_maps_every_auth_tag` (table over all tags with exact results); `radio_wrong_password_reasons_are_wrong_password` (table from Task 0); `radio_other_reasons_are_unreachable`; `radio_scan_results_drop_hidden_and_invalid_utf8`; `radio_scan_results_keep_32_strongest`.
- [ ] **Step 2: Run** `just test`. Expected: FAIL.
- [ ] **Step 3:** Implement `radio.rs` and `wifi.rs`.
- [ ] **Step 4: Run** `just fmt`, `check`, `lint`, `test`, `build`, `frame-check`. Expected: pass.
- [ ] **Step 5: Commit** `feat(network): choose and remember Wi-Fi networks on the device (t-342)`.

### Task 10: Pod binding and one network state

**Files:**
- Create: `src/wifi_ui.rs` (keeps the binding out of `pod.rs`)
- Modify: `src/pod.rs` (call `wifi_ui::push` from the 250 ms tick, register callbacks), `src/podcasts.rs` (`SetupCommand::Wifi` → `wifi::request(Connect)`; the exhaustive match at 53-92), `src/device/network.rs` (`status()`/`link()` derived from `wifi::view()`: `WaitingForTime` → the existing "waiting for the time" status; update the `STATUS` codes and their fallback text), `src/device/library.rs` only if `Link` users need it

**Interfaces:**
- Consumes: `network::wifi::{request, view}` (Task 9), Task 5 contract.
- Produces: the banner (`set_network`) and the Wi-Fi screen both read `wifi::view()`; `link()` → `Link::Online` for `Connected` and `WaitingForTime`.

- [ ] **Step 1:** Implement.
- [ ] **Step 2: Run** `just fmt`, `check`, `lint`, `test`, `build`, `frame-check`. Expected: pass.
- [ ] **Step 3: Commit** `feat(pod): bind the Wi-Fi screen to the network task (t-342)`.

### Task 11: Remove compiled credentials, ADR, docs

**Files:**
- Delete: `config/wifi.example.toml`, the Wi-Fi part of `build.rs` (the whole file if nothing else remains)
- Modify: `Cargo.toml` (`local-network` feature and every `#[cfg(feature = "local-network")]`), `Justfile` (lines 22, 39, 51, 58-67, 229: `THEO_WIFI_CONFIG`, `--features local-network`), `.gitignore:8`, `README.md:284-285` (Wi-Fi setup: screen or `WIFI <ssid> <password>` over USB), `docs/adr/0018…:95-96` (superseded note), `docs/radio-france-feasibility.md:215`, `docs/agents/calibration-sd-logging.md` and `AGENTS.md` (frame-check no longer leaves a placeholder-credential image), `ui/pod.slint` header
- Create: `docs/adr/00NN-store-wifi-networks-in-the-internal-flash.md`, entry in `docs/adr/README.md`

**ADR content:** context (compiled credentials; the child picks networks); decision (nvs partition, `sequential-storage`, one key with the whole list, 5 entries, stored after DHCP, plaintext, security class stored against evil twins); rejected: SD/redb, `esp-nvs`, compiled fallback/dev seed; consequences (USB flash dump reveals passwords; `erase-flash` forgets networks; radio independent of SD and clock; Task 0's second-core and wrong-password findings; `WIFI` serial command; contract additions `wifi-attempt`, `wifi-cancel`, `rejected`, `wifi-failure`).

- [ ] **Step 1:** `git grep -n "THEO_WIFI\|local-network\|wifi.local\|wifi.example\|t-342"` → remove or update every hit (keep `t-342` only in commit-free docs that describe this work).
- [ ] **Step 2:** Write the ADR and doc updates.
- [ ] **Step 3: Run** `just fmt`, `check`, `test`, `lint`, `build`, `audit`, `frame-check`. Expected: pass; `git grep THEO_WIFI` empty.
- [ ] **Step 4: Commit** `feat(network)!: drop compiled Wi-Fi credentials (t-342)` with a `BREAKING CHANGE:` footer (dev boards must be set up on screen or with `WIFI`).

### Hardware check (needs the user's explicit go to flash)

Not run by the agent without permission. Flash, then over USB `WIFI <ssid> <password>`, `TIME …`; check: boot log (store range, connect, store); screen flow (wrong password with a fallback network, cancel, forget current); switch A → B (no stale lease); scan during a download with playback (no panic, no underrun); reboot reconnecting without USB; erase the nvs range with junk and reboot (empty list, log line).
