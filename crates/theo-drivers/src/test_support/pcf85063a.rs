//! [`FakePcf85063a`]: async I2C bus modelling a PCF85063A's registers.

use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};

/// Number of registers, `00h` to `11h`.
const REGISTER_COUNT: u8 = 0x12;
const CONTROL_2: u8 = 0x01;
/// `Control_2` flags a write of 0 clears and a write of 1 leaves unchanged:
/// `AF` (bit 6) and `TF` (bit 3).
const CONTROL_2_FLAGS: u8 = 0x40 | 0x08;

/// Async I2C bus emulating one PCF85063A: register pointer, bursts that
/// auto-increment and wrap after `11h` (as on the chip), and the `AF`/`TF`
/// flags that a write can only clear.
///
/// `writes` records each write burst as `(first register, data)` and
/// `transactions` counts every transaction, reads included. A bus at
/// another address NACKs; with `failing` set every transaction fails, and
/// with `fail_from` set transactions from that index on (counting from 0)
/// fail.
#[derive(Debug)]
pub struct FakePcf85063a {
    pub address: u8,
    pub registers: [u8; REGISTER_COUNT as usize],
    pub writes: Vec<(u8, Vec<u8>)>,
    pub transactions: usize,
    pub failing: bool,
    pub fail_from: Option<usize>,
}

impl FakePcf85063a {
    /// Creates an RTC at `address` with its power-on reset values.
    ///
    /// `OS` is set (time not valid) and every alarm is disabled.
    pub fn new(address: u8) -> Self {
        let mut registers = [0; REGISTER_COUNT as usize];
        registers[0x04] = 0x80;
        registers[0x07] = 0x01;
        registers[0x08] = 0x06;
        registers[0x09] = 0x01;
        registers[0x0B..=0x0F].fill(0x80);
        registers[0x11] = 0x18;
        Self {
            address,
            registers,
            writes: Vec::new(),
            transactions: 0,
            failing: false,
            fail_from: None,
        }
    }

    fn write(&mut self, register: u8, value: u8) {
        let slot = &mut self.registers[usize::from(register)];
        *slot = if register == CONTROL_2 {
            (value & !CONTROL_2_FLAGS) | (value & *slot & CONTROL_2_FLAGS)
        } else {
            value
        };
    }
}

impl ErrorType for FakePcf85063a {
    type Error = ErrorKind;
}

impl I2c for FakePcf85063a {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        let index = self.transactions;
        self.transactions += 1;
        if self.failing || self.fail_from.is_some_and(|from| index >= from) {
            return Err(ErrorKind::Bus);
        }
        if address != self.address {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        let mut pointer = 0;
        for operation in operations {
            match operation {
                Operation::Write(bytes) => {
                    let Some((&register, data)) = bytes.split_first() else {
                        continue;
                    };
                    assert!(
                        register < REGISTER_COUNT,
                        "no PCF85063A register {register:#04x}"
                    );
                    pointer = register;
                    if !data.is_empty() {
                        self.writes.push((register, data.to_vec()));
                    }
                    for &value in data {
                        self.write(pointer, value);
                        pointer = (pointer + 1) % REGISTER_COUNT;
                    }
                }
                Operation::Read(buffer) => {
                    for byte in buffer.iter_mut() {
                        *byte = self.registers[usize::from(pointer)];
                        pointer = (pointer + 1) % REGISTER_COUNT;
                    }
                }
            }
        }
        Ok(())
    }
}
