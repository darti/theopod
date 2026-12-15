//! HAL-independent AXP2101 power management driver: power key and battery.
//!
//! - [`Axp2101`]: polls and clears power-key presses, reads and sets the
//!   key timings, reads the power-on/off causes and the battery state,
//!   over any `embedded-hal-async` [`I2c`] bus at [`ADDRESS`].
//! - [`PowerKeyPress`]: a short or long press latched by the PMIC.
//! - [`KeyLevels`], [`IrqLevel`], [`OffLevel`], [`OnLevel`]: key timings.
//! - [`PowerOffConfig`], [`PowerOnCause`], [`PowerOffCause`]: hardware
//!   power-off and what last powered the PMIC on and off.
//! - [`PowerStatus`], [`CurrentDirection`], [`ChargerState`]: USB, battery
//!   and charger state; [`BatteryState`]: level and USB power, for display.
//! - [`Error`]: bus failures.
//!
//! The PMIC debounces the key itself and latches presses in IRQ status 1
//! (`0x49`, write 1 to clear) until read, so a poll loses none; presses of
//! the same kind within one poll interval merge into one.
//!
//! The driver holds no timeout: callers bound each call (ADR-0009). Its
//! read-modify-writes assume it is the PMIC's only owner.
//! Registers and bits: `docs/agents/board-wiring.md` ("PMIC, RTC and
//! wake-up"); decisions: ADR-0035.

use core::fmt;

use embedded_hal_async::i2c::I2c;

mod types;

pub use types::{
    BatteryState, ChargerState, CurrentDirection, IrqLevel, KeyLevels, OffLevel, OnLevel,
    PowerKeyPress, PowerOffCause, PowerOffConfig, PowerOnCause, PowerStatus,
};

/// 7-bit I2C address of the AXP2101.
pub const ADDRESS: u8 = 0x34;

const REGISTER_STATUS1: u8 = 0x00;
const REGISTER_STATUS2: u8 = 0x01;
const REGISTER_GAUGE_ENABLE: u8 = 0x18;
const REGISTER_POWER_ON_STATUS: u8 = 0x20;
const REGISTER_POWER_OFF_STATUS: u8 = 0x21;
const REGISTER_POWER_OFF_ENABLE: u8 = 0x22;
const REGISTER_KEY_LEVELS: u8 = 0x27;
const REGISTER_ADC_ENABLE: u8 = 0x30;
const REGISTER_VBAT_HIGH: u8 = 0x34;
const REGISTER_VBAT_LOW: u8 = 0x35;
/// IRQ enable 1 (XPowersLib `INTEN2`).
const REGISTER_IRQ_ENABLE1: u8 = 0x41;
/// IRQ status 1 (XPowersLib `INTSTS2`), write 1 to clear.
const REGISTER_IRQ_STATUS1: u8 = 0x49;
const REGISTER_BATTERY_PERCENT: u8 = 0xA4;

/// IRQ enable/status 1: power key short press.
const KEY_SHORT: u8 = 1 << 3;
/// IRQ enable/status 1: power key long press (held past IRQLEVEL).
const KEY_LONG: u8 = 1 << 2;
const KEY_BITS: u8 = KEY_SHORT | KEY_LONG;

/// `0x27` bits 5:4 IRQLEVEL and 3:2 OFFLEVEL.
const LEVELS_IRQ_SHIFT: u8 = 4;
const LEVELS_OFF_SHIFT: u8 = 2;
const LEVELS_IRQ_OFF_MASK: u8 = (0b11 << LEVELS_IRQ_SHIFT) | (0b11 << LEVELS_OFF_SHIFT);

const POWER_OFF_ENABLE: u8 = 1 << 1;
const POWER_OFF_RESTART: u8 = 1 << 0;

const ADC_VBAT_ENABLE: u8 = 1 << 0;
const GAUGE_ENABLE: u8 = 1 << 3;

/// Highest gauge percentage; the register holds a full byte.
const MAX_PERCENT: u8 = 100;

