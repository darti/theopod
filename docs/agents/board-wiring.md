# Board wiring

Read before touching wiring, pins or I2C.

- Display pin assignments, panel geometry, the BOOT button, the CPU clock
  (240 MHz, ADR-0025), PSRAM mode and
  frequency, and the TCA9554 power-up values are defined in
  `src/device/mod.rs`, the single source of truth for board wiring; the
  power-up sequence itself is `PanelPower` in `crates/theo-drivers`.
- The CST820 touch wiring (I2C 0x15, reset on TCA9554 EXIO2, interrupt on
  GPIO21), the QMI8658 address and axis map (`IMU_AXES`, measured on the
  board) and the shared async I2C bus (ADR-0005) are there too.
- Two physical buttons: BOOT (GPIO0, read directly, the UI's Return key,
  wakes the chip from deep sleep, ADR-0008) and PWR (the AXP2101 PWRON key,
  polled over I2C, cannot wake the chip, ADR-0035).
- The audio pins (I2S, amplifier enable on GPIO46) are in
  `src/device/audio_out.rs`.
- The PMIC, the RTC, the PWR key and the wake sources: see "PMIC, RTC and
  wake-up" below (ADR-0035).
- Undocumented board wiring: check Waveshare's sources
  (`waveshareteam/ESP32-S3-Touch-AMOLED-1.8`: `pin_config.h`,
  `board_variant.c`; BSP in `waveshareteam/Waveshare-ESP32-components`) and
  cite them in `src/device/mod.rs`.
- Core1 drives SPI3 itself; only identification asks core0 to set chip select
  on the shared I2C expander (touch/IMU also use that bus), then the card
  stays selected (ADR-0023). Never block on that expander otherwise (ADR-0005).

## PMIC, RTC and wake-up

Read before touching the power key, the battery, the clock or the sleep
path. Decisions: ADR-0035. Sources, cited below by short name:

- *Schematic*: Waveshare `ESP32-S3-Touch-AMOLED-1.8.pdf` (one page, Altium,
  2024-11-20) from `files.waveshare.com/wiki/ESP32-S3-Touch-AMOLED-1.8/`.
  The board repository has none (`README.md:55`). sha256:
  `1a26267083a4d83665a9f1c73cf845dee6dda4f96dd03ff7f94bf2e60fc3c8ef`.
- *Board*: `waveshareteam/ESP32-S3-Touch-AMOLED-1.8` at `01fd320`.
- *AXP DS*: X-Powers "AXP2101 Single Cell NVDC PMU with E-gauge" V1.0
  (`files.waveshare.com/wiki/common/X-power-AXP2101_SWcharge_V1.0.pdf`).
- *XPowersLib*: `examples/esp-idf/90_axp2101_pmu/components/XPowersLib/src`
  in *Board*.
- *PCF DS*: NXP PCF85063A Rev. 7, 30 March 2018
  (`examples/arduino-v2/libraries/SensorLib/datasheet/PCF85063A.pdf` in
  *Board*).
- *TCA DS*: TI TCA9554 SCPS233E, February 2017.

### Who sits where

| Signal | Goes to | Source |
| --- | --- | --- |
| I2C0 | SCL GPIO14, SDA GPIO15; AXP2101 0x34, PCF85063A 0x51, TCA9554 0x20, CST820, QMI8658, ES8311 | *Schematic*; `src/device/mod.rs` |
| PWR key (Key3) | AXP2101 PWRON (pin 30, RP7 510 Ω, CP10 1 nF) and, through R16 1 kΩ, the gate of BSS138 T1, whose drain `SYS_OUT` (R11 10 kΩ to VCC3V3) is **EXIO4** | *Schematic* |
| AXP2101 IRQ (pin 38, open drain) | **EXIO5**, RP5 10 kΩ pull-up to VCC-RTC | *Schematic*; *AXP DS* p. 8 |
| PCF85063A INT (pin 4) | **EXIO3** (`RTC_INT`) | *Schematic* |
| QMI8658 INT1 | EXIO6 | *Schematic* |
| TCA9554 INT (pin 13) | R24 10 kΩ to VCC3V3 only, **no ESP32 GPIO** | *Schematic*; *TCA DS* p. 4 |
| PCF85063A VDD (pin 10) | VCC-RTC = AXP2101 RTCLDO (pin 28) | *Schematic* |
| PCF85063A VBACKUP (pin 27) | `VBAT2`, the "RTC" backup-cell connector | *Schematic* |
| Amplifier enable `PA_CTRL` | GPIO46 → NS4150B CTRL | *Schematic*; `src/device/audio_out.rs` |
| Panel tearing effect `LCD_TE` | **GPIO13**, input; pulses once a refresh after TEON (0x35) | *Schematic* (LCD connector); `src/device/tearing.rs`, ADR-0069 |
| 32 kHz crystal pins of the ESP32-S3 | GPIO15/GPIO16, used as SDA and I2S MCLK: no ESP32 32 kHz crystal | *Schematic* |

