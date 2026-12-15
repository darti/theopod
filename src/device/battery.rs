//! Battery level and USB power from the AXP2101, for the status bar (t-272).
//!
//! - [`Pmic`]: the PMIC on the shared I2C bus, handed over by `Board::init`.
//! - [`start`]: takes a first reading, then starts [`poll`] on core0.
//! - [`state`]: the last reading, read by the UI loop without waiting.
//!
//! The [`poll`] task is the PMIC's only runtime owner: the enable below is
//! a read-modify-write, not atomic across two handles (ADR-0005).

use core::sync::atomic::{AtomicU16, Ordering};

use embassy_executor::Spawner;
use embassy_time::{Duration, Timer, with_timeout};
use theo_drivers::{Axp2101, axp2101::BatteryState};

use super::I2cDevice;

/// The AXP2101 PMIC on the shared I2C bus.
pub type Pmic = Axp2101<I2cDevice>;

/// Time between two readings: the gauge moves slowly, a plug shows within it.
const PERIOD: Duration = Duration::from_secs(5);
/// Bound on one bus operation: up to three register transfers, plus
/// waiting for the bus.
///
/// Each register transfer is its own locked bus transaction, so a cancel
/// lands between two of them or, rarely, inside one, which the bus's own
/// timeout (about 13 ms) ends; nothing is published from a cancelled read.
const READ_TIMEOUT: Duration = Duration::from_millis(500);
/// Shown before the first reading and without a battery (USB only).
// MVP: #t-368 — no "unknown" state in the Pod contract yet: no battery, no
// reading yet and a stale reading all show as a plausible level.
const FULL: u8 = 100;
/// [`STATE`] bit set when USB powers the pod; the low byte is the percent.
const USB_POWER_BIT: u16 = 1 << 8;

/// Last reading, packed so [`state`] never mixes two readings.
static STATE: AtomicU16 = AtomicU16::new(FULL as u16);

/// Battery level and USB power, as the status bar shows them.
///
/// Unlike the driver's [`BatteryState`], "no battery" is flattened to
/// [`FULL`] (USB powers the pod then).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// Gauge percentage, 0..=100; full before the first reading and
    /// without a battery.
    pub percent: u8,
    /// USB powers the pod: the battery charges or is full.
    pub usb_power: bool,
}

/// The last reading; full and on battery until the first one.
pub fn state() -> Battery {
    let packed = STATE.load(Ordering::Relaxed);
    Battery {
        percent: packed.to_le_bytes()[0],
        usb_power: packed & USB_POWER_BIT != 0,
    }
}

/// Takes a bounded first reading, then spawns [`poll`] on core0, once.
///
/// Called before the UI starts, so a boot on USB reads "charging" from the
/// first frame and the UI does not mistake it for a plug-in (`main.slint`).
pub async fn start(spawner: Spawner, mut pmic: Pmic) {
    let measuring = enable_measurement(&mut pmic).await;
    let mut failing = false;
    read(&mut pmic, &mut failing).await;
    spawner.spawn(poll(pmic, measuring, failing).expect("battery poll once"));
}

/// Reads the PMIC every [`PERIOD`] and publishes it to [`state`].
///
/// A failed or late reading keeps the last state.
#[embassy_executor::task]
async fn poll(mut pmic: Pmic, mut measuring: bool, mut failing: bool) {
    loop {
        Timer::after(PERIOD).await;
        if !measuring {
            measuring = enable_measurement(&mut pmic).await;
        }
        read(&mut pmic, &mut failing).await;
    }
}

/// Turns the ADC and gauge on: on by default (ADR-0035), but a previous run
/// or the probe may have left them off. Returns whether it succeeded.
async fn enable_measurement(pmic: &mut Pmic) -> bool {
    matches!(
        with_timeout(READ_TIMEOUT, pmic.enable_battery_measurement()).await,
        Ok(Ok(()))
    )
}

/// Reads and publishes one state.
///
/// A failure is logged once, until a reading succeeds again (`failing`).
async fn read(pmic: &mut Pmic, failing: &mut bool) {
    match with_timeout(READ_TIMEOUT, pmic.battery_state()).await {
        Ok(Ok(reading)) => {
            publish(reading);
            *failing = false;
        }
        Ok(Err(error)) => {
            if !*failing {
                log::warn!("battery: PMIC read failed ({error:?}); keeping the last state");
            }
            *failing = true;
        }
        Err(_) => {
            if !*failing {
                log::warn!("battery: PMIC read timed out; keeping the last state");
            }
            *failing = true;
        }
    }
}

fn publish(reading: BatteryState) {
    let percent = u16::from(reading.percent.unwrap_or(FULL));
    let usb = if reading.usb_power { USB_POWER_BIT } else { 0 };
    STATE.store(percent | usb, Ordering::Relaxed);
}
