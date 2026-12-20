# ADR-0035: Poll the PMIC and wake on the RTC timer

- Status: Accepted; board checks partly done (t-238): 4, 5, 8 on battery
  and 9 pending, 10 with t-59
- Date: 2026-12-05
- Related: t-235, t-231 (PWR key), t-233 (alarm), t-234, t-236 (RTC
  driver), t-237 (PMIC driver), t-238 (board checks), t-239 (NTP), t-59
  (sleep current); amends ADR-0008; clarifies ADR-0018; keeps ADR-0005
  and ADR-0023

## Context

The pod should read the PWR key (t-231) and ring an alarm at a set time,
possibly from deep sleep (t-233). Before any code, t-235 established what
the ESP32-S3-Touch-AMOLED-1.8 V2 allows. The evidence, with sources, is in
`docs/agents/board-wiring.md` ("PMIC, RTC and wake-up"); in short:

- PWR is the AXP2101 PWRON key. Its level also reaches TCA9554 EXIO4
  through a BSS138; the AXP2101 IRQ reaches EXIO5 and the PCF85063A alarm
  EXIO3. The expander's INT pin is not wired to the ESP32-S3. No PMIC,
  RTC or PWR signal reaches an ESP32 pin, so none can interrupt or wake it.
- The AXP2101 debounces PWRON itself and latches short and long presses in
  `0x49` (write 1 to clear). It powers the board off on a hold longer than
  OFFLEVEL (4–10 s, default 6 s) if `0x22` bit 1 is set (an eFuse
  default; read set on the board, check 1). Once off, VCC3V3 and the ESP32 are
  off; PWRON powers it on again, and VBUS insertion probably does too (the
  datasheet lists it as an eFuse option).
- A PCF85063A (0x51, 32.768 kHz crystal) runs from the AXP2101 RTCLDO,
  which stays on while the PMIC is off, with an optional backup cell.
- The ESP32-S3 has no 32 kHz crystal (its pins, GPIO15 and GPIO16, are SDA
  and MCLK); its deep-sleep timer runs on the RC_SLOW oscillator, which
  esp-hal does not calibrate: it only estimates its frequency.
- ADR-0018 trusts UTC only from the USB command channel, never from an
  unauthenticated time server, and lets it expire after 24 h. The network
  stack has no UDP socket for the application (only DNS uses UDP).

## Decision

### Time source

- The PCF85063A is the wall clock of the pod and holds UTC. The alarm and
  any time the UI shows read it; the firmware converts to local time
  (Europe/Paris, with DST) and recomputes the next alarm from the schedule
  at each boot and each time set, never trusting a recurring hardware
  match across a DST change.
- The firmware writes it when a trusted UTC arrives over USB
  (`SetupCommand::Time`, ADR-0018), clearing `OS` in the same write. A set
  `OS` flag means the time was lost: the pod shows no time and arms no
  alarm until the next USB time. Once set, the RTC time has no expiry for
  the UI and the alarm; anyone with USB access can move it, as ADR-0018
  already accepts for its own time.
- Amended by ADR-0062: the RTC time now seeds TLS after a reboot.
  Originally: the RTC time never reaches TLS: it is not passed to the certificate
  check and does not extend ADR-0018's 24 h expiry; only a fresh USB UTC
  does. Trusting the RTC for TLS is a non-goal. ADR-0018 is unchanged,
  only clarified: its USB time keeps feeding TLS, the RTC feeds the rest.
- No NTP now. Adding it (t-239) needs the embassy-net `udp` feature and a
  client; whatever sets the RTC, its time stays out of TLS. An on-path
  attacker could then move the alarm, which t-239 must weigh.

### Wake-up

- An armed alarm adds the ESP32 RTC timer to the deep-sleep wake sources,
  next to GPIO0 (ADR-0008), through `LowPower::set_wakeup_deadline`. Both
  stops that share `DeepSleep::enter`, the BOOT long press and the stop
  after repeated watchdog reboots (ADR-0009), arm it.
- Because RC_SLOW drifts (about 0.5 % fast on this board, check 6), the
  wake is staged: each
  boot reads the PCF85063A and, while more than about 2 min remain, sleeps
  for half of the remainder; under that, it stays up with the panel off,
  waiting with `with_timeout` (ADR-0009), and rings at the PCF85063A time.
  A wake that lands after the alarm rings at once. The deadline is always
  computed from the PCF85063A, so the drift never accumulates, the number
  of wakes is bounded by log2 of the sleep length, and a past deadline is
  never armed (esp-hal panics on it). Board check 6 (2026-12-06, one run at
  room temperature) measured RC_SLOW about 0.47 % fast, so the chip wakes
  early (3583 s for 3600 s, the 1.2 s boot included): the halving absorbs
  it and the stages are kept; the wake margin is about 0.5 % of the
  requested sleep, early (about 0.6 s at 2 min).