/// `vbat[13:8]` in `0x34` bits 5:0.
const VBAT_HIGH_MASK: u8 = 0x3F;
/// Low-byte reads before the voltage is taken as is.
const VBAT_READ_ATTEMPTS: usize = 3;

/// Failure while talking to the AXP2101.
#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// An I2C transfer failed.
    Bus(E),
}

impl<E: fmt::Debug> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "pmic i2c transfer failed: {error:?}"),
        }
    }
}

impl<E: fmt::Debug> core::error::Error for Error<E> {}

/// AXP2101 at [`ADDRESS`].
#[derive(Debug)]
pub struct Axp2101<I> {
    i2c: I,
}

impl<I: I2c> Axp2101<I> {
    /// Drives the PMIC over `i2c`.
    pub fn new(i2c: I) -> Self {
        Self { i2c }
    }

    /// Releases the underlying bus.
    pub fn release(self) -> I {
        self.i2c
    }

    /// Returns the press latched since the last poll and clears it.
    ///
    /// Clears exactly the key bits read as set, never the others: a press
    /// latched between the read and the write stays for the next poll
    /// (ADR-0035). Both bits set count as a long press.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read or the clear fails. Delivery is
    /// at least once: after a failed or cancelled clear the press is
    /// reported again by the next poll.
    pub async fn poll_power_key(&mut self) -> Result<Option<PowerKeyPress>, Error<I::Error>> {
        let latched = self.read(REGISTER_IRQ_STATUS1).await? & KEY_BITS;
        if latched == 0 {
            return Ok(None);
        }
        self.write(REGISTER_IRQ_STATUS1, latched).await?;
        Ok(Some(if latched & KEY_LONG != 0 {
            PowerKeyPress::Long
        } else {
            PowerKeyPress::Short
        }))
    }

    /// Clears stale presses, e.g. made during deep sleep, at boot.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read or the clear fails.
    pub async fn clear_power_key(&mut self) -> Result<(), Error<I::Error>> {
        self.poll_power_key().await.map(drop)
    }

    /// Enables the short- and long-press IRQs, on by default, if cleared.
    ///
    /// Other enable bits are kept; nothing is written when both are set.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read or the write fails.
    pub async fn enable_power_key_irqs(&mut self) -> Result<(), Error<I::Error>> {
        self.set_bits(REGISTER_IRQ_ENABLE1, KEY_BITS).await
    }

    /// Reads the power key timings.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read fails.
    pub async fn key_levels(&mut self) -> Result<KeyLevels, Error<I::Error>> {
        let raw = self.read(REGISTER_KEY_LEVELS).await?;
        Ok(KeyLevels {
            irq: IrqLevel::from_bits(raw >> LEVELS_IRQ_SHIFT),
            off: OffLevel::from_bits(raw >> LEVELS_OFF_SHIFT),
            on: OnLevel::from_bits(raw),
        })
    }

    /// Sets the long-press and power-off thresholds, keeping ONLEVEL.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read or the write fails; nothing is
    /// written after a failed read.
    pub async fn set_key_levels(
        &mut self,
        irq: IrqLevel,
        off: OffLevel,
    ) -> Result<(), Error<I::Error>> {
        let raw = self.read(REGISTER_KEY_LEVELS).await?;
        let levels = (irq.bits() << LEVELS_IRQ_SHIFT) | (off.bits() << LEVELS_OFF_SHIFT);
        self.write(REGISTER_KEY_LEVELS, (raw & !LEVELS_IRQ_OFF_MASK) | levels)
            .await
    }

    /// Reads whether a hold past OFFLEVEL powers the PMIC off.
    ///
    /// Read-only by design: the firmware never changes `0x22` (ADR-0035).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read fails.
    pub async fn power_off_config(&mut self) -> Result<PowerOffConfig, Error<I::Error>> {
        let raw = self.read(REGISTER_POWER_OFF_ENABLE).await?;
        Ok(PowerOffConfig {
            enabled: raw & POWER_OFF_ENABLE != 0,
            restart: raw & POWER_OFF_RESTART != 0,
        })
    }

