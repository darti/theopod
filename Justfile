set shell := ["zsh", "-cu"]

chip := "esp32s3"

esp_toolchain := `dirname "$(rustup which rustc --toolchain esp)"`
libclang_path := `find "$(dirname "$(rustup which rustc --toolchain esp)")/../xtensa-esp32-elf-clang" -type d -path '*/esp-clang/lib' -print -quit`
host_target := `rustc +stable -vV | sed -n 's/^host: //p'`
gcc_path := `find "$(dirname "$(rustup which rustc --toolchain esp)")/../xtensa-esp-elf" -type d -path '*/xtensa-esp-elf/bin' -print -quit`

default:
    @just --list

install:
    RUSTUP_TOOLCHAIN=stable cargo install espup --locked
    espup install
    cargo install cargo-espflash --locked

check: opencore-aacdec
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo check
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo check -p theo-podcasts
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-alarm
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-text
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-ink --features classifier
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-wifi
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-wifi --features store
    RUSTUP_TOOLCHAIN=esp cargo check -p theo-stack-watch
    RUSTUP_TOOLCHAIN=stable cargo check -p theo-sim --target {{host_target}}

# Clippy on the firmware (ESP toolchain) and the host crates.
lint: opencore-aacdec
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy -p theo-podcasts -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features frame-dump -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features imu-calibration -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features watchdog-check -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features watchdog-loop -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features sleep-check -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features sd-check -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features stack-watch -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features frame-stats -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features wifi-wait-watch,wifi-scan-stress -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features ink-bench -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features ink-collect -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features ink-confusions -- -D warnings
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features handwriting -- -D warnings
    THEO_PMIC_PROBE=set-rtc THEO_PMIC_PROBE_TIME=0 LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features pmic-probe -- -D warnings
    THEO_SD_PROVISION=format LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo clippy --features sd-provision -- -D warnings
    RUSTUP_TOOLCHAIN=stable cargo clippy -p theo-alarm -p theo-text -p theo-ink --features theo-ink/classifier -p theo-wifi --features theo-wifi/store -p theo-stack-watch -p theo-drivers -p theo-audio -p theo-frame-dump -p theo-storage -p theo-podcasts -p aacdec-fuzz -p frame-png -p ink-raster -p theo-sim --target {{host_target}} --all-targets -- -D warnings

build: opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo build --release

# Bound each task's deepest call chain (plain release build: the radio and
# sync path is always compiled in): core1's 48 KiB SD owner stack,
# and core0's main stack (the linker's remainder) less 8 KiB for interrupts
# and unresolved calls (t-133).
# The player shares core1's stack with the owner (one executor: the larger of
# the two); the I2S feeder interrupts either of them on it, so it adds to both:
# 43,008 B for each plus 2,048 B for the feeder fill the 45,056 B (ADR-0026). The `.xt.prop` tables of the C++ decoder
# make objdump print code as data: they are stripped first (t-200).
frame-check: build
    PATH="{{gcc_path}}:${PATH}" xtensa-esp32s3-elf-objcopy -R .xt.prop -R .xt.lit target/xtensa-esp32s3-none-elf/release/theo-pod target/theo-pod.code && PATH="{{gcc_path}}:${PATH}" xtensa-esp32s3-elf-objdump -d --no-show-raw-insn -C target/theo-pod.code > target/theo-pod.dis
    main=$(PATH="{{gcc_path}}:${PATH}" xtensa-esp32s3-elf-size -A target/xtensa-esp32s3-none-elf/release/theo-pod | awk '$1 == ".stack" { print $2 }'); python3 -I tools/frame-check.py target/theo-pod.dis "__worker_task=43008" "player::__run_task=43008" "audio_out::__feed_task=2048" "TaskStorage<=$((main - 8192))"

# Flash an image that logs each new stack high-water mark of both cores,
# and record the log (t-328). Set up Wi-Fi (screen or USB `WIFI`), then
# sync, fetch covers and download an episode to SD to reach the network
# task's deepest chain.
stack-watch log="target/stack-watch.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features stack-watch --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}

# Flash an image that logs frame timings and the longest core0 stall every
# 2 s while frames are drawn, and record the log (t-462). Scroll a list
# with and without a download running.
frame-stats log="target/frame-stats.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features frame-stats --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}

# Retain a linker map of the release image for the memory-placement check.
network-map: opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo rustc --release -- -C link-arg=-Map=/tmp/theopod-network.map

