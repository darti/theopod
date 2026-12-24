# Architecture decision records

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-split-hal-independent-drivers-from-device-code.md) | Split HAL-independent drivers from device code | Accepted |
| [0002](0002-define-a-local-qspibus-trait.md) | Define a local QspiBus trait | Accepted |
| [0003](0003-enable-esp-hal-unstable-and-pin-its-minor-version.md) | Enable esp-hal `unstable` and pin its minor version | Accepted |
| [0004](0004-render-into-a-psram-framebuffer-sent-by-async-dma.md) | Render into a PSRAM framebuffer sent by async DMA | Accepted |
| [0005](0005-share-an-async-i2c-bus-owned-by-board.md) | Share an async I2C bus owned by Board | Accepted; amended by ADR-0073 |
| [0006](0006-rotate-the-view-in-software-from-the-accelerometer.md) | Rotate the view in software from the accelerometer | Accepted |
| [0007](0007-keep-regression-tests-inline-tagged-by-task.md) | Keep regression tests inline, tagged by task | Accepted |
| [0008](0008-stop-with-a-boot-long-press-into-deep-sleep.md) | Stop with a BOOT long press into deep sleep | Accepted; amended by ADR-0035 and ADR-0039 |
| [0009](0009-feed-the-main-watchdog-from-the-ui-loop.md) | Feed the main watchdog from the UI loop | Accepted |
| [0010](0010-microsd-over-sdmmc.md) | Use the onboard microSD over SPI | Accepted |
| [0011](0011-adapt-ekv-to-sector-storage-with-copy-on-write-pages.md) | Adapt EKV to sector storage with copy-on-write pages | Superseded by ADR-0022 |
| [0012](0012-use-the-safe-littlefs-rust-api.md) | Use the safe littlefs-rust API for SD files | Implemented; hardware validation pending; SD HAL ownership amended by ADR-0023 |
| [0013](0013-automate-github-firmware-releases.md) | Automate GitHub firmware releases | Accepted |
| [0014](0014-gate-podcast-persistence-on-recovery.md) | Gate podcast persistence on interruption recovery | Recovery corrected by ADR-0015; integration gate remains |
| [0015](0015-correct-ekv-publication-and-describe-sd-regions.md) | Correct EKV publication and describe checked SD regions | Local correction and descriptor API accepted; ekv parts amended by ADR-0022 |
| [0016](0016-prove-shared-storage-and-linked-network-feasibility.md) | Prove shared storage and linked network feasibility | Software feasibility verified; firmware activation pending; audio authorities amended by ADR-0033 |
| [0017](0017-store-bounded-podcast-identity-and-state.md) | Store bounded podcast identity and local state in EKV | Host catalogue implemented; ekv storage amended by ADR-0022, restart-only downloads by ADR-0029 |
| [0018](0018-integrate-podcast-background-services.md) | Integrate bounded podcast background services | Implemented in software; hardware validation pending; SD HAL ownership amended by ADR-0023, audio authorities by ADR-0033, Wi-Fi credentials by ADR-0051, time trust by ADR-0062 |
| [0019](0019-prepare-littlefs-at-mount-and-cache-sector-reads.md) | Prepare LittleFS at mount and cache sector reads | Implemented; board-verified on a log-only volume |
| [0020](0020-store-media-in-raw-allocation-units.md) | Store media in raw allocation units and isolate failures per scope | Implemented in software; hardware validation pending |
| [0021](0021-provision-layout-v2-on-the-device.md) | Provision layout v2 on the device | Amended by ADR-0022 (layout v3) |
| [0022](0022-store-the-podcast-catalogue-in-redb.md) | Store the podcast catalogue in redb | Accepted |
| [0023](0023-drive-the-microsd-from-the-storage-core.md) | Drive the microSD from the storage core | Accepted |
| [0024](0024-run-tls-aes-gcm-on-the-aes-peripheral.md) | Run TLS AES-GCM on the AES peripheral | Accepted |
| [0025](0025-run-the-cpu-at-240-mhz.md) | Run the CPU at 240 MHz and build for speed | Accepted |
| [0026](0026-decode-podcast-audio-on-the-storage-core.md) | Decode podcast audio on the storage core and output it through I2S DMA | Proposed |
| [0027](0027-heal-the-wifi-tx-in-flight-count.md) | Heal the Wi-Fi TX in-flight count and disable AMPDU RX | Accepted |
| [0028](0028-fuzz-and-patch-opencore-aacdec-on-the-host.md) | Fuzz opencore-aacdec on the host and patch what it finds | Accepted |
| [0029](0029-resume-interrupted-audio-downloads-within-a-boot.md) | Resume interrupted audio downloads within a boot | Accepted; amends ADR-0017 |
| [0030](0030-prune-episodes-before-the-catalogue-fills.md) | Prune episodes before the catalogue fills | Accepted |
| [0031](0031-collect-tombstones-after-a-complete-sync.md) | Collect tombstones after a complete sync | Accepted |
| [0032](0032-prune-from-the-largest-subscription.md) | Prune from the largest subscription | Accepted; amends ADR-0030 |
| [0033](0033-trust-the-proxycast-audio-origin.md) | Trust the proxycast audio origin | Accepted; amends ADR-0016 and ADR-0018 |
| [0034](0034-simulate-the-ui-on-the-host.md) | Simulate the UI on the host | Accepted; amended by ADR-0061 |
| [0035](0035-poll-the-pmic-and-wake-on-the-rtc-timer.md) | Poll the PMIC and wake on the RTC timer | Accepted; board checks pending; amends ADR-0008; RTC for TLS amended by ADR-0062 |
| [0036](0036-compute-the-alarm-in-a-pure-crate.md) | Compute the alarm in a pure crate | Accepted |
| [0037](0037-ui-design-system-for-the-software-renderer.md) | UI design system for the software renderer | Accepted; amended by ADR-0043, ADR-0044 |
| [0038](0038-name-the-fault-that-takes-podcasts-offline.md) | Name the fault that takes podcasts offline | Accepted; board check pending |
| [0039](0039-navigate-the-ui-with-boot-and-pwr.md) | Navigate the UI with BOOT and PWR | Accepted; amends ADR-0008 |
| [0040](0040-mirror-the-catalogue-for-the-ui.md) | Mirror the catalogue for the UI | Accepted; board check pending |
| [0041](0041-index-each-shows-episodes.md) | Index each show's episodes | Accepted; board check pending; amended by ADR-0042 |
| [0042](0042-group-a-shows-episodes-by-year-and-month.md) | Group a show's episodes by year and month | Accepted; board check pending (t-301); amends ADR-0039; amended by ADR-0044 |
| [0043](0043-enlarge-the-touch-targets.md) | Enlarge the touch targets | Accepted; amends ADR-0037 |
| [0044](0044-coral-marks-what-needs-attention.md) | Coral marks what needs attention | Accepted; amends ADR-0037, ADR-0042 |
| [0045](0045-fetch-show-covers.md) | Fetch show covers | Accepted |
| [0046](0046-tell-the-ui-the-alarm-edge-cases.md) | Tell the UI the alarm edge cases | Accepted; firmware sources pending (t-261, t-273) |
| [0047](0047-copy-a-day-to-the-school-days-in-the-backend.md) | Copy a day to the school days in the backend | Accepted; firmware binding pending (t-273) |
| [0048](0048-wake-rows-carry-their-show-and-download.md) | Wake rows carry their show and download | Accepted; firmware source pending (t-273) |
| [0049](0049-on-screen-keyboard-contract.md) | On-screen keyboard contract | Accepted; used by the firmware Wi-Fi screen (ADR-0051); grid and pages superseded by ADR-0054, typed / erased contract by ADR-0056 |
| [0050](0050-the-contract-carries-the-wall-clock.md) | The contract carries the wall clock | Accepted; firmware source pending (t-233) |
| [0051](0051-store-wifi-networks-in-the-internal-flash.md) | Store Wi-Fi networks in the internal flash | Accepted; hardware confirmation pending; amends ADR-0018, ADR-0034, ADR-0049; amended by ADR-0061 |
| [0052](0052-unfollow-a-show-then-purge-its-episodes-in-steps.md) | Unfollow a show, then purge its episodes in steps | Accepted |
| [0053](0053-erase-every-episode-in-steps.md) | Erase every episode in steps | Accepted |
| [0054](0054-keyboard-half-alphabet-pages.md) | Keyboard with half-alphabet pages | Accepted; supersedes ADR-0049's grid and pages; grid and pages superseded by ADR-0056 |
| [0055](0055-a-finished-episode-is-marked-read.md) | A finished episode is marked read | Accepted; board-checked |
| [0056](0056-two-level-keyboard.md) | Two-level keyboard on a Slint text field | Accepted; board check pending; supersedes ADR-0054's grid and ADR-0049's typed / erased contract |
| [0057](0057-handwriting-input.md) | Handwriting input on an int8 CNN | Proposed; board bench pending |
| [0058](0058-home-screen-as-the-root.md) | Home screen as the root of navigation | Accepted; board check pending |
| [0059](0059-search-shows-on-aerion-me.md) | Search shows on aerion.me | Accepted; board check pending |
| [0060](0060-rare-screens-built-on-demand.md) | Rare screens built on demand | Accepted; board check pending |
| [0061](0061-translate-the-interface-in-slint.md) | Translate the interface in Slint | Accepted; board check pending; amends ADR-0034, ADR-0051 |
| [0062](0062-keep-the-tls-time-in-the-rtc.md) | Keep the TLS time in the RTC | Accepted; board check passed; amends ADR-0018, ADR-0035 |
| [0063](0063-factory-reset-at-boot.md) | Factory reset at the next boot | Accepted |
| [0064](0064-restart-a-deaf-wifi-radio.md) | Restart a deaf Wi-Fi radio | Accepted |
| [0065](0065-retry-refused-stored-wifi-secrets-and-garbled-tls.md) | Retry refused stored Wi-Fi secrets and garbled TLS records | Accepted; board check pending; amends ADR-0018, ADR-0051 |
| [0066](0066-download-a-window-of-each-show.md) | Download a window of each show | Accepted; board check pending; amends ADR-0017, ADR-0029 |
| [0067](0067-play-downloads-then-plays.md) | « Lire » downloads, then plays | Accepted; board check pending; amends ADR-0066 |
| [0068](0068-walk-a-followed-show-first.md) | Walk a just-followed show first | Accepted; board check pending; amends ADR-0029, ADR-0059 |
| [0069](0069-flush-on-the-panel-scan.md) | Flush on the panel's scan | Accepted |
| [0070](0070-spin-on-frame-dma.md) | Spin on the frame DMA | Accepted |
| [0071](0071-trust-an-unchanged-first-page-between-full-walks.md) | Trust an unchanged first page between full walks | Accepted; board check pending; amends ADR-0017, ADR-0045 |
| [0072](0072-restart-a-half-deaf-wifi-radio.md) | Restart a half-deaf Wi-Fi radio | Accepted; board check pending; amends ADR-0064, ADR-0065 |
| [0073](0073-run-i2c-transactions-without-yielding.md) | Run I2C transactions without yielding | Accepted; amends ADR-0005 |
| [0074](0074-stop-the-radio-when-wifi-is-switched-off.md) | Stop the radio when Wi-Fi is switched off | Accepted; board check pending; amends ADR-0051 |
| [0075](0075-two-pages-on-the-accueil.md) | Two pages on the Accueil, with Wi-Fi and power off | Accepted; board check pending; amends ADR-0058 |