Waveshare's PMU example agrees: `CONFIG_PMU_INTERRUPT_PIN=-1`
(`90_axp2101_pmu/sdkconfig.defaults:3`), and the RTC example uses 0x51 on
SDA 15/SCL 14 (`91_pcf85063_rtc/README.md`, `pcf85063_rtc.c:12-14,118`).

Consequences:

- **No interrupt reaches the ESP32**: AXP IRQ, RTC INT and PWR all end on
  the expander, whose INT is not wired. Everything is polled over I2C.
- **Nothing on I2C can wake the ESP32 from deep sleep**: PWR, the AXP IRQ
  and the RTC alarm cannot. The wake sources are GPIO0 (BOOT, ADR-0008)
  and the ESP32 RTC timer.

### AXP2101 (PMIC, 0x34)

7-bit address 0x34 (*AXP DS* p. 15 gives the 8-bit 0x68/0x69;
`REG/AXP2101Constants.h:3`).

Power key (*AXP DS* p. 17, 29–31, 34–36; `XPowersParams.hpp:299-300`):

- The AXP debounces PWRON itself and reports short press, long press and
  both edges.
- `0x41` IRQ enable 1: bit 3 short press, bit 2 long press (both on by
  default), bit 1 negative edge, bit 0 positive edge (off by default).
- `0x49` IRQ status 1: same bits, **write 1 to clear** (RW1C).
  XPowersLib clears all three status registers by writing `0xFF`
  (`XPowersAXP2101.tpp:2556`); the firmware writes back only the bits it
  read (ADR-0035).
- Naming: XPowersLib counts from 0x40, so it calls `0x41` `INTEN2` and
  `0x49` `INTSTS2`; the datasheet's "IRQ status 1" is XPowersLib's
  `INTSTS2`, not `INTSTS1` (`0x48`).
- `0x27`: bits 5:4 IRQLEVEL (long-press IRQ: 1/1.5/2/2.5 s, default
  1.5 s); bits 3:2 OFFLEVEL (hardware power-off: 4/6/8/10 s, default
  6 s); bits 1:0 ONLEVEL (power-on: 128 ms/512 ms/1 s/2 s, eFuse default).
  Inferred, not stated by the datasheet: a press shorter than IRQLEVEL is
  a short press (ADR-0035 board check 2, confirmed on this board).
- `0x22` PWROFF_EN: bit 1 enables the OFFLEVEL power-off (eFuse default),
  bit 0 selects power-off (0) or restart (1). The shutdown threshold is
  thus configurable (4–10 s) and can be disabled.
- `0x20`/`0x21`: what last powered the PMU on and off (PWRON, VBUS,
  battery, IRQ pin, Vsys undervoltage…), useful in the start log.

Power states (*AXP DS* p. 17–19):

- Off: every output is cut except RTCLDO (about 40 µA from the battery,
  *AXP DS* p. 10). VCC3V3, hence the ESP32-S3, the expander, the codec and
  the display, is off.
- Power-on sources: PWRON held longer than ONLEVEL. *AXP DS* p. 17 lists
  VBUS insertion, VBAT, the IRQ pin and a charged battery as customizable
  (eFuse); whether USB powers this board on is ADR-0035 board check 4.
- PWRON cannot wake the ESP32-S3 here: it is not on an ESP32 pin.

Battery (*AXP DS* p. 23–26, 28, 32–33, 45):

- `0x00` status 1: bit 5 VBUS good, bit 3 battery present.
- `0x01` status 2: bits 6:5 current direction (00 standby, 01 charge, 10
  discharge); bits 2:0 charger state (tri, pre, CC, CV, done, not
  charging).