# Create a NEW regular host image; never accepts an existing card/device path.
prepare-image path sectors:
    RUSTUP_TOOLCHAIN=stable cargo run -p theo-podcasts --example prepare_image --target {{host_target}} -- --create-image {{quote(path)}} --sectors {{quote(sectors)}}

flash port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

monitor port="":
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash monitor --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

run port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --monitor --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

# Like `run`, but flash, hard-reset, then monitor as separate espflash calls.
flash-monitor port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash reset --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash monitor --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

# Flash a build that dumps the framebuffer, recording the log from boot
# (Ctrl-C once `theo-frame-end` is printed).
flash-dump log="target/frame.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features frame-dump --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{log}}

# Flash normal firmware and capture serial logs from boot without a TTY.
flash-log log="target/serial.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{log}}

# Wi-Fi rescan hunt (t-453): logs the radio blob's long waits and drops
# the link every 20 s so the session rescans often.
wifi-wait-watch log="target/wifi-wait-watch.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features wifi-wait-watch,wifi-scan-stress --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}

# Non-destructive SD diagnostics: full, readonly, removed, timeout, absent, rotate,
# stress (back-to-back isolated appends for physical power-cut/removal tests).
sd-check fault log="target/sd-check.log" port="": opencore-aacdec
    THEO_SD_FAULT={{quote(fault)}} ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features sd-check --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}

# Three real deep-sleep/timer-wake cycles; passive monitor preserves wake causes.
sd-sleep-check log="target/sd-sleep.log" port="": opencore-aacdec
    THEO_SD_FAULT=sleep ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features sd-check --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}
    python3 -I tools/passive-monitor.py {{quote(log)}} {{ if port != "" { quote(port) } else { "" } }}

# Flash a build that keeps the view upright and logs the raw accelerometer
# axes once a second, to measure `IMU_AXES` in `src/device/mod.rs`.
imu-calibrate port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features imu-calibration --monitor --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

# Flash a build that times the handwriting classifier on the board and logs
# PASS or FAIL against the host probes (t-399).
ink-bench port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features ink-bench --monitor --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}

# Flash a build that asks for every character three times on a finger
# collection screen (t-403, t-436). The serial monitor is saved to a new
# `tools/ink-train/sessions/<start time>.log` (git-ignored: it holds more than
# ink; `/theo.log` rotates and cannot hold a session). Then `just ink-extract`
# adds the newest session to the committed finger samples.
ink-collect port="": opencore-aacdec
    mkdir -p tools/ink-train/sessions
    log="tools/ink-train/sessions/$(date +%Y%m%d-%H%M%S).log"; echo "session log: $log"; ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features ink-collect --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee "$log"

# Flash `ink-collect` asking only the characters the model mixes up, three
# times each, and saying what it read for each one (t-457). `just ink-extract`
# then adds the session to its writer, even a known one (never writer 3).
ink-confusions port="": opencore-aacdec
    mkdir -p tools/ink-train/sessions
    log="tools/ink-train/sessions/$(date +%Y%m%d-%H%M%S).log"; echo "session log: $log"; ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features ink-confusions --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee "$log"

# Fetch Helix AAC and MP3 (pinned, RPSL/RCSL, kept under target/) and 30 s AAC/MP3
# clips (copyrighted, kept under target/), as `audio-bench` needs (t-164);
# opencore-aacdec (Apache-2.0, AOSP android-4.0.4_r2.1, patched: `opencore-aacdec`) for t-167.
audio-bench-inputs: opencore-aacdec
    #!/usr/bin/env bash
    set -euo pipefail
    if [ ! -d target/helix/libhelix-aac ] || [ ! -d target/helix/libhelix-mp3 ] || [ ! -d target/helix/utils ]; then
        mkdir -p target/helix
        curl -sSfL https://codeload.github.com/pschatzmann/codec-helix/tar.gz/f6e55a307c7577c5e3dfe1bf424a61075235fa08 | tar xz -C target/helix --strip-components=2 '*/src/libhelix-aac' '*/src/libhelix-mp3' '*/src/utils'
    fi
    mkdir -p target/audio-bench
    [ -f target/audio-bench/aac.bin ] || python3 -I tools/audio-bench/clip.py aac "$(cat docs/experiments/t106/audio.url)" target/audio-bench
    [ -f target/audio-bench/mp3.bin ] || python3 -I tools/audio-bench/clip.py mp3 https://media.radiofrance-podcast.net/podcast09/11549-21.03.2020-ITEMA_22312642-2020F16177S0081-NET_MFI_13439893-27FF-4D58-8BD5-395C69D6CCE8-22-ee341284cbb67507d5f06879819274e5.mp3 target/audio-bench

