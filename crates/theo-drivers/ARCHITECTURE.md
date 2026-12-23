# theo-drivers

HAL-independent drivers for the Theo Pod hardware, plus HAL-free logic
(orientation, flush bands and retries, DMA arithmetic, AES-GCM on a block
cipher). `no_std`, depends only on `embedded-hal` / `embedded-hal-async`
and RustCrypto `ghash`, unit-tested on the host
(`just test`). See `docs/adr/0001` and `0002` for why. Dependencies: no
sibling crates; the firmware crate (`theo-pod`) depends on this one.

## Contents

- `panel.rs`: async `Panel` trait (exposes its framebuffer, sends ranges).
- `framebuffer.rs`, `dirty_rows.rs`: `flush_rows` sends a band of rows of a
  full-panel framebuffer as one full-width, even-row-aligned area;
  `flush_bands` sends each band of a `DirtyRows` (few disjoint bands).
- `retry.rs`, `stale_watch.rs`, `reboot_cap.rs`, `bus_clear.rs`: recovery:
  `Transient` errors, `FlushRetry`, `reset_due`; `StaleWatch` (broken panel);
  `RebootCap` (watchdog reboots); `clear_i2c_bus` (I2C bus after a reset).
- `qspi.rs`: async `QspiBus` transport (8-bit opcode, 24-bit address,
  single or quad data, `MAX_TRANSFER_LEN`); `FrameBus` adds the
  framebuffer it sends in place (`write_frame`).
- `atomic_i2c.rs`: `AtomicI2cDevice` on a `LockBus`: awaits the shared
  bus, then runs the transaction blocking (t-491, ADR-0073).
- `chip_select.rs`: `ChipSelect`, released on drop (cancel-safe buses).
- `dma_layout.rs`, `memory_check.rs`: in-place PSRAM DMA arithmetic;
  `check_pattern`, a RAM self-test.
- `co5300.rs`: CO5300 AMOLED (init, sleep), a `Panel` on any `FrameBus`;
  checks geometry, frame size, areas and pixel counts, splits payloads.
- `tca9554.rs`, `panel_power.rs`: TCA9554 expander (registers read once,
  then cached; levels before direction); `PanelPower`, rail pulse/cut.
- `cst820.rs`: `Cst820` touch, reset by a `Tca9554` pin; interrupt-driven
  when idle, polled while touched; cancels a touch that a read, reset or
  `hold_in_reset` interrupts. `qmi8658.rs`: `Qmi8658`, accelerometer only.
- `axp2101.rs`, `axp2101/types.rs`: `Axp2101` PMIC; polls and clears
  latched power-key presses (only the bits read), key timings, causes,
  battery voltage and gauge (ADR-0035).
- `pcf85063a.rs`: `Pcf85063a` RTC (ADR-0035): `OS`/`STOP` as lost time,
  `STOP`-synchronized set, alarm registers armed after writing with
  `AIE`/`AF`. `datetime.rs`: UTC `DateTime` (2000–2099, Unix conversions).
- `pmic_probe.rs`: not a driver; host-testable decisions of the
  `pmic-probe` diagnostic build (t-238): `ProbeMode`, `SleepRecord` (kept
  in STORE0 across deep sleep), `measure_sleep`, `KeyWatch`.
- `geometry.rs`, `orientation.rs`: `PanelSize`/`TouchPoint`;
  `OrientationDetector` (gravity to `Rotation`), `AxisMap` (const-checked
  by `is_rotation`), the rotated view size and touch mapping.
- `button.rs`, `long_press.rs`: `DebouncedButton`, cancel-safe debounced
  press/release; `LongPress`, short vs long presses, and `LongPressButton`,
  a button raced against the long-press deadline (ADR-0008).
- `gcm.rs`: AES-GCM `seal`/`open` on any `GcmCipher` (ECB blocks, CTR
  keystream; software GHASH); `ctr_in_pieces` for stateless DMA engines
  (ADR-0024).

## Extension points

- Implement `GcmCipher` to run TLS AES-GCM on an AES engine
  (ESP32-S3: `src/device/tls_aes.rs`).
- Implement `QspiBus` and `FrameBus` to run the CO5300 on another HAL
  (ESP32-S3: `src/device/esp_qspi.rs`).
- Implement `Panel` to support another display controller.

## Tests

Side-by-side `*_tests.rs` files use the fakes in `test_support/`
(recording `FrameBus` and `Panel`, delays, one async I2C fake per chip).
Hardware-only: QSPI phases and DMA of `src/device/` (their arithmetic is
`dma_layout.rs`), CST820 timing, and the IMU axis map.

## Input progress (t-83)

`input_watch.rs` tracks the button, touch and optional orientation task with
caller-provided millisecond timestamps. `InputWatch` latches the first stale
task; stopping suspends new checks, and diagnostic rebasing never clears a
latched fault. It owns no clock or synchronization.

`DebouncedButton::changed_with_progress` probes the GPIO every 250 ms when
idle without interrupting debounce. `LongPressButton::next_with_progress`
keeps absolute hold deadlines. `Cst820::changed_with_progress` reports each
completed register read, including errors and unchanged points. Original
methods remain compatible wrappers; callbacks are synchronous, with no HAL,
executor or logging dependency. Firmware checkpoints follow sensor/reset
completion, never a timer raced alongside a pending bus operation.
