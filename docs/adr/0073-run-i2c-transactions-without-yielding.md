# ADR-0073: Run I2C transactions without yielding

- Status: Accepted
- Date: 2026-12-23
- Related: t-491; ADR-0005 (shared async I2C bus), ADR-0070 (frame DMA
  spin; TLS records hold core0), ADR-0009 (bounded waits)

## Context

During a full sync, IMU, touch and PMIC reads failed now and then with
`I2c(Timeout)`, then recovered on the next read.

esp-hal runs a `write_read` as a write, a pause with SCL held low until
software resumes the controller, then a read. In async mode the resume
waits for the task's next poll. The controller's state machine gives up
after 2^23 clock cycles, about 210 ms at 40 MHz (`FsmTimeout`, esp-hal's
default and the maximum). The 13 ms bus timeout (`BusCycles(1000)`) does
not fire during this pause: the controller itself holds SCL.
A sync holds core0 for up to 455 ms in one poll (TLS records, ADR-0070).

Board checks (`frame-stats` build with timing instrumentation):

- idle, 59 core0 stalls of 13 to 600 ms over 30 min: no failure;
- a task holding core0 30 ms at every poll: transactions took 120 to
  515 ms end to end, all succeeded (no single pause near 210 ms);
- the same task holding it 150 or 300 ms at every poll: every IMU and
  touch read failed, after 300 to 900 ms (pauses of one or more holds);
- a sync: the 4 failures each followed a 455 ms stall.

## Decision

Devices on the shared bus use `theo_drivers::AtomicI2cDevice`: it waits
for the bus asynchronously, as before, then runs the whole transaction
with esp-hal's **blocking** I2C. The controller never waits for the
executor between operations. With nothing left to await, `with_timeout`
cannot cut a transfer short, so the bus also gets esp-hal's software
timeout: 50 ms per transaction (`SoftwareTimeout::Transaction`), over
500 bytes at 100 kHz.

This amends ADR-0005, which chose async transfers so that touch polling
would not stall the executor: only the transfer itself now blocks, never
the wait for the bus.

## Consequences

- Board check after the change (2026-12-23): the task holding core0
  150 then 300 ms at every poll, 20 s each, left every IMU, touch and
  PMIC read succeeding; a full sync of 11 feeds had no I2C failure (4
  before). That sync's stalls stayed under 100 ms, so the held-core0 run
  is the decisive check.
- A transaction holds its core for its bytes on the wire, about 90 µs a
  byte at 100 kHz: under 1 ms for an IMU or touch read, so transfers on
  this bus stay short. A device stretching SCL holds it at most the
  13 ms bus timeout; any other stall, the 50 ms software timeout (then
  esp-hal's bus clear, at most 50 ms more).
- An interrupt or a higher-priority thread can still preempt core0
  between two operations; not measured, but far shorter than the
  hundreds of milliseconds of an executor poll.
- The ~210 ms state-machine timeout no longer depends on core0's load,
  but the stall itself still delays touch and frames (ADR-0070).
- Errors are esp-hal's `Error` directly, no longer wrapped in
  `I2cDeviceError`.
- Alternative left aside: the I2C users (input, battery, RTC, codec) on a
  higher-priority interrupt executor; heavier, for transfers this short.