- A wake is a full boot: the normal `Board::init` brings the audio path
  up (codec muted, amplifier on GPIO46, unmute). The next alarm lives in
  the PCF85063A alarm registers, to the second, so it survives any reset.
  `AF` is the record that the alarm fired; stopping or snoozing the ring
  clears it and arms the next alarm before any sleep.
- Rejected: a ULP coprocessor bit-banging I2C on GPIO14/15 to watch the
  RTC during sleep (complex, shares the bus with a sleeping core) and
  rewiring the board.

### PWR key

- The firmware polls the AXP2101 IRQ status `0x49` (short press bit 3,
  long press bit 2) at a bounded rate, about 10 Hz, and clears exactly the
  bits it read as set by writing them back, never `0xFF`, which could drop
  a press latched between the read and the write. That includes bits 7, 1
  and 0, which latch too (board check 2), not only the key bits. A read
  with both key bits counts as a long press. It clears `0x49` at boot: a
  press made during deep sleep is latched but stale.
- The PMIC latches presses, so a short press between two polls is not
  lost. That is why it polls `0x49` rather than EXIO4: a raw level would
  need a faster poll to catch a short press.
- Each poll takes the shared bus lock with a timeout and is skipped on a
  timeout (ADR-0005, ADR-0009); it never blocks the UI loop. It reads the
  AXP2101 directly, never through the expander (ADR-0023).
- A long press seen by the firmware stops the pod into deep sleep, like
  BOOT, so an armed alarm survives. Only the hardware hold past OFFLEVEL
  cuts the power. That power-off stays enabled as the last resort for a
  hung firmware; the firmware never clears `0x22` bit 1. OFFLEVEL and
  IRQLEVEL (`0x27`) are t-231's to choose from board checks 1 and 2.

### After a stop

- BOOT long press, PWR long press or watchdog stop: deep sleep, VCC3V3
  stays on. With an alarm armed, the timer wakes the pod and it rings.
- PWR hold past OFFLEVEL, or a PMIC power-off for low voltage: everything
  but RTCLDO is cut. The PCF85063A keeps time, but nothing can power the
  ESP32 back on, so the alarm does not ring until PWR (or USB) powers the
  pod on. t-233 adds a low-battery rule for arming an alarm and reports a
  missed alarm at the next start (`0x21` and the stored alarm tell why).

## Consequences

- New drivers in `crates/theo-drivers`, HAL-independent with host tests:
  PCF85063A (t-236: time, alarm, `OS`, `AF`) and AXP2101 (t-237: power
  key, battery voltage, charge state, gauge percentage).
- ADR-0008 is amended: the power key is readable over I2C but cannot wake
  the chip, and deep sleep may also arm the RTC timer.
- An armed alarm keeps the pod in deep sleep rather than off, so battery
  life depends on the unmeasured sleep current (t-59).

## Board checks

All run on the `pmic-probe` build (t-238): `just pmic-probe <mode>`
flashes it and records a passive serial log in
`target/pmic-probe-<mode>.log` (overwritten by the next run of that mode),
only on explicit request. `watch` logs the boot reads, then `0x49` and
EXIO4/EXIO5 at 10 Hz, polled without clearing (so latched bits show as
repeated reads) until 10 s pass without a change, and a heartbeat every
10 s; a BOOT hold of 1 s or more stops with a 60 s timer. `set-rtc` sets
the PCF85063A to the build host's UTC time (taken before the build, so the
RTC lags by the build and flash time) and an alarm a day later first;
`sleep` runs the timed sleeps of check 6. The boot reads come before
anything writes the PMIC, the RTC or the expander, so they are the eFuse
defaults (if the PMIC lost power since the last write) and any press
latched in deep sleep; the probe then enables the key IRQs and the battery
ADC and gauge. Take the wake margin from the 1 h stage: the RTC's
whole seconds give about ±2 s. Note the power
source (battery, USB, both) of every run; checks 2–7 need a person at the
board.

Results of the 2026-12-06 run (USB, no battery; reported in the t-238
comments) are in the Status column. The PMIC was not power-cycled between
probe runs, so the boot reads may not be the eFuse defaults. Checks 4, 5
and 8 on battery need the battery, check 9 a multimeter; check 10 stays
with t-59.