# Sources are never committed; refetched when the patch set changes (t-169,
# ADR-0028).
# Fetch opencore-aacdec (Apache-2.0, AOSP android-4.0.4_r2.1) and apply tools/opencore-aacdec/patches.
opencore-aacdec:
    tools/opencore-aacdec/fetch.sh target/opencore-aacdec

# Runs `seconds` over `jobs` processes (t-169, ADR-0028); seeds come from
# the bench AAC clip. Crashes land in target/aacdec-fuzz/artifacts: group
# them with `just aacdec-fuzz-triage`. Needs a clang++ with libFuzzer:
# `THEO_FUZZ_CXX`, else Homebrew's llvm (Apple's clang has none).
# Fuzz opencore-aacdec on the host through the bench shim with libFuzzer, ASan and UBSan.
aacdec-fuzz seconds="600" jobs="8": audio-bench-inputs
    #!/usr/bin/env bash
    set -euo pipefail
    cxx=${THEO_FUZZ_CXX:-$(brew --prefix llvm 2>/dev/null)/bin/clang++}
    # atos, the macOS default, takes minutes per sanitizer report.
    export ASAN_SYMBOLIZER_PATH=${ASAN_SYMBOLIZER_PATH:-$(dirname "$cxx")/llvm-symbolizer}
    out=target/aacdec-fuzz
    tools/aacdec-fuzz/build-fuzzer.sh "$cxx" "$out"
    python3 -I tools/aacdec-fuzz/seeds.py target/audio-bench "$out/seeds"
    mkdir -p "$out/corpus" "$out/artifacts"
    "$out/fuzz_aacdec" -fork={{jobs}} -ignore_crashes=1 -ignore_ooms=1 -ignore_timeouts=1 -timeout=10 -rss_limit_mb=2048 -max_len=8192 -max_total_time={{seconds}} -artifact_prefix="$out/artifacts/" "$out/corpus" "$out/seeds" 2>&1 | tee "$out/campaign.log"
    echo "aacdec-fuzz: $(ls "$out/artifacts" | wc -l | tr -d ' ') artifact(s) in $out/artifacts"

# Replay every artifact of `just aacdec-fuzz` and group them by crash site,
# with the smallest input of each (t-169).
# Group the opencore-aacdec fuzz artifacts by sanitizer report.
aacdec-fuzz-triage:
    #!/usr/bin/env bash
    set -euo pipefail
    cxx=${THEO_FUZZ_CXX:-$(brew --prefix llvm 2>/dev/null)/bin/clang++}
    export ASAN_SYMBOLIZER_PATH=${ASAN_SYMBOLIZER_PATH:-$(dirname "$cxx")/llvm-symbolizer}
    python3 -I tools/aacdec-fuzz/triage.py target/aacdec-fuzz/fuzz_aacdec target/aacdec-fuzz/artifacts

# Flash the decoder benchmark (Helix AAC/MP3, nanomp3-core on core1) and record
# the log from boot until "audio-bench: done" (t-164, ADR-0026).
audio-bench log="target/audio-bench.log" port="": audio-bench-inputs
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features audio-bench --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{log}}

# Flash a build that hangs once to trip the watchdog, and record the log
# from boot: the next start must report the display reboot count it set.
watchdog-check log="target/watchdog.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features watchdog-check --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{log}}

# Flash a build that hangs at every start, then record the log with
# `monitor-passive`: the third watchdog reset in a row must stop into deep
# sleep (t-66); a BOOT press starts the loop again.
watchdog-loop log="target/watchdog-loop.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features watchdog-loop --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}
    python3 -I tools/passive-monitor.py {{quote(log)}} {{ if port != "" { quote(port) } else { "" } }}

# Flash a build that counts deep sleeps in an always-on RTC register and
# logs the count and the raw reset state at each start (t-67), then record
# the log with `monitor-passive`: stop, wake, and read the start after it.
sleep-check log="target/sleep.log" port="": opencore-aacdec
    ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features sleep-check --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }}
    python3 -I tools/passive-monitor.py {{quote(log)}} {{ if port != "" { quote(port) } else { "" } }}

