//! The I2C bus shared by the expander, the touch controller, the IMU
//! and the AXP2101 PMIC.
//!
//! - [`I2cBus`], [`I2cDevice`]: the bus, locked per transaction, and one
//!   device's handle on it (ADR-0005); a transaction runs without yielding
//!   (ADR-0073).
//! - `init`: frees the bus, then starts the controller on it (t-84).

use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex,
    mutex::{Mutex, MutexGuard},
};
use esp_hal::{
    Async,
    delay::Delay,
    gpio::{DriveMode, Flex, InputConfig, OutputConfig, Pin, Pull},
    i2c::master::{BusTimeout, Config, I2c, SoftwareTimeout},
    peripherals::{GPIO14, GPIO15, I2C0},
};
use static_cell::StaticCell;
use theo_drivers::{AtomicI2cDevice, BusClear, LockBus, clear_i2c_bus};

/// I2C bus timeout: at least 10 ms of SCL unchanged at 100 kHz.
///
/// esp-hal rounds it up to a power of two of clock cycles (about 13 ms).
/// A timed-out transfer fails and esp-hal clocks the bus free. The ESP32-S3
/// default disables it: a device holding SCL low would hang every transfer
/// on the bus (t-20).
const TIMEOUT: BusTimeout = BusTimeout::BusCycles(1000);

/// Bound on a whole transaction, checked while it blocks (ADR-0073).
///
/// The bus timeout ends a stuck SCL, not every stall of the controller;
/// with nothing to await, `with_timeout` (ADR-0009) cannot cut a blocking
/// transfer short. 50 ms is over 500 bytes at 100 kHz, far above any
/// transfer on this bus.
const TRANSACTION_TIMEOUT: SoftwareTimeout =
    SoftwareTimeout::Transaction(esp_hal::time::Duration::from_millis(50));

/// I2C0 on GPIO15 (SDA) / GPIO14 (SCL), locked per transaction.
///
/// A newtype only to implement [`LockBus`]: the lock is awaited, the
/// transaction then runs blocking (ADR-0073).
///
/// The TCA9554 expander (0x20), the touch controller, the IMU and the
/// AXP2101 PMIC (0x34) share it.
pub struct I2cBus(Mutex<CriticalSectionRawMutex, I2c<'static, Async>>);

// Waiting for the bus yields; the transaction then runs blocking
// (ADR-0073): resumed late by a busy core0, an async one outlasts the
// controller's ~210 ms state-machine timeout (t-491).
impl LockBus for I2cBus {
    type Bus = I2c<'static, Async>;
    type Guard<'a> = MutexGuard<'a, CriticalSectionRawMutex, I2c<'static, Async>>;

    fn lock(&self) -> impl Future<Output = Self::Guard<'_>> {
        self.0.lock()
    }
}

/// One device's handle on [`I2cBus`]; implements `embedded-hal-async` I2C.
///
/// `Board::init` creates one per driver from the static bus. The expander
/// has a single handle, shared as `Expander`: its read-modify-writes are
/// not atomic across handles (ADR-0005).
pub type I2cDevice = AtomicI2cDevice<'static, I2cBus>;

/// Frees the bus on `scl` and `sda`, then starts I2C0 on them.
///
/// A reset of the chip mid-transfer (a watchdog reset, ADR-0009) can leave
/// a device holding SDA; the early stop parks the board over this bus.
/// The pin types fix the wiring, so the lines cannot be swapped.
///
/// # Panics
///
/// Panics if esp-hal rejects the bus configuration, or if called twice.
pub(super) fn init(
    i2c0: I2C0<'static>,
    mut scl: GPIO14<'static>,
    mut sda: GPIO15<'static>,
) -> &'static I2cBus {
    free(scl.reborrow(), sda.reborrow());
    let i2c = I2c::new(
        i2c0,
        Config::default()
            .with_timeout(TIMEOUT)
            .with_software_timeout(TRANSACTION_TIMEOUT),
    )
    .unwrap()
    .with_sda(sda)
    .with_scl(scl)
    .into_async();
    // In `.bss`: internal RAM, never PSRAM, and initialized only once.
    static I2C_BUS: StaticCell<I2cBus> = StaticCell::new();
    I2C_BUS.init(I2cBus(Mutex::new(i2c)))
}

/// Frees the bus on `scl` and `sda` before the controller takes them.
///
/// The lines are open-drain with pull-ups, as on the bus; the level is set
/// high before the output is enabled, so taking them drives nothing. A
/// device the last reset left mid-transfer lets SDA go after a few clock
/// pulses (`clear_i2c_bus`). Best effort: a line that stays low is
/// logged, and the transfers that follow fail within the bus timeout,
/// after which esp-hal clears the bus in hardware.
fn free(scl: impl Pin, sda: impl Pin) {
    let mut scl = open_drain(scl);
    let mut sda = open_drain(sda);
    match clear_i2c_bus(&mut scl, &mut sda, &mut Delay::new()) {
        Ok(BusClear::Idle) => {}
        Ok(BusClear::Cleared { pulses }) => {
            log::warn!("I2C bus held by a device, freed after {pulses} clock pulses");
        }
        Err(error) => log::error!("I2C bus cannot be freed: {error}"),
    }
}

/// `pin` as an open-drain line that reads back its level, released high.
fn open_drain<'d>(pin: impl Pin + 'd) -> Flex<'d> {
    let mut line = Flex::new(pin);
    line.set_high();
    line.apply_output_config(
        &OutputConfig::default()
            .with_drive_mode(DriveMode::OpenDrain)
            .with_pull(Pull::Up),
    );
    line.apply_input_config(&InputConfig::default().with_pull(Pull::Up));
    line.set_input_enable(true);
    line.set_output_enable(true);
    line
}
