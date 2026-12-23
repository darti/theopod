use core::{
    cell::{Cell, RefCell, RefMut},
    pin::pin,
    task::{Context, Poll, Waker},
};

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c as BlockingI2c, Operation};
use embedded_hal_async::i2c::I2c;
use speculoos::prelude::*;

use crate::{
    atomic_i2c::{AtomicI2cDevice, LockBus},
    test_support::{YieldOnce, block_on, poll_once},
};

/// What the fake bus saw of one transaction: address, then each operation
/// (`true` for a write) with its length.
type Seen = (u8, Vec<(bool, usize)>);

/// Blocking bus recording transactions, reading `0xA5` bytes; fails with
/// `fail` when set.
#[derive(Debug, Default)]
struct FakeBus {
    seen: Vec<Seen>,
    fail: Option<ErrorKind>,
}

impl ErrorType for FakeBus {
    type Error = ErrorKind;
}

impl BlockingI2c for FakeBus {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), ErrorKind> {
        let ops = operations
            .iter_mut()
            .map(|operation| match operation {
                Operation::Write(bytes) => (true, bytes.len()),
                Operation::Read(buffer) => {
                    buffer.fill(0xA5);
                    (false, buffer.len())
                }
            })
            .collect();
        self.seen.push((address, ops));
        self.fail.map_or(Ok(()), Err)
    }
}

/// Bus lock that pends `busy` polls before granting the bus.
#[derive(Debug, Default)]
struct FakeLock {
    bus: RefCell<FakeBus>,
    busy: Cell<u32>,
}

impl LockBus for FakeLock {
    type Bus = FakeBus;
    type Guard<'a> = RefMut<'a, FakeBus>;

    async fn lock(&self) -> RefMut<'_, FakeBus> {
        while self.busy.get() > 0 {
            self.busy.set(self.busy.get() - 1);
            YieldOnce(false).await;
        }
        self.bus.borrow_mut()
    }
}

// Regression (t-491): an async write_read resumed late by a busy core0
// (TLS records hold it for up to 600 ms) left the controller paused past
// its ~210 ms state-machine timeout, failing IMU, touch and PMIC reads with
// I2c(Timeout) during a sync. Once the bus is free, the whole transaction
// must run within a single poll. The `LockBus::Bus: BlockingI2c` bound is
// what rules out a yield between operations; this pins the call shape.
#[test]
fn write_read_free_bus_completes_in_one_poll() {
    let lock = FakeLock::default();
    let mut device = AtomicI2cDevice::new(&lock);
    let mut buffer = [0; 6];

    let done = poll_once(device.write_read(0x6b, &[0x35], &mut buffer));

    assert_that!(done).is_true();
    assert_that!(lock.bus.borrow().seen).is_equal_to(vec![(0x6b, vec![(true, 1), (false, 6)])]);
    assert_that!(buffer).is_equal_to([0xA5; 6]);
}

#[test]
fn write_read_busy_bus_runs_whole_in_the_poll_that_locks() {
    let lock = FakeLock {
        busy: Cell::new(1),
        ..FakeLock::default()
    };
    let mut device = AtomicI2cDevice::new(&lock);
    let mut buffer = [0; 6];
    let mut future = pin!(device.write_read(0x6b, &[0x35], &mut buffer));
    let mut context = Context::from_waker(Waker::noop());

    let first = future.as_mut().poll(&mut context);
    let seen_while_waiting = lock.bus.borrow().seen.clone();
    let second = future.as_mut().poll(&mut context);

    assert_that!(first.is_pending()).is_true();
    assert_that!(seen_while_waiting).is_empty();
    assert_that!(matches!(second, Poll::Ready(Ok(())))).is_true();
    assert_that!(lock.bus.borrow().seen).is_equal_to(vec![(0x6b, vec![(true, 1), (false, 6)])]);
}

#[test]
fn write_cancelled_while_waiting_leaves_bus_untouched_and_free() {
    let lock = FakeLock {
        busy: Cell::new(1),
        ..FakeLock::default()
    };
    let mut device = AtomicI2cDevice::new(&lock);

    let first = poll_once(device.write(0x34, &[0x00, 0x01]));

    assert_that!(first).is_false();
    assert_that!(lock.bus.borrow().seen).is_empty();
    block_on(device.write(0x34, &[0x00, 0x01])).unwrap();
    assert_that!(lock.bus.borrow().seen).is_equal_to(vec![(0x34, vec![(true, 2)])]);
}

#[test]
fn read_bus_error_is_returned_and_bus_released() {
    let lock = FakeLock::default();
    lock.bus.borrow_mut().fail = Some(ErrorKind::Other);
    let mut device = AtomicI2cDevice::new(&lock);

    let result = block_on(device.read(0x15, &mut [0; 2]));
    lock.bus.borrow_mut().fail = None;
    let next = block_on(device.read(0x15, &mut [0; 2]));

    assert_that!(result).is_err_containing(ErrorKind::Other);
    assert_that!(next).is_ok();
    assert_that!(lock.bus.borrow().seen).has_length(2);
}
