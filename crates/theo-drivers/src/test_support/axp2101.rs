//! [`FakeAxp2101`]: async I2C bus modelling an AXP2101's registers.

use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};

/// First and last IRQ status registers: write 1 to clear.
const AXP_INTSTS_FIRST: u8 = 0x48;
const AXP_INTSTS_LAST: u8 = 0x4A;
/// IRQ status 1, where the power-key bits latch.
const AXP_INTSTS1: u8 = 0x49;

/// Async I2C bus emulating one AXP2101: a 256-register file with an
/// auto-incrementing pointer, whose IRQ status registers `0x48`–`0x4A`
/// clear the bits written as 1 (RW1C) instead of storing the value.
///
/// `latch_after_read` models a press the PMIC latches between a read and
/// the following write: after the next read of `0x49` its bits are ORed
/// into `0x49`, then it is cleared.
///
/// `writes` records every register write as `(register, value)` and
/// `reads` every register read. A bus at another address NACKs; with
/// `failing` set every transaction fails, and with `failing_register` set
/// any access to that register fails.
#[derive(Debug)]
pub struct FakeAxp2101 {
    pub address: u8,
    pub registers: [u8; 0x100],
    pub writes: Vec<(u8, u8)>,
    pub reads: Vec<u8>,
    pub latch_after_read: u8,
    pub failing: bool,
    pub failing_register: Option<u8>,
}

impl FakeAxp2101 {
    /// Creates an AXP2101 at `address` with every register at zero.
    pub fn new(address: u8) -> Self {
        Self {
            address,
            registers: [0; 0x100],
            writes: Vec::new(),
            reads: Vec::new(),
            latch_after_read: 0,
            failing: false,
            failing_register: None,
        }
    }

    /// Current value of `register`.
    pub fn register(&self, register: u8) -> u8 {
        self.registers[usize::from(register)]
    }

    /// Sets `register` to `value`, bypassing the RW1C behaviour.
    pub fn set(&mut self, register: u8, value: u8) {
        self.registers[usize::from(register)] = value;
    }

    fn check(&self, register: u8) -> Result<(), ErrorKind> {
        if self.failing_register == Some(register) {
            Err(ErrorKind::Bus)
        } else {
            Ok(())
        }
    }

    fn write(&mut self, register: u8, value: u8) {
        self.writes.push((register, value));
        let slot = &mut self.registers[usize::from(register)];
        if (AXP_INTSTS_FIRST..=AXP_INTSTS_LAST).contains(&register) {
            *slot &= !value;
        } else {
            *slot = value;
        }
    }

    fn read(&mut self, register: u8) -> u8 {
        self.reads.push(register);
        let value = self.registers[usize::from(register)];
        if register == AXP_INTSTS1 {
            self.registers[usize::from(AXP_INTSTS1)] |= core::mem::take(&mut self.latch_after_read);
        }
        value
    }
}

impl ErrorType for FakeAxp2101 {
    type Error = ErrorKind;
}

impl I2c for FakeAxp2101 {
    async fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        if self.failing {
            return Err(ErrorKind::Bus);
        }
        if address != self.address {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        let mut pointer = 0u8;
        for operation in operations {
            match operation {
                Operation::Write(bytes) => {
                    let Some((&register, data)) = bytes.split_first() else {
                        continue;
                    };
                    pointer = register;
                    // Also fails the register-only write that starts a read.
                    self.check(pointer)?;
                    for (index, &value) in data.iter().enumerate() {
                        if index > 0 {
                            self.check(pointer)?;
                        }
                        self.write(pointer, value);
                        pointer = pointer.wrapping_add(1);
                    }
                }
                Operation::Read(buffer) => {
                    for byte in buffer.iter_mut() {
                        self.check(pointer)?;
                        *byte = self.read(pointer);
                        pointer = pointer.wrapping_add(1);
                    }
                }
            }
        }
        Ok(())
    }
}