# Flash the PMIC, RTC and wake-up board checks of ADR-0035, then record the
# log passively across deep sleeps (t-238). mode: watch (key, levels,
# battery), set-rtc (sets the RTC to this host's UTC time and an alarm a day
# later, then watches) or sleep (timed sleeps of 60 s, 10 min, 1 h). The log
# defaults to target/pmic-probe-<mode>.log; a rerun overwrites it. Needs
# a TTY; Ctrl-C to stop. Flash `just flash` afterwards.
pmic-probe mode="watch" log=("target/pmic-probe-" + mode + ".log") port="": opencore-aacdec
    THEO_PMIC_PROBE={{quote(mode)}} THEO_PMIC_PROBE_TIME="$(date -u +%s)" ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features pmic-probe --chip {{chip}} {{ if port != "" { "--port " + quote(port) } else { "" } }}
    python3 -I tools/passive-monitor.py {{quote(log)}} {{ if port != "" { quote(port) } else { "" } }}

# Record the serial log without resetting the chip, across deep-sleep
# wakes (macOS, Ctrl-C to stop). Use it to see a wake: `monitor-log` resets
# the chip on connect, and the start then reports `ChipPowerOn` (t-67).
monitor-passive log="target/serial.log" port="":
    python3 -I tools/passive-monitor.py {{quote(log)}} {{ if port != "" { quote(port) } else { "" } }}

# Record the serial log to a file, e.g. for dumps triggered by BOOT
# presses. Connecting resets the chip.
monitor-log log="target/frame.log" port="":
    LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{log}}

# Host tool shared with tools/ink-train: stroke lines to rasters or candidates.
ink-raster:
    RUSTUP_TOOLCHAIN=stable cargo build -q --release -p ink-raster --target {{host_target}}

# Train the handwriting model on the cached datasets and export it to
# crates/theo-ink/model (downloads the datasets on first use).
ink-train *args: ink-raster
    uv run --directory tools/ink-train python -I -m ink_train.train {{args}}

# Append a session's characters to tools/ink-train/data/finger.log (committed),
# redone ones dropped; refuses a writer number the data already holds (t-436).
# Without `log`, takes the newest of tools/ink-train/sessions/.
ink-extract log="":
    uv run --project tools/ink-train python -I -m ink_train.extract {{ if log != "" { quote(absolute_path(log)) } else { "" } }}

# Score the committed model through the board's code: the held-out UJI writers,
# or the finger gate with `--finger tools/ink-train/data/finger.log --writers 3`.
ink-eval *args: ink-raster
    uv run --project tools/ink-train python -I -m ink_train.evaluate {{args}}

# Convert the last framebuffer dump of a serial log into a PNG.
frame-png log="target/frame.log" out="target/frame.png":
    RUSTUP_TOOLCHAIN=stable cargo run -q -p frame-png --target {{host_target}} -- {{log}} {{out}}

# Host UI simulator with Slint live preview (t-209): edits to the .slint files
# reload without a restart. Own target dir so switching recipes keeps both builds.
# The watcher keeps ~3 descriptors per .slint file (kqueue): ~300 descriptors
# with 78 files in ui/ by t-377, above macOS's default soft limit of 256.
sim:
    ulimit -n 10240 && SLINT_LIVE_PREVIEW=1 SLINT_SCALE_FACTOR=1 RUSTUP_TOOLCHAIN=stable cargo run -p theo-sim --features theo-sim/live-preview --target {{host_target}} --target-dir target/sim-live

# Host UI simulator with the UI compiled in (no live reload).
sim-static:
    SLINT_SCALE_FACTOR=1 RUSTUP_TOOLCHAIN=stable cargo run -p theo-sim --target {{host_target}}

# Regenerate ui/icons/ and ui/icons.slint from tools/ui-icons/generate.py (ADR-0037).
ui-icons:
    python3 -I tools/ui-icons/generate.py

# Explicit destructive host provisioning; never called by boot/build/flash.
# For a raw device supply its exact 512-byte sector count. Unmount it first.
sd-format device sectors="":
    RUSTUP_TOOLCHAIN=stable cargo run -p theo-storage --example format_littlefs --target {{host_target}} -- --format {{quote(device)}} {{ if sectors != "" { "--sectors " + quote(sectors) } else { "" } }}

# Run the HAL-independent unit tests on the host.
test: opencore-aacdec
    RUSTUP_TOOLCHAIN=stable cargo test -p theo-alarm -p theo-text -p theo-ink --features theo-ink/classifier -p theo-wifi --features theo-wifi/store -p theo-stack-watch -p theo-drivers -p theo-audio -p theo-frame-dump -p theo-storage -p theo-podcasts -p aacdec-fuzz -p frame-png -p ink-raster -p theo-sim --target {{host_target}}
    RUSTUP_TOOLCHAIN=stable cargo test -p theo-podcasts --example prepare_image --target {{host_target}}
    # The vendored esp-radio's TX gate (t-172) is dependency-free: test it alone.
    mkdir -p target/host
    RUSTUP_TOOLCHAIN=stable rustc --edition 2024 -D warnings --test vendor/esp-radio/src/wifi/tx_gate.rs -o target/host/tx_gate_tests
    target/host/tx_gate_tests
    # The glyph-size trim of build.rs (t-413) is dependency-free: test it alone.
    RUSTUP_TOOLCHAIN=stable rustc --edition 2024 -D warnings --test build/fonts.rs -o target/host/fonts_tests
    target/host/fonts_tests
    python3 -I tools/frame_check_tests.py

