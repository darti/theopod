//! ES8311 codec on the shared I2C bus (t-164, t-201, ADR-0026).
//!
//! The init follows Waveshare's `es8311.c` (`es8311_init`, coefficients for
//! MCLK = 256 x Fs from the pin, slave, 16-bit I2S); the same registers
//! serve 44.1 and 48 kHz since only the ratio matters. The codec answers at
//! 0x18 on the shared I2C bus, so it is driven from core0 only (ADR-0005).

use embedded_hal_async::i2c::I2c as _;

use super::I2cDevice;

/// The codec's I2C address.
pub const ADDRESS: u8 = 0x18;

/// The ES8311 on one shared-bus handle.
pub struct Es8311(I2cDevice);

impl Es8311 {
    /// Wraps the codec's bus handle.
    pub fn new(device: I2cDevice) -> Self {
        Self(device)
    }

    pub async fn write(&mut self, reg: u8, value: u8) -> Result<(), &'static str> {
        self.0
            .write(ADDRESS, &[reg, value])
            .await
            .map_err(|_| "i2c write")
    }

    pub async fn read(&mut self, reg: u8) -> Result<u8, &'static str> {
        let mut value = [0];
        self.0
            .write_read(ADDRESS, &[reg], &mut value)
            .await
            .map_err(|_| "i2c read")?;
        Ok(value[0])
    }

    async fn update(&mut self, reg: u8, keep: u8, set: u8) -> Result<(), &'static str> {
        let value = self.read(reg).await? & keep | set;
        self.write(reg, value).await
    }

    /// `es8311_init` for MCLK 256 x Fs from the pin, slave, 16-bit; leaves
    /// the DAC muted so the amplifier can come up silently.
    pub async fn init(&mut self) -> Result<(), &'static str> {
        for value in [0x1f, 0x00, 0x80] {
            self.write(0x00, value).await?;
        }
        self.write(0x01, 0x3f).await?; // all clocks on, MCLK from the pin
        // Coefficients {12288000, 48000}: pre_div 1, mult 0, adc/dac_div 1,
        // fs_mode 0, lrck 0x00ff, bclk_div 4, osr 0x10.
        self.update(0x02, 0x07, 0).await?;
        self.write(0x03, 0x10).await?;
        self.write(0x04, 0x10).await?;
        self.write(0x05, 0x00).await?;
        self.update(0x06, 0xc0, 4 - 1).await?; // SCLK not inverted
        self.update(0x07, 0xc0, 0x00).await?;
        self.write(0x08, 0xff).await?;
        self.update(0x00, 0xbf, 0).await?; // slave serial port
        self.write(0x09, 3 << 2).await?; // SDP in: I2S, 16-bit
        self.write(0x0a, 3 << 2).await?; // SDP out: I2S, 16-bit
        self.write(0x0d, 0x01).await?; // analog power up
        self.write(0x0e, 0x02).await?; // PGA + ADC modulator
        self.write(0x12, 0x00).await?; // DAC power up
        self.write(0x13, 0x10).await?; // output to the HP driver
        self.write(0x1c, 0x6a).await?; // ADC EQ bypass, DC cancel
        self.write(0x37, 0x08).await?; // DAC EQ bypass
        self.write(0x32, 0x98).await?; // volume 60 %: 60 * 256 / 100 - 1
        self.mute().await
    }

    /// Mutes the DAC (register 0x31 bits 5-6).
    pub async fn mute(&mut self) -> Result<(), &'static str> {
        self.update(0x31, 0xff, 0x60).await
    }

    /// Unmutes the DAC.
    pub async fn unmute(&mut self) -> Result<(), &'static str> {
        self.update(0x31, !0x60, 0).await
    }
}
