//! HAL-independent PCF85063A real-time clock driver.
//!
//! - [`Pcf85063a`]: reads and sets the time, the alarm registers and the
//!   alarm flag, over any `embedded-hal-async` [`I2c`] bus.
//! - [`Alarm`]: which of second, minute, hour, day and weekday the alarm
//!   matches.
//! - [`Error`]: bus failures, or register contents that are not a time.
//!
//! Times are [`DateTime`]s, whole seconds of years 2000 to 2099. `OS` (bit 7
//! of `Seconds`) means the oscillator stopped, so the time is lost:
//! [`Pcf85063a::time`] then returns `None`, and [`Pcf85063a::set_time`]
//! clears it (ADR-0035). `set_time` also leaves the clock running in
//! 24-hour mode, whatever `Control_1` held. The registers come from NXP
//! PCF85063A Rev. 7.

use core::fmt;

use embedded_hal_async::i2c::I2c;

use crate::datetime::DateTime;

/// 7-bit I2C address of the PCF85063A.
pub const ADDRESS: u8 = 0x51;

const REGISTER_CONTROL_1: u8 = 0x00;
const REGISTER_CONTROL_2: u8 = 0x01;
/// `Seconds` to `Years` (7 registers).
const REGISTER_SECONDS: u8 = 0x04;
/// `Second_alarm` to `Weekday_alarm` (5 registers).
const REGISTER_SECOND_ALARM: u8 = 0x0B;

/// `Control_1` bit 7: external clock test mode (`CLKOUT` becomes an input).
const CONTROL_1_EXT_TEST: u8 = 0x80;
/// `Control_1` bit 5: the clock is stopped and its prescaler held at 0.
const CONTROL_1_STOP: u8 = 0x20;
/// `Control_1` bit 1: 12-hour mode.
const CONTROL_1_12_HOUR: u8 = 0x02;
/// `Control_2` bit 7: alarm interrupt enable.
const CONTROL_2_AIE: u8 = 0x80;
/// `Control_2` bit 6: alarm flag. Writing 0 clears it, 1 leaves it as is.
const CONTROL_2_AF: u8 = 0x40;
/// `Control_2` bit 3: timer flag, written like `AF`.
const CONTROL_2_TF: u8 = 0x08;
/// `Seconds` bit 7: the oscillator stopped.
const SECONDS_OS: u8 = 0x80;
/// Alarm register bit 7 (`AEN_x`): this field is ignored by the alarm.
const ALARM_DISABLED: u8 = 0x80;

/// Bits holding a value in `Seconds` to `Years`; the others are unused.
const TIME_MASKS: [u8; 7] = [0x7F, 0x7F, 0x3F, 0x3F, 0x07, 0x1F, 0xFF];

/// Failure while talking to the PCF85063A.
#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// An I2C transfer failed.
    Bus(E),
    /// The time registers do not hold a valid 24-hour time.
    InvalidTime,
    /// An alarm field is out of range, or reads back as one.
    InvalidAlarm,
}

impl<E: fmt::Debug> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bus(error) => write!(f, "RTC I2C transfer failed: {error:?}"),
            Self::InvalidTime => write!(f, "RTC registers hold no valid time"),
            Self::InvalidAlarm => write!(f, "RTC alarm field out of range"),
        }
    }
}

impl<E: fmt::Debug> core::error::Error for Error<E> {}

/// Fields the alarm compares with the clock; `None` fields are ignored.
///
/// The alarm fires when every enabled field first matches; with none
/// enabled it never fires. Hours are in 24-hour mode, weekdays as in
/// [`DateTime::weekday`]. The chip does not check the day against the
/// month: day 31 never matches in a 30-day month.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alarm {
    /// Second, 0 to 59.
    pub second: Option<u8>,
    /// Minute, 0 to 59.
    pub minute: Option<u8>,
    /// Hour, 0 to 23.
    pub hour: Option<u8>,
    /// Day of the month, 1 to 31.
    pub day: Option<u8>,
    /// Day of the week, 0 (Sunday) to 6.
    pub weekday: Option<u8>,
}

impl Alarm {
    /// An alarm that never fires.
    pub const DISABLED: Self = Self {
        second: None,
        minute: None,
        hour: None,
        day: None,
        weekday: None,
    };

    /// Fires on `day` of the month at `hour:minute:second`.
    pub const fn at(day: u8, hour: u8, minute: u8, second: u8) -> Self {
        Self {
            second: Some(second),
            minute: Some(minute),
            hour: Some(hour),
            day: Some(day),
            weekday: None,
        }
    }

    /// Whether any field is compared.
    pub fn is_enabled(self) -> bool {
        self.fields().iter().any(Option::is_some)
    }