# Tests of the handwriting training pipeline (uv fetches Python 3.12 and
# TensorFlow on first use; datasets are never needed by the tests).
ink-test:
    uv run --directory tools/ink-train python -I -m pytest -q

# Lockfile freshness and known vulnerabilities of the training pipeline's
# Python dependencies (`just audit` covers only the Rust ones).
ink-audit:
    uv lock --check --project tools/ink-train
    mkdir -p tools/ink-train/.cache
    uv export --project tools/ink-train --format requirements-txt --no-emit-project -o tools/ink-train/.cache/requirements.txt
    uvx pip-audit --strict --disable-pip --no-deps -r tools/ink-train/.cache/requirements.txt

# Sector-count bounds of the redb catalogue (open, scan, commit and each
# podcast request at the scale target, ADR-0022; the first open of a fresh
# region). Release only: redb walks every page on open under debug
# assertions.
test-catalogue-bounds:
    RUSTUP_TOOLCHAIN=stable cargo test --release -p theo-storage -p theo-podcasts --target {{host_target}} -- open_after_crash_reads open_at_scale scan_page_and_commit upsert_commit_stays first_open_on_a_fresh_region download_end_is_one_commit recover_one_is_one_commit sync_chunk_requests make_space_steps prune_at_scale recovery_walk_does_not_visit show_index_ unfollow_steps_ erase_steps_ window_ next_job_pass_at_scale

# Run the driver tests under Miri, to catch undefined behaviour in their
# unsafe code (`rustup +nightly component add miri rust-src` once). Cargo
# runs from a private scratch directory: `.cargo/config.toml` (xtensa
# target, `build-std`) applies to the working directory and would break
# Miri.
miri:
    #!/usr/bin/env zsh
    set -eu
    nightly_rustc=$(rustup which rustc --toolchain nightly)
    nightly_bin=$(dirname "$nightly_rustc")
    scratch=$(mktemp -d)
    trap 'rm -rf "$scratch"' EXIT
    cd "$scratch"
    PATH="$nightly_bin:$PATH" cargo miri test --manifest-path "{{justfile_directory()}}/crates/theo-drivers/Cargo.toml" --target {{host_target}}
    PATH="$nightly_bin:$PATH" cargo miri test --manifest-path "{{justfile_directory()}}/crates/theo-audio/Cargo.toml" --target {{host_target}}

# Check dependencies for security advisories and license compatibility.
audit:
    RUSTUP_TOOLCHAIN=stable cargo deny check advisories licenses sources

# Run the same RustSec security gate as the release workflow.
security-audit:
    RUSTUP_TOOLCHAIN=stable cargo audit --file Cargo.lock

# Diff vendor/esp-radio against its crates.io release; only the files
# THEO-PATCH.md names may differ (t-178).
vendor-check:
    tools/check-vendor-esp-radio.sh

# Preview unreleased notes; release-plz owns the versioned CHANGELOG.md.
changelog:
    git-cliff --config cliff.toml --unreleased

fmt:
    cargo fmt --all

clean:
    cargo clean

# Explicitly ERASE the SD card inside the board and publish layout v3 (ADR-0021, ADR-0022).
# `sectors` and `card` must match the boot log ("microSD capacity: N blocks",
# "microSD card id: ID"); any other card, or one already on v3, is untouched.
sd-provision-v3 sectors card log="target/sd-provision-v3.log" port="": opencore-aacdec
    set -o pipefail; THEO_SD_PROVISION={{quote("v3:" + sectors + ":" + card)}} ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features sd-provision --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}

# Explicitly provision the SD card inside the board, preserving an existing LittleFS.
sd-provision log="target/sd-provision.log" port="": opencore-aacdec
    THEO_SD_PROVISION=format ESP_LOG=info LIBCLANG_PATH="{{libclang_path}}" PATH="{{gcc_path}}:${PATH}" RUSTUP_TOOLCHAIN=esp cargo espflash flash --release --features sd-provision --monitor --non-interactive --chip {{chip}} {{ if port != "" { "--port " + port } else { "" } }} | tee {{quote(log)}}