    /// Reads what last powered the PMIC on.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read fails.
    pub async fn power_on_cause(&mut self) -> Result<PowerOnCause, Error<I::Error>> {
        self.read(REGISTER_POWER_ON_STATUS).await.map(PowerOnCause)
    }

    /// Reads what last powered the PMIC off.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read fails.
    pub async fn power_off_cause(&mut self) -> Result<PowerOffCause, Error<I::Error>> {
        self.read(REGISTER_POWER_OFF_STATUS)
            .await
            .map(PowerOffCause)
    }

    /// Reads the USB, battery and charger state.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if a read fails.
    pub async fn status(&mut self) -> Result<PowerStatus, Error<I::Error>> {
        let status1 = self.read(REGISTER_STATUS1).await?;
        let status2 = self.read(REGISTER_STATUS2).await?;
        Ok(PowerStatus::from_registers(status1, status2))
    }

    /// Reads the battery voltage in millivolts.
    ///
    /// The two bytes are read one at a time, as XPowersLib does. The high
    /// byte is read again after each low byte, and the pair re-read while
    /// it changes, up to 3 times; a value is torn only if the ADC carries
    /// into the high byte during each of those attempts.
    /// The value is meaningless without a battery
    /// ([`PowerStatus::battery_present`]).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if a read fails.
    pub async fn battery_voltage_mv(&mut self) -> Result<u16, Error<I::Error>> {
        let mut high = self.read(REGISTER_VBAT_HIGH).await? & VBAT_HIGH_MASK;
        let mut low = 0;
        for _ in 0..VBAT_READ_ATTEMPTS {
            low = self.read(REGISTER_VBAT_LOW).await?;
            let high_again = self.read(REGISTER_VBAT_HIGH).await? & VBAT_HIGH_MASK;
            if high_again == high {
                break;
            }
            high = high_again;
        }
        Ok(u16::from_be_bytes([high, low]))
    }

    /// Reads the fuel gauge's battery percentage.
    ///
    /// Meaningless without a battery ([`PowerStatus::battery_present`]).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if the read fails.
    pub async fn battery_percent(&mut self) -> Result<u8, Error<I::Error>> {
        self.read(REGISTER_BATTERY_PERCENT).await
    }

    /// Reads the battery level and whether USB powers the board.
    ///
    /// The gauge is read only with a battery present, as it is garbage
    /// without one (ADR-0035 board check 8), and clamped to 100.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] if a read fails.
    pub async fn battery_state(&mut self) -> Result<BatteryState, Error<I::Error>> {
        let status = self.status().await?;
        let percent = if status.battery_present {
            Some(self.battery_percent().await?.min(MAX_PERCENT))
        } else {
            None
        };
        Ok(BatteryState {
            percent,
            usb_power: status.vbus_good,
        })
    }

    /// Enables the battery voltage ADC and the gauge, on by default, if
    /// cleared.
    ///
    /// Other bits are kept; nothing is written to a register whose bit is
    /// already set.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Bus`] for the first failed access; the ADC may then
    /// be enabled without the gauge. Safe to retry.
    pub async fn enable_battery_measurement(&mut self) -> Result<(), Error<I::Error>> {
        self.set_bits(REGISTER_ADC_ENABLE, ADC_VBAT_ENABLE).await?;
        self.set_bits(REGISTER_GAUGE_ENABLE, GAUGE_ENABLE).await
    }

    /// Sets `bits` in `register`, writing only if one is clear.
    async fn set_bits(&mut self, register: u8, bits: u8) -> Result<(), Error<I::Error>> {
        let raw = self.read(register).await?;
        if raw & bits == bits {
            return Ok(());
        }
        self.write(register, raw | bits).await
    }

    async fn read(&mut self, register: u8) -> Result<u8, Error<I::Error>> {
        let mut value = [0];
        self.i2c
            .write_read(ADDRESS, &[register], &mut value)
            .await
            .map_err(Error::Bus)?;
        Ok(value[0])
    }

    async fn write(&mut self, register: u8, value: u8) -> Result<(), Error<I::Error>> {
        self.i2c
            .write(ADDRESS, &[register, value])
            .await
            .map_err(Error::Bus)
    }
}