    fn fields(self) -> [Option<u8>; 5] {
        [self.second, self.minute, self.hour, self.day, self.weekday]
    }
}

/// Valid range of each alarm register, in register order.
const ALARM_RANGES: [(u8, u8); 5] = [(0, 59), (0, 59), (0, 23), (1, 31), (0, 6)];
/// Bits holding a value in each alarm register, below `AEN_x`.
const ALARM_MASKS: [u8; 5] = [0x7F, 0x7F, 0x3F, 0x3F, 0x07];

/// PCF85063A at [`ADDRESS`].
#[derive(Debug)]
pub struct Pcf85063a<I> {
    i2c: I,
}

impl<I: I2c> Pcf85063a<I> {
    /// Drives the RTC over `i2c`.
    pub fn new(i2c: I) -> Self {
        Self { i2c }
    }

    /// Releases the underlying bus.
    pub fn release(self) -> I {
        self.i2c
    }

    /// Reads the time, or `None` if it was lost or the clock is stopped.
    ///
    /// The time is lost when the oscillator stopped (`OS`). A stopped
    /// clock (`STOP`) is left by an interrupted [`Self::set_time`].
    /// `Control_1` and the time registers are read in one burst, which the
    /// chip keeps consistent across a seconds carry.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidTime`] if the clock is in 12-hour mode or the
    /// registers are not a valid date, or the I2C error of a failed read.
    pub async fn time(&mut self) -> Result<Option<DateTime>, Error<I::Error>> {
        let mut raw = [0; 11];
        self.i2c
            .write_read(ADDRESS, &[REGISTER_CONTROL_1], &mut raw)
            .await
            .map_err(Error::Bus)?;
        let control_1 = raw[0];
        let mut fields = [0; 7];
        fields.copy_from_slice(&raw[usize::from(REGISTER_SECONDS)..]);
        if fields[0] & SECONDS_OS != 0 || control_1 & CONTROL_1_STOP != 0 {
            return Ok(None);
        }
        if control_1 & CONTROL_1_12_HOUR != 0 {
            return Err(Error::InvalidTime);
        }
        let mut decoded = [0; 7];
        for ((slot, value), mask) in decoded.iter_mut().zip(fields).zip(TIME_MASKS) {
            *slot = bcd_to_binary(value & mask).ok_or(Error::InvalidTime)?;
        }
        // The weekday register is derived from the date, so it is not read.
        let [second, minute, hour, day, _, month, year] = decoded;
        DateTime::new(2000 + u16::from(year), month, day, hour, minute, second)
            .map(Some)
            .ok_or(Error::InvalidTime)
    }

    /// Sets the time, clearing the oscillator-stop flag.
    ///
    /// Follows the datasheet sequence: set `STOP`, write the time in one
    /// burst from `Seconds`, clear `STOP`. Stopping also resets the
    /// prescaler, so the next second starts on the write. The clock is left
    /// running in 24-hour mode, out of test mode, its other `Control_1`
    /// bits kept. The weekday register is derived from the date. Feed it
    /// only a trusted UTC (ADR-0018, ADR-0035).
    ///
    /// # Errors
    ///
    /// Returns the I2C error of a failed access. If it fails after `STOP`
    /// was set, [`Self::time`] returns `None` until the next `set_time`.
    pub async fn set_time(&mut self, time: DateTime) -> Result<(), Error<I::Error>> {
        let control_1 = self.read_register(REGISTER_CONTROL_1).await?
            & !(CONTROL_1_EXT_TEST | CONTROL_1_12_HOUR | CONTROL_1_STOP);
        self.write_register(REGISTER_CONTROL_1, control_1 | CONTROL_1_STOP)
            .await?;
        self.i2c
            .write(
                ADDRESS,
                &[
                    REGISTER_SECONDS,
                    binary_to_bcd(time.second()),
                    binary_to_bcd(time.minute()),
                    binary_to_bcd(time.hour()),
                    binary_to_bcd(time.day()),
                    time.weekday(),
                    binary_to_bcd(time.month()),
                    binary_to_bcd(time.year_of_century()),
                ],
            )
            .await
            .map_err(Error::Bus)?;
        self.write_register(REGISTER_CONTROL_1, control_1).await
    }

    /// Reads the alarm registers.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidAlarm`] if an enabled field is not a valid
    /// value, or the I2C error of a failed read.
    pub async fn alarm(&mut self) -> Result<Alarm, Error<I::Error>> {
        let mut raw = [0; 5];
        self.i2c
            .write_read(ADDRESS, &[REGISTER_SECOND_ALARM], &mut raw)
            .await
            .map_err(Error::Bus)?;
        let mut fields = [None; 5];
        for (((field, value), mask), (low, high)) in fields
            .iter_mut()
            .zip(raw)
            .zip(ALARM_MASKS)
            .zip(ALARM_RANGES)
        {
            if value & ALARM_DISABLED != 0 {
                continue;
            }
            let binary = bcd_to_binary(value & mask)
                .filter(|v| (low..=high).contains(v))
                .ok_or(Error::InvalidAlarm)?;
            *field = Some(binary);
        }
        let [second, minute, hour, day, weekday] = fields;
        Ok(Alarm {
            second,
            minute,
            hour,
            day,
            weekday,
        })
    }

