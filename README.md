# Theo Pod

Rust `no_std` firmware targeting the Waveshare ESP32-S3-Touch-AMOLED-1.8 V2.

## Hardware

The V2 board has a 368 × 448 AMOLED display driven by the CO5300 and a CST820
touch controller, using QSPI for the display and I²C for touch. Its other
onboard hardware includes an AXP2101 PMU, PCF85063 RTC, QMI8658 IMU, ES8311
audio codec, and microSD card slot.

This firmware targets the V2 hardware. The display is implemented: the
CO5300 is driven over QSPI and its rails are cycled through the TCA9554 I/O
expander. Slint renders into a framebuffer in PSRAM and only the dirty rows
are sent to the panel by async DMA. The BOOT button (GPIO0) is forwarded to
the UI as the Return key; holding it for 2 s stops the pod (panel asleep
and unpowered, touch and IMU parked, ESP32-S3 in deep sleep) and the next
press starts it again (ADR-0008).
Touches on the CST820 (I²C 0x15, interrupt on GPIO21) reach the UI as
pointer events. The QMI8658 accelerometer (I²C 0x6B or 0x6A)
turns the view in four orientations (ADR-0006). The pin assignments live in
`src/device/mod.rs`. Audio and the other peripherals are not implemented yet. Refer to the
[Waveshare ESP32-S3-Touch-AMOLED-1.8 documentation](https://docs.waveshare.com/ESP32-S3-Touch-AMOLED-1.8)
for the V2 pinout and hardware resources.

## Layout

- `src/main.rs`: Slint event loop; talks to the board only through the
  `device` module and `theo-drivers` types.
- `src/input.rs`: the BOOT button (and its long-press stop), touch and
  orientation tasks, and the channels and signals between them and the
  event loop.
- `src/device/`: everything specific to the ESP32-S3 and this board (chip
  runtime, heaps and PSRAM, logger, pins, panel geometry, esp-hal QSPI DMA
  transport, BOOT button and deep sleep, shared async I2C bus, touch
  controller, IMU and its measured axis map); `restart.rs` holds the main
  watchdog and its reboot cap, the start-cause log and the display reboot
  count, `expander.rs` the shared TCA9554 and the touch controller,
  `i2c_bus.rs` the shared I2C bus (freed at every start), `sleep.rs` deep
  sleep.
- `src/slint_backend.rs`: Slint platform and framebuffer rendering.
- `crates/theo-drivers/`: HAL-independent drivers (CO5300, TCA9554, CST820,
  QMI8658, AXP2101, panel power-up/down, button and long press, `Panel`,
  `QspiBus`/`FrameBus`, framebuffer flushing) and the view-orientation logic,
  unit-tested on the host. See its `ARCHITECTURE.md`.
- `crates/theo-frame-dump/`: `no_std` text format for dumping the framebuffer
  over the serial log (firmware writer, host parser).
- `crates/theo-storage/`: `no_std` bounded log buffering, filtering and
  rotation policy, LittleFS sector backing and owned-sector mailboxes, plus the
  redb storage backend over the database region; host-tested by `just test`.
- `crates/theo-stack-watch/`: `no_std` stack paint geometry and high-water
  tracking behind `just stack-watch`; host-tested by `just test`.
- `tools/frame-png/`: host tool turning a dump in a serial log into a PNG.
- `tools/passive-monitor.py`: serial log recorder (macOS, `python3`) that
  does not reset the chip and follows it across deep-sleep wakes
  (`just monitor-passive`).
- `docs/adr/`: architecture decision records.

## Setup

```sh
just install
```

The Cargo configuration in `.cargo/config.toml` automatically provides the
paths required by the ESP toolchain. No `export-esp.sh` is needed.

## Build and flash

```sh
just check
just test                          # host unit tests (drivers, frame dump, frame-png)
just lint                          # clippy on the firmware and host crates
just miri                          # driver tests under Miri (nightly + miri component)
just audit                         # advisories, licenses, sources (cargo install cargo-deny)
just build
just flash                         # automatically detect the port
just flash /dev/cu.usbmodemXXXX   # specify the port
just monitor /dev/cu.usbmodemXXXX
just run /dev/cu.usbmodemXXXX     # flash and start the serial monitor
just flash-monitor                 # flash, reset, then start the monitor
```

The firmware renders the Slint UI from `ui/main.slint` on the AMOLED display.
It logs heap usage (internal RAM and PSRAM) at start-up and after the first
frame. Normal build/flash recipes set `ESP_LOG=info`; direct Cargo builds
must set it explicitly. Module filters such as `info,theo_pod::input=debug`
are supported by the dual serial/SD logger.

## Persistent logs

An inserted LittleFS microSD is mounted at boot over SPI3 on the V2 board.
The public pure Rust `littlefs-rust` API runs on core 1; the non-Send async SD
and I2C peripherals remain on core 0, reached through bounded owned-sector
messages. A 32 KiB internal stack is reserved for core 1.
The logger captures events from startup and appends level, target and message
to `/theo.log`. Every second a dedicated async task drains a 4 KiB queue;
producers never await filesystem I/O. Records larger than 1 KiB and oldest
queued lines on overflow are dropped and counted. Serial diagnostics remain
available independently of the card.

The active file rotates at 128 KiB into `/theo.1.log` (one previous file is
retained). Each batch is closed and synced. A controlled stop requests a final
flush before deep sleep; a sudden reset can lose the current in-memory batch.
Startup identification/mount waits are bounded at 3 s/2 s, and each write
batch at 500 ms. Mount also runs LittleFS's deferred maintenance so the first
append does not pay for it, and a 32-sector read cache (about 16.5 KiB of
PSRAM) absorbs repeated metadata reads (ADR-0019). On a v3 card the
log volume is separate from media, so that maintenance no longer grows with
stored podcasts (ADR-0020); a legacy whole-card volume is unchanged. A card/write/sync error or timeout disables SD logging until
the next boot, preserves the unwritten batch in RAM, and leaves the UI and
serial logging running. Reinsertion takes effect after reboot.

`just flash-log target/serial.log` captures normal firmware logs from boot.
`just sd-check full`, `readonly`, `removed`, `timeout` or `absent` builds a diagnostic
firmware that injects the corresponding failure without filling or
reformatting the card (`absent` simulates identification without a response).
Diagnostics report worker operation times, sampled core-1 stack margin and
per-request sector counters (reads, writes, syncs, I/O time, hottest sector);
this sample is not an exhaustive stack high-water measurement. `just sd-check rotate` exercises the real rotation
path using isolated `sdtest2.log`/`sdtest2.1` fixtures; it refuses existing fixture
files and leaves the generated files for inspection. `just sd-check stress`
appends to the same fixtures whenever the storage task is idle, so a
physical power cut or card removal lands on an active write; it injects no
fault, writes almost continuously (card wear) and makes `rotate` refuse until
the fixtures are removed. `just sd-sleep-check`
performs three actual deep-sleep/timer-wake cycles with a passive monitor.
Restore normal firmware with `just flash` after diagnostic tests.

### Initial card provisioning

Boot never formats media. Existing FAT cards will report a mount failure and
leave the UI and serial logs available. Back up and unmount a card before
explicit provisioning: this replaces its filesystem and uses the whole card,
starting at byte zero. Use its exact capacity in 512-byte sectors:

```sh
just sd-format /dev/rdiskN EXACT_SECTOR_COUNT
```

When the card stays inside the board, use the explicit provisioning firmware:

```sh
just sd-provision target/sd-provision.log /dev/cu.usbmodem101
# After "formatted LittleFS", stop the monitor and restore normal firmware:
just flash-log target/serial.log /dev/cu.usbmodem101
```

Provisioning requires both its dedicated feature and `THEO_SD_PROVISION=format`,
set only by that recipe. It preserves an already mountable LittleFS and refuses
to format after an I/O error. Normal firmware never formats the card.

For an existing sized image, `just sd-format /path/card.img` derives capacity
from the file length. Both firmware and formatter use 4096-byte blocks,
512-byte reads/programs, a 4096-byte cache and 128-byte allocator lookahead.
The firmware does not expose the volume as FAT to a desktop.

Software tests cover reboot/reopen, rotation, sector tears, failed sync and
cross-thread cancellation. These do not replace board validation; the earlier
[SD validation matrix](docs/sd-validation.md) describes the previous FAT build.
Upstream aliasing fixes in [PR #12](https://github.com/PhotomancerArt/littlefs-rust/pull/12)
are still pending: the requested main dependency is locked to `732d038b`.
See [ADR-0012](docs/adr/0012-use-the-safe-littlefs-rust-api.md).

## Podcast storage groundwork

`theo-storage` provides `RegionBackend`, a redb storage backend over the
64 MiB database region of a v3 card. Two alternating CRC-protected length
records make each commit durable; a failed or cancelled operation disables the
backend until reboot. See
[ADR-0022](docs/adr/0022-store-the-podcast-catalogue-in-redb.md).

The firmware opens the catalogue at mount on a provisioned v3 card and never
formats it. Radio France
subscription commands, feed synchronization, downloads and space reclamation
remain planned in [the implementation plan](docs/superpowers/plans/2026-10-29-radio-france.md).
It does not establish physical power-loss safety for consumer SD cards or FAT
metadata; this still needs board validation. No wiring or audio playback is added.

## Seeing what the firmware renders

```sh
just flash-dump      # flash with the `frame-dump` feature, record the log from boot
                     # (Ctrl-C after `theo-frame-end`)
just frame-png       # target/frame.log -> target/frame.png
just monitor-log     # record later dumps (one after each BOOT press)
```

`just monitor-log` resets the chip when it connects. To follow the board
across a stop and wake without resetting it, use `just monitor-passive`
(`tools/passive-monitor.py`: macOS, needs `python3`, standard library
only).

## Commits and releases

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/) for
commit messages and PR titles: `feat(display): add brightness control`,
`fix(storage): handle a full card`, or `ci: update release tooling`.
Accepted types are `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`,
`build`, `ci`, `chore`, and `revert`. Mark incompatible changes with `!` before
the colon, or a `BREAKING CHANGE:` footer. Features and fixes drive automatic
versioning; while below 1.0, release-plz follows Cargo's pre-1.0 SemVer rules.

Use **squash merge**, keeping the validated PR title as the resulting commit
subject. Configure GitHub's default squash commit message to use the PR title,
disable other merge methods, and require `Conventional PR title` and
`Cargo audit` in the `main` branch rules. These repository settings must be
enabled by a maintainer; workflow files alone do not enforce merge rules.

On pushes to `main`, the release workflow runs a fresh cargo audit, then
release-plz maintains a PR containing the next firmware version and
`CHANGELOG.md`. Review that PR and squash merge it to create a `vX.Y.Z` tag and
a GitHub release whose notes come from git-cliff. Workspace package versions
are synchronized; only `theo-pod` creates a tag and release. Notes include the
drivers, storage and host tools, including changes confined to a component.
There is no crates.io
publication and no registry token is needed. The first release uses the
manifest version if no release tag exists. Releases currently contain source
archives and notes; compiled firmware binaries are not attached.

### GitHub setup

In **Settings → Actions → General**, allow GitHub Actions to create pull
requests. For automatic checks on generated release PRs, add a fine-grained
PAT as the repository secret `RELEASE_PLZ_TOKEN`, restricted to this repository
with **Contents: read/write** and **Pull requests: read/write**. The token's
owner must have write access. Otherwise the workflow falls back to
`GITHUB_TOKEN`: it can open the PR, but GitHub will not automatically run its
PR checks; manually close and reopen that PR to trigger checks before merging.
See the [release-plz token documentation](https://release-plz.dev/docs/github/token).

The release workflow runs only on `darti/theopod`'s `main` branch, including
manual dispatch. Audit also runs on PRs and every Monday. A security failure
blocks both release publication and release PR updates until addressed.

For local previews and the same security check:

```sh
cargo +stable install git-cliff cargo-audit --locked
just changelog
just security-audit
```

`just audit` continues to run cargo-deny for advisories, licenses and sources.
See [ADR-0013](docs/adr/0013-automate-github-firmware-releases.md).

## License

The source code is licensed under either of
[Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT),
at your option.

The firmware image also links [Slint](https://slint.dev), which is licensed
under GPL-3.0-only, its royalty-free license, or a commercial license. The
royalty-free license does not cover embedded systems, so a distributed
firmware image must comply with the GPL-3.0 (this source is compatible with
it) unless a Slint commercial license applies.

### Database recovery checks

The redb backend's crash sweeps (a power cut at every sector write, with and
without torn sectors) run in the default host suite; the sector-count bound
tests run in release only. None accesses the board. The layout descriptor API
is recorded in
[ADR-0015](docs/adr/0015-correct-ekv-publication-and-describe-sd-regions.md);
existing whole-card cards remain log-only; podcast activation requires a separately prepared image.

### Podcast catalogue foundation

`theo-podcasts` contains the host-tested Radio France catalogue: stable local
identities, read/audio state, bounded records and paged scans. Marking read
preserves available audio; reclaimed read episodes are not automatically queued.
The crate also streams Radio France RSS history, reconciles duplicate/changed
episodes and persists validators only after every page succeeds. It also defines restart-only audio downloads, durable publication/recovery and
pressure-only reclamation of read, inactive files. The firmware now connects this catalogue to the shared storage owner and the selected verified HTTPS transport. See
[ADR-0017](docs/adr/0017-store-bounded-podcast-identity-and-state.md).

Normal `just test` retains real-file sync/reopen
coverage. `just check`/`just lint` also check the standalone crate for Xtensa.


### Local Radio France setup

The firmware embeds no Wi-Fi credentials: every image, released or local,
starts with no known network. Pick one in Paramètres › Wi-Fi and type its
password on the keyboard, or send `WIFI <ssid> <password>` over the USB setup
channel (uppercase `WIFI`, split at the last space: the SSID may hold spaces,
the password may not). The USB command cannot join an open network: it
refuses an empty password; join open networks from the screen. A network is
stored, at most 5, in the internal flash's `nvs` partition once it associates
and gets an address; `erase-flash` forgets them, a normal reflash keeps them.
Passwords are stored in plaintext: a USB flash dump reveals them
([ADR-0051](docs/adr/0051-store-wifi-networks-in-the-internal-flash.md)).
The radio joins without the clock; sync, covers and downloads still wait for
the trusted time (`TIME` over USB).

Podcasts require a versioned card layout (v3), made only by `just
prepare-image` or `just sd-provision-v3` below. Existing whole-card LittleFS
cards keep their logs and stay podcast-offline until explicitly provisioned.
Boot never formats, partitions or migrates them. `just prepare-image NEW_PATH EXACT_CARD_SECTORS`
creates a **new regular host image**, writes an empty redb length record for the 64 MiB database region and a
16 MiB log-only LittleFS, leaves the rest as raw 1 MiB media units, syncs the
stores, then publishes immutable v3 descriptors (ADR-0020, ADR-0022).
It refuses every existing destination, including device paths and symlinks.
This command does not install an image onto a card. Installing one is a separate
destructive action requiring explicit authorization and an exact capacity match.

To give a card inside the board the v3 layout, use the explicit provisioning
firmware with the card's exact sector count and identity, both printed at boot
("microSD capacity: N blocks", "microSD card id: ID"). It **erases the card**,
including a whole-card LittleFS and its logs, or an obsolete v1/v2 layout. It
does nothing on any other card, on a card already on v3 whose catalogue boot
can open, or on a card with an unknown or damaged descriptor. A v3 card whose
catalogue is corrupt, or is refused for an unknown schema (including one written by newer firmware) or a missing table
(podcasts offline), is erased and provisioned again. A malformed value fails
the build (ADR-0021, ADR-0022):

```sh
just sd-provision-v3 122265600 1b1234abcd target/sd-provision-v3.log /dev/cu.usbmodem101
# After "SD v3 provisioning done", stop the monitor and restore normal firmware:
just flash-log target/serial.log /dev/cu.usbmodem101
```

Do not reattach a monitor during the run: espflash resets the chip. An
interrupted run leaves a blank card; run the recipe again.

After every boot or deep-sleep wake, supply current UTC through the existing
USB Serial/JTAG connection. The local, newline-terminated setup commands are:

- `TIME <unix-seconds>`: current trusted UTC from the connected host. Trust lasts
  at most24h of this powered session. Build dates, card timestamps, HTTP dates
  and unauthenticated network time never bootstrap TLS trust.
- `FOLLOW https://rss-rf.aerion.me/rss/<show-uuid>`: persist a Radio France follow
  before requesting its full available history. Other feed providers are rejected.
- `UNFOLLOW <local-show-id>`: stop following a show; it leaves the library at
  once, and its episodes, audio and cover are deleted in background steps.
- `ERASE`: delete every downloaded episode and mark every episode read, in
  background steps; episodes published later download as usual. Playback or
  a download in progress delays it until it ends.
- `READ <local-episode-id>`: persist read state; available audio stays available.
- `SYNC`: reconcile followed shows now. Reconnects and six hours awake also
  trigger sync; there is only one network transfer at a time.
- `RETRY`: explicitly retry network/capacity work. `STATUS` prints its phase.

The receive loop is bounded and accepts no credential or remote setup commands.
HTTPS validates the permitted host, pinned publisher root, chain, certificate
validity and handshake signature. Every redirect is revalidated; at most five
hops are accepted. TLS rejection waits for corrected time or an explicit retry;
there is no plaintext or unchecked-TLS fallback. Transient failures back off
30s,2min,10min,1h with jitter and honor a longer bounded numeric Retry-After.

Audio downloads restart interrupted files and publish only completely framed,
synced bodies. Storage reserves the greater of16MiB and1% of the media region.
Only a download needing capacity reclaims the oldest eligible read audio;
unread files and read tombstones remain protected. Capacity waits resume on
mark-read or explicit retry, rather than polling downloads on every tick.
Playback and a subscription/player UI remain future work.

Podcast audio is stored in raw 1 MiB allocation units owned by catalogue
extent records, not in a filesystem, so per-chunk storage cost does not depend
on how much is stored (ADR-0020). A known-length download reserves its units
up front; an episode larger than the media region is marked missing, not retried. Storage owns the sole log LittleFS mount and catalogue on core1. Commands and audio
chunks cross cores as bounded owned messages; log and data admissions alternate.
Recovery proceeds one bounded scan or identity repair per admission. A log
or podcast storage failure disables only its own scope until reboot;
card/bus faults and caller-side cancellation disable both. Sleep closes network
work and bounds its combined stop/final-log-flush handshake to1.2s. Physical SD
power-loss guarantees, radio/crypto latency, memory peaks and throughput still
require separately authorized hardware tests; no hardware action is part of
these host/compile checks. See [ADR-0018](docs/adr/0018-integrate-podcast-background-services.md).

Verification: `just fmt`, `just check`, `just test`, `just lint`, `just audit`,
`just build` and `just frame-check`.
`just test` also runs the new-image tool's tests. Database recovery checks are described above.