- `0x30` bit 0 enables the battery voltage ADC (on by default); `0x34`
  bits 5:0 and `0x35` hold `vbat[13:0]` in mV.
- `0x18` bit 3 enables the gauge (on by default); `0xA4` is the battery
  percentage. Waveshare reads it with `getBatteryPercent` after enabling
  the IRQs (`port_axp2101.cpp:105-140`).

Measured on this board (pmic-probe, 2026-12-06, USB without battery;
ADR-0035 board checks). The PMIC was not power-cycled between probe runs,
so these reads may not be the eFuse defaults:

- `0x27`=14: IRQLEVEL 1.5 s, OFFLEVEL 6 s, ONLEVEL 128 ms. `0x22`=06
  (OFFLEVEL power-off on). `0x41`=fc: bits 7–2 on (short and long press
  included), the edge bits 1 and 0 off.
- **EXIO4 follows the PWR level** for the whole press.
- A long press sets `0x49` bit 2 at 1.5 s, while PWR is still held; its
  release sets **no** short bit. A short press sets bit 3 on release.
- `0x49` bits 7, 1 and 0 latch too (1 and 0 although not enabled) and
  stay set when only bits 3 and 2 are cleared (83 after the boot clear).
- **EXIO5 read 0 throughout**: inconclusive, since the latched bit 7
  (enabled in `0x41`) may hold the IRQ line low; VCC-RTC is unmeasured
  (check 9). The firmware must clear bits 7, 1 and 0 too (t-231).
- Without a battery `0x00` reports `battery_present` false and vbat reads
  garbage (5–16377 mV): ignore vbat and the gauge then.

### PCF85063A (RTC, 0x51)

- Address 0x51 (`1010001`, *PCF DS* p. 34–35); 32.768 kHz crystal on the
  board (*Schematic*).
- Time registers from `04h`; `Seconds` bit 7 `OS` flags an oscillator
  stop, i.e. lost time (*PCF DS* p. 6–7, 20).
- Alarm registers `0Bh`–`0Fh`; `Control_2` (`01h`) bit 7 `AIE`, bit 6 `AF`
  (*PCF DS* p. 6, 12). The alarm reaches only EXIO3, so it cannot wake the
  ESP32; it can be polled.
- Supply 0.9–5.5 V, 220 nA typical at 25 °C (*PCF DS* p. 1, 38). On
  VCC-RTC it keeps time while the AXP is off as long as the battery is
  connected; a cell on `VBAT2` keeps it without the main battery.

### ESP32-S3 deep sleep

- Slow clock: RC_SLOW (~136 kHz). With no 32 kHz crystal, esp-hal keeps
  `RtcSlowClock::RcSlow` (`esp-hal-1.2.2/src/soc/xtal32k.rs:41`) and does
  not calibrate it, only estimates it (`src/soc/esp32s3/clocks.rs:8`);
  timer wake-ups convert through that calibration (`src/clock/mod.rs:573`).
  Measured about 0.47 % fast on this board in one room-temperature run
  (ADR-0035 board check 6): timer wakes come early.
- Timer wake: `LowPower::set_wakeup_deadline` takes an absolute deadline
  and panics on a past one (`src/rtc_cntl/sleep/mod.rs:94`). The firmware
  arms it today only in the `sd-check` build with `THEO_SD_FAULT=sleep`
  (`src/device/sleep.rs:74-78`), a test hook; the normal sleep path arms
  GPIO0 only. A production timer wake is new with ADR-0035.
- In deep sleep VCC3V3 stays on: the expander keeps its outputs (ADR-0008),
  the AXP2101, PCF85063A and ES8311 stay powered. A wake is a full boot, so
  the audio path (codec muted, amplifier on GPIO46, unmute) comes up
  through the normal `Board::init`.
- Sleep current is unmeasured (t-59).

### Polling cost on the shared bus

The bus runs at esp-hal's default 100 kHz (`src/device/i2c_bus.rs`). A
one-register read (`0x49`) is about 40 bit times, 0.4 ms; at 10 Hz that is
0.4 % of the bus. Polling the AXP directly does not touch the expander, so
it never competes with SD selection (ADR-0023); it takes the bus lock with
a timeout like any other user (ADR-0005).