    /// Writes the alarm and arms its interrupt if any field is compared.
    ///
    /// The interrupt is disarmed and the alarm flag cleared before the
    /// fields are written, so a half-written alarm never raises `INT`; a
    /// previous alarm's flag is lost, so read [`Self::alarm_fired`] first
    /// to report a missed alarm. A field that matches between the write
    /// and the re-arm keeps its flag.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidAlarm`] before writing anything if a field
    /// is out of range, or the I2C error of a failed access (the interrupt
    /// may then be left disarmed).
    pub async fn set_alarm(&mut self, alarm: Alarm) -> Result<(), Error<I::Error>> {
        let mut burst = [REGISTER_SECOND_ALARM, 0, 0, 0, 0, 0];
        for ((slot, field), (low, high)) in
            burst[1..].iter_mut().zip(alarm.fields()).zip(ALARM_RANGES)
        {
            *slot = match field {
                None => ALARM_DISABLED,
                Some(value) if (low..=high).contains(&value) => binary_to_bcd(value),
                Some(_) => return Err(Error::InvalidAlarm),
            };
        }
        // TF written as 1 keeps the timer flag.
        let disarmed = (self.read_register(REGISTER_CONTROL_2).await?
            & !(CONTROL_2_AIE | CONTROL_2_AF))
            | CONTROL_2_TF;
        self.write_register(REGISTER_CONTROL_2, disarmed).await?;
        self.i2c.write(ADDRESS, &burst).await.map_err(Error::Bus)?;
        if !alarm.is_enabled() {
            return Ok(());
        }
        // AF written as 1 keeps a match that happened since the disarm.
        self.write_register(REGISTER_CONTROL_2, disarmed | CONTROL_2_AIE | CONTROL_2_AF)
            .await
    }

    /// Disables the alarm and its interrupt, and clears the alarm flag.
    ///
    /// # Errors
    ///
    /// Returns the I2C error of a failed access.
    pub async fn disable_alarm(&mut self) -> Result<(), Error<I::Error>> {
        self.set_alarm(Alarm::DISABLED).await
    }

    /// Whether the alarm fired since its flag was last cleared.
    ///
    /// # Errors
    ///
    /// Returns the I2C error if the read fails.
    pub async fn alarm_fired(&mut self) -> Result<bool, Error<I::Error>> {
        Ok(self.read_register(REGISTER_CONTROL_2).await? & CONTROL_2_AF != 0)
    }

    /// Clears the alarm flag, leaving the alarm and its interrupt armed.
    ///
    /// Call it after [`Self::alarm_fired`] reports the alarm: the flag
    /// holds `INT` low until cleared.
    ///
    /// # Errors
    ///
    /// Returns the I2C error of a failed access.
    pub async fn clear_alarm_flag(&mut self) -> Result<(), Error<I::Error>> {
        let control_2 = self.read_register(REGISTER_CONTROL_2).await?;
        // TF written as 1 keeps the timer flag.
        self.write_register(
            REGISTER_CONTROL_2,
            (control_2 & !CONTROL_2_AF) | CONTROL_2_TF,
        )
        .await
    }

    async fn read_register(&mut self, register: u8) -> Result<u8, Error<I::Error>> {
        let mut value = [0];
        self.i2c
            .write_read(ADDRESS, &[register], &mut value)
            .await
            .map_err(Error::Bus)?;
        Ok(value[0])
    }

    /// Writes one register. In `Control_2` the chip ANDs the flag bits with
    /// their current value, so a flag written as 1 keeps whatever it holds,
    /// even if it was set after the read.
    async fn write_register(&mut self, register: u8, value: u8) -> Result<(), Error<I::Error>> {
        self.i2c
            .write(ADDRESS, &[register, value])
            .await
            .map_err(Error::Bus)
    }
}

/// Decodes a packed BCD byte, or `None` if a digit is above 9.
fn bcd_to_binary(value: u8) -> Option<u8> {
    let (tens, units) = (value >> 4, value & 0x0F);
    (tens <= 9 && units <= 9).then_some(tens * 10 + units)
}

/// Encodes 0 to 99 as packed BCD.
fn binary_to_bcd(value: u8) -> u8 {
    ((value / 10) << 4) | (value % 10)
}