| # | Check | Feeds | Pass | If it fails | Status |
| --- | --- | --- | --- | --- | --- |
| 1 | Read `0x22` (PWROFF_EN), `0x27` (levels), `0x41` (IRQ enable 1), and `0x20`/`0x21` (on/off causes, informational) at boot | PWR key, after a stop | `0x22` bit 1 set; `0x41` bits 3 and 2 set | Bit 1 clear: no hardware power-off, rewrite "After a stop". Enable bits clear: t-237 sets them at init | **Pass**: `0x22`=06 (bit 1 set), `0x41`=fc (bits 7–2 on, edge bits 1/0 off; read without a PMIC power cycle, so possibly not the default), `0x27`=14 (IRQLEVEL 1.5 s, OFFLEVEL 6 s, ONLEVEL 128 ms), `0x20`=04 (VBUS insert) |
| 2 | Poll `0x49` while pressing PWR for < 1 s, 2 s and > 2.5 s, with the poll paused during a press; clear the bits read and read again | PWR key, IRQLEVEL | Short press sets bit 3 only, holds past IRQLEVEL set bit 2, bits stay set while unpolled and clear on write | Change the press classification in t-231 | **Pass** for the < 1 s press and one 4.5 s hold (the 2 s hold not reported): the short press sets bit 3 on release; the hold sets bit 2 at 1.5 s while still held, and no bit 3 on release (`0x49` 83→87); bits latch until cleared. `0x49` bits 7/1/0 also latch (1/0 though not enabled) and stay after a 3/2-only clear |
| 3 | Press PWR during deep sleep, wake with BOOT, read `0x49` | PWR key | A latched bit appears and the boot clear removes it | — (confirms the boot clear) | **Pass** for bit 3: a short PWR press in deep sleep does not wake the chip (woken by the timer at 61 s, not BOOT); `0x49`=8b at boot, bit 3 latched; the 3/2-only boot clear leaves 83 (bits 7/1/0) |
| 4 | Hold PWR past OFFLEVEL, then plug USB | After a stop | The board powers on from VBUS | Only PWR powers it on: update the UI warning | **Pending**: needs the battery |
| 5 | Set the PCF85063A and an alarm, cut the PMIC with PWR, wait a timed interval on battery only, power on, read the time, `OS`, `AF` and the alarm | Time source | Time advanced by the elapsed time (±2 s), `OS` clear, alarm kept | RTC not kept on battery: the backup cell becomes required | **Pending**: needs the battery. First boot read `OS` set (`0x04`=81, clock never set); after `set-rtc`, `OS` clear |
| 6 | Timer sleeps of 60 s, 10 min and 1 h through `set_wakeup_deadline`, comparing the PCF85063A before and after; log the boot time | Wake staging | Error under half the sleep length (the staging bound) | Shorten the stages or stay up longer | **Pass**: 60 s→61 (+1), 600 s→598 (−2), 3600 s→3583 (−17, host serial agrees: 3582 s); all within bound; RC_SLOW ≈ 0.47 % fast; boot snapshot ≈ 1243 ms after the wake. Wake margin: 0.5 % early |
| 7 | Arm a 60 s deadline and GPIO0: one run left alone, one pressing BOOT before 60 s; also a BOOT stop with an alarm armed | Wake-up | Wake causes Timer and Ext1, the alarm rings after the stop | Rework the sleep path | Wake causes **pass**: BOOT wake = Ext1, 60 s timer wake = Timer; a PWR bit latched across the sleep. The alarm ringing after a BOOT stop was not exercised (no alarm armed): **pending** |
| 8 | Read `0x00`, `0x01`, `0x30`, `0x18`, `0x34/0x35`, `0xA4` on battery, on USB and on USB without battery | Battery | Plausible pack voltage, percentage follows it, battery-present bit right | t-237 enables the ADC/gauge itself | USB without battery: battery-present bit **pass** (`battery_present` false; vbat garbage 5–16377 mV, so ignore vbat/gauge without a battery). USB with battery (2026-12-15): **pass** (`battery_present` and `vbus_good` true, charging CC, 4033–4035 mV, gauge 65 %; t-272 shows it). Battery only (2026-12-18, status bar): **pass** (USB bolt clears on unplug, level kept, gauge falls); low colour and cable-unplugged alarm deferred (t-438) |
| 9 | VCC-RTC voltage with a multimeter | EXIO5 level, RTC supply | 0.9–5.5 V, and above the TCA9554 high input level if EXIO5 is read | Do not read EXIO5 | **Pending**: needs a multimeter. EXIO5 read 0 throughout, inconclusive: `0x49` bit 7 stays latched and may hold IRQ low |
| 10 | Sleep current | Battery life | — | Needs an instrument (t-59); accepted as unknown | Unmeasured (t-59) |
