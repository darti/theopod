//! The PCF85063A keeps the USB time across reboots, for TLS (ADR-0062).
//!
//! - [`Rtc`]: the clock on the shared I2C bus, handed over by `Board::init`.
//! - [`start`]: seeds the network time from the clock, then starts [`keep`].
//! - [`set`]: trusts a USB time, then stores it in the clock.
//!
//! The [`keep`] task is the clock's only runtime owner (ADR-0005) and the
//! only caller of `network::trusted_time`, so a clock read never overtakes
//! a newer USB time. Only the USB `TIME` command writes the clock, so its
//! time is as trusted as that command; a lost time (`OS`) is never used.

use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use theo_drivers::{DateTime, Pcf85063a};

use super::{I2cDevice, network};

/// The PCF85063A real-time clock on the shared I2C bus.
pub type Rtc = Pcf85063a<I2cDevice>;

/// Bound on one clock access: up to three register transfers, plus
/// waiting for the bus.
const ACCESS_TIMEOUT: Duration = Duration::from_millis(500);
/// How often [`keep`] checks whether the network time needs a new seed.
const CHECK_PERIOD: Duration = Duration::from_secs(3600);
/// Age after which the network time is seeded again, well inside its
/// 24 h expiry (`network::Clock`).
const RESEED_AFTER: Duration = Duration::from_secs(20 * 3600);

/// Earliest clock time accepted, as the USB `TIME` command (2024-01-01).
const EARLIEST: u32 = 1_704_067_200;

/// A trusted USB time waiting to be written to the clock.
static SET: Signal<CriticalSectionRawMutex, u32> = Signal::new();

/// Trusts a USB time (Unix seconds) for TLS and stores it in the clock.
///
/// Both happen on [`keep`]; the latest time wins.
pub fn set(unix: u32) {
    SET.signal(unix);
}

/// Seeds the network time from the clock, then spawns [`keep`], once.
pub async fn start(spawner: Spawner, mut rtc: Rtc) {
    let seeded = seed(&mut rtc, true).await.then(Instant::now);
    spawner.spawn(keep(rtc, seeded).expect("rtc keeper once"));
}

/// Trusts and stores USB times, and seeds the network time again from the
/// clock before the last seed expires.
///
/// The hourly timer restarts after a USB time, which seeds too: a seed is
/// at most 21 h old, inside the 24 h expiry.
#[embassy_executor::task]
async fn keep(mut rtc: Rtc, mut seeded: Option<Instant>) {
    // False after a failed write: the clock holds an older time than the
    // network's, or none, so it must not seed until the next good write.
    let mut current = true;
    loop {
        match select(SET.wait(), Timer::after(CHECK_PERIOD)).await {
            Either::First(unix) => {
                // USB stays the source: trusted even if the write fails.
                network::trusted_time(unix);
                seeded = Some(Instant::now());
                current = write(&mut rtc, unix).await;
            }
            Either::Second(()) => {
                if current
                    && seeded.is_none_or(|at| at.elapsed() >= RESEED_AFTER)
                    && seed(&mut rtc, false).await
                {
                    seeded = Some(Instant::now());
                }
            }
        }
    }
}

/// Hands the clock's time to the network; `false` when there is none.
///
/// `report_lost` logs a lost time: once at boot, not at every hourly try.
async fn seed(rtc: &mut Rtc, report_lost: bool) -> bool {
    match with_timeout(ACCESS_TIMEOUT, rtc.time()).await {
        Ok(Ok(Some(time))) if time.unix() >= EARLIEST => {
            log::info!("rtc: trusted time {} from the clock", time.unix());
            network::trusted_time(time.unix());
            true
        }
        Ok(Ok(Some(time))) => {
            log::warn!("rtc: clock time {} is before 2024; ignored", time.unix());
            false
        }
        Ok(Ok(None)) => {
            if report_lost {
                log::info!("rtc: clock time lost; waiting for a USB TIME");
            }
            false
        }
        Ok(Err(error)) => {
            log::warn!("rtc: read failed ({error:?})");
            false
        }
        Err(_) => {
            log::warn!("rtc: read timed out");
            false
        }
    }
}

/// Writes `unix` to the clock; `false` when the clock was not set.
///
/// A failure leaves the clock as it was or stopped (no time).
async fn write(rtc: &mut Rtc, unix: u32) -> bool {
    let Some(time) = DateTime::from_unix(unix) else {
        log::warn!("rtc: {unix} is outside the clock's years");
        return false;
    };
    match with_timeout(ACCESS_TIMEOUT, rtc.set_time(time)).await {
        Ok(Ok(())) => {
            log::info!("rtc: clock set to {unix}");
            return true;
        }
        Ok(Err(error)) => log::warn!("rtc: write failed ({error:?})"),
        Err(_) => log::warn!("rtc: write timed out"),
    }
    false
}
