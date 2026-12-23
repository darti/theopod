//! An async I2C device whose transactions never yield once started (t-491).
//!
//! [`AtomicI2cDevice`] waits for the shared bus asynchronously, then runs
//! the whole transaction with the blocking `embedded-hal` I2C of the bus,
//! without returning to the executor between its operations.
//!
//! The ESP32-S3 controller pauses between the operations of a
//! `write_read` (SCL held low) until software resumes it; its state
//! machine gives up after 2^23 clock cycles, about 210 ms at 40 MHz. An
//! async transaction resumed by a busy executor (a TLS record holds core0
//! for hundreds of ms) failed with a timeout. A blocking one at 100 kHz
//! lasts about 90 µs a byte: keep transfers short (ADR-0073).

use core::ops::DerefMut;

use embedded_hal::i2c::{ErrorType, I2c as BlockingI2c, Operation, SevenBitAddress};
use embedded_hal_async::i2c::I2c;

/// A bus shared between devices, locked asynchronously.
///
/// Implement this trait to share a blocking I2C bus between
/// [`AtomicI2cDevice`] handles. `lock` must be cancel-safe (dropping it
/// while waiting takes nothing), and the guard a plain owner, not a
/// critical section: the transaction runs while it is held.
pub trait LockBus {
    /// The bus, with blocking `embedded-hal` I2C.
    type Bus: BlockingI2c;
    /// Exclusive access to the bus, released on drop.
    type Guard<'a>: DerefMut<Target = Self::Bus>
    where
        Self: 'a;

    /// Waits until the bus is free, then takes it.
    fn lock(&self) -> impl Future<Output = Self::Guard<'_>>;
}

/// One device's handle on a [`LockBus`]; implements async I2C.
///
/// Waiting for the bus yields; the transaction itself does not.
#[derive(Debug)]
pub struct AtomicI2cDevice<'a, L> {
    bus: &'a L,
}

impl<'a, L: LockBus> AtomicI2cDevice<'a, L> {
    /// A handle on `bus`.
    #[must_use]
    pub const fn new(bus: &'a L) -> Self {
        Self { bus }
    }
}

impl<L: LockBus> ErrorType for AtomicI2cDevice<'_, L> {
    type Error = <L::Bus as ErrorType>::Error;
}

impl<L: LockBus> I2c<SevenBitAddress> for AtomicI2cDevice<'_, L> {
    async fn transaction(
        &mut self,
        address: SevenBitAddress,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        let mut bus = self.bus.lock().await;
        // No await while the guard is held: the transaction runs whole.
        BlockingI2c::transaction(&mut *bus, address, operations)
    }
}
