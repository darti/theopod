# Serial, flash and debugging

Read before any flash or serial monitoring. Flashing needs an explicit request.

- Bound serial runs and kill the whole process group, otherwise espflash
  keeps the port. macOS has no `timeout`:
  `perl -e 'setpgrp(0,0); exec @ARGV' just … &` then `kill -- -PID`
  (killing only `just` leaves espflash holding the port).
- `just monitor`, `just run` and `just imu-calibrate` need a TTY; from an
  agent use `just flash-dump` (logs from boot), `just monitor-log` or
  `just monitor-passive`.
- Firmware `log` output is silent unless `ESP_LOG` (e.g. `info`) is set at
  build time. `src/device/logging.rs` installs the dual serial/SD logger
  before HAL startup; normal build/flash recipes default to `info`.
- To see what the firmware renders: `just flash-dump` (records from boot,
  Ctrl-C after `theo-frame-end`), then `just frame-png` -> `target/frame.png`.
  Capturing after boot misses the first rows.
- `flash-dump` shows the framebuffer, not the panel: panel-side effects
  (MADCTL, area addressing) need a human looking at the screen. CO5300
  row/column exchange caps written lines at 368 px; don't retry hardware
  landscape rotation (ADR-0006).
- espflash's monitor (`just monitor-log`, `monitor`, `run`, the `--monitor`
  recipes) resets the chip through DTR/RTS when it connects. To see a
  deep-sleep wake, use `just monitor-passive` (`tools/passive-monitor.py`,
  macOS: no reset observed on open, reattaches after each wake): through
  espflash the wake is replaced by a reset reported as `ChipPowerOn`
  (t-67).
- `just stack-watch` (feature `stack-watch`, t-328, t-330) flashes an
  image that carries no Wi-Fi credentials (set up Wi-Fi on screen or with
  USB `WIFI` first) and paints core0's main stack and core1's SD owner
  stack at start and logs `stack watch: … high-water U / S B, margin
  M B` each time a mark grows (scan every 5 s). The network task also logs
  core0's mark `after sync`, `after covers` and `after download` every time,
  grown or not (not after an idle poll); a step's own scan and log frames
  can deepen it by a few hundred bytes. Sync, fetch covers and download an
  episode to SD, then compare core0's mark with `just frame-check`'s static
  network bound. The mark is a lower bound; core1 is watched only once the
  card is identified. Excludes `audio-bench`, which repaints core1's stack.
  Logic: `crates/theo-stack-watch` (host-tested).
- `just frame-stats` (feature `frame-stats`, t-462) flashes a release
  image that logs every 2 s, while frames are drawn: `frame-stats: N
  frames, render avg/max ms, flush avg/max ms, gap avg/max ms, core0 stall
  max ms; …`. The stall is the lateness of a 5 ms core0 timer, which also
  keeps core0 awake: don't read sleep or power from this image. Scroll a
  list with and without a download running (log in
  `target/frame-stats.log`).
- A flash stuck on "Connecting…": check `lsof /dev/cu.usbmodem*` for a
  process holding the serial port.
- Python tools in `tools/` use the standard library only, and no `just`
  recipe lints or tests them.
- Layout and debug tooling: `README.md`; driver map in
  `crates/theo-drivers/ARCHITECTURE.md`; storage map in
  `crates/theo-storage/ARCHITECTURE.md`; `crates/theo-frame-dump` (`no_std`,
  shared by the firmware and the host), the host-only `tools/frame-png`, and
  `tools/passive-monitor.py` (serial log without reset).
- Display DMA reads the PSRAM framebuffer in place only through
  `PsramTxBuf` (64-byte bursts, aligned descriptors) with PSRAM at 80 MHz and
  transfers starting 64-byte aligned; dropping any of these brings back SPI
  underruns, i.e. bands on the panel (ADR-0004).
