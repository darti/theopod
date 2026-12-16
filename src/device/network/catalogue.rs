//! Catalogue work: boot recovery, then sync, covers and downloads.
//!
//! Recovery needs only the SD card. The jobs also need the gate
//! [`super::catalogue_ready`] (DHCP up and a trusted time), checked before
//! each one; a job already running when the link drops fails on its own
//! bounded network waits, and a radio action (scan, connect, disconnect)
//! cuts it the same way (t-342).
use core::sync::atomic::Ordering;
use embassy_net::Stack;
use embassy_time::{Duration, Instant};
use theo_podcasts::{
    runtime::{Command, Reply},
    worker::{self, Error},
};

use super::{
    SPACE, STATUS, STOP, SYNC, StackState, TRUST_CHANGED, audio::AudioIo, catalogue_ready, covers,
    domain, idle, job, sync::synchronize, transfer, transfer::Buffers,
};

/// Recovery, then the job loop; never ends the radio but on STOP.
pub(super) async fn run(stack: Stack<'_>) -> Result<(), Error> {
    let result = async {
        recover().await?;
        let mut buffers = Buffers::new()?;
        jobs(stack, &mut buffers).await
    }
    .await;
    park(result).await
}

/// Recovers interrupted downloads left by the previous boot.
pub(super) async fn recover() -> Result<(), Error> {
    loop {
        if STOP.load(Ordering::Acquire) {
            return Err(Error::Stopped);
        }
        if matches!(domain(Command::Recover).await?, Reply::Recovered(true)) {
            return Ok(());
        }
        embassy_futures::yield_now().await;
    }
}

/// Keeps the task alive after the catalogue ended, until STOP.
///
/// Without a card (storage unavailable until reboot) the radio still serves
/// the Wi-Fi screen, and the alarm will need the network time (ADR-0035).
pub(super) async fn park(result: Result<(), Error>) -> Result<(), Error> {
    match result {
        Ok(()) => (),
        Err(Error::Stopped) => return Err(Error::Stopped),
        Err(Error::Storage) => {
            STATUS.store(8, Ordering::Release);
            log::warn!("network: storage unavailable; catalogue stopped until reboot");
        }
        Err(error) => log::warn!("network: catalogue stopped: {error:?}"),
    }
    loop {
        idle(86400).await?;
    }
}

async fn jobs(stack: Stack<'_>, buffers: &mut Buffers) -> Result<(), Error> {
    let mut waiting = false;
    let mut failure = 0usize;
    let mut next_sync = Instant::now();
    let mut download_after = None;
    let mut reported_heals = esp_radio::wifi::tx_heals();
    let mut reported_faults = transfer::TRANSPORT_FAULTS.load(Ordering::Relaxed);
    loop {
        if STOP.load(Ordering::Acquire) {
            STATUS.store(9, Ordering::Release);
            return Err(Error::Stopped);
        }
        if SPACE.swap(false, Ordering::AcqRel) {
            download_after = None;
            waiting = false;
        }
        if !catalogue_ready() {
            // DHCP up and a trusted time both wake this.
            idle(60).await?;
            continue;
        }
        // Seen by the radio: it cuts the job before a scan or a switch.
        let running = job::Job::start();
        let result = if SYNC.swap(false, Ordering::AcqRel) || Instant::now() >= next_sync {
            STATUS.store(4, Ordering::Release);
            let result = synchronize(stack, buffers).await;
            #[cfg(feature = "stack-watch")]
            crate::device::stack_watch::step("sync");
            if result.is_ok() {
                next_sync = Instant::now() + Duration::from_secs(6 * 3600);
                // Only STOP fails the pass: a cover never fails a sync.
                let covers = covers::fetch_covers(stack, buffers).await;
                #[cfg(feature = "stack-watch")]
                crate::device::stack_watch::step("covers");
                covers?;
            } else {
                SYNC.store(true, Ordering::Release);
            }
            result.map(|_| true)
        } else if !waiting {
            STATUS.store(5, Ordering::Release);
            let result = worker::download_one(
                &mut AudioIo {
                    stack,
                    buffers: &mut *buffers,
                    job: None,
                },
                &mut download_after,
            )
            .await;
            // Not after an idle poll: nothing was downloaded.
            #[cfg(feature = "stack-watch")]
            if !matches!(result, Ok(false)) {
                crate::device::stack_watch::step("download");
            }
            result
        } else {
            Ok(false)
        };
        drop(running);
        // The driver's own heal warning needs esp-radio's `log-04`, left off
        // for throughput (t-182): report heals once per job instead.
        let heals = esp_radio::wifi::tx_heals();
        if heals != reported_heals {
            log::warn!(
                "wifi: {} TX in-flight heal(s) during the last job (ADR-0027)",
                heals.wrapping_sub(reported_heals)
            );
            reported_heals = heals;
        }
        let faults = transfer::TRANSPORT_FAULTS.load(Ordering::Relaxed);
        if faults != reported_faults {
            log::warn!(
                "network: {} TLS error(s) during the last job (timeouts excluded)",
                faults.wrapping_sub(reported_faults)
            );
            reported_faults = faults;
        }
        match result {
            Ok(true) => {
                failure = 0;
                continue;
            }
            Ok(false) => {
                STATUS.store(if waiting { 6 } else { 3 }, Ordering::Release);
                idle(60).await?;
            }
            Err(Error::Storage) => return Err(Error::Storage),
            Err(Error::Stopped) => {
                STATUS.store(9, Ordering::Release);
                return Err(Error::Stopped);
            }
            Err(error) => {
                log::warn!("network: {error:?}, retrying; {}", StackState(stack));
                // Ordinary network/protocol errors recover partials, or keep
                // one mid-body to resume it (t-156); storage
                // failures remain disabled and never become a fresh mount.
                domain(Command::Abort).await?;
                if matches!(error, Error::Waiting) {
                    waiting = true;
                    STATUS.store(6, Ordering::Release);
                    continue;
                }
                if matches!(error, Error::Trust) {
                    STATUS.store(7, Ordering::Release);
                    TRUST_CHANGED.store(false, Ordering::Release);
                    while !TRUST_CHANGED.swap(false, Ordering::AcqRel) {
                        idle(86400).await?;
                    }
                } else {
                    STATUS.store(10, Ordering::Release);
                    let delays = [30, 120, 600, 3600];
                    let retry = match error {
                        Error::Retry(seconds) => seconds as u64,
                        _ => 0,
                    };
                    let seconds = delays[failure.min(3)].max(retry)
                        + esp_hal::rng::Rng::new().random() as u64 % 6;
                    failure = failure.saturating_add(1);
                    // `WAKE` also ends it once a radio action that cut the
                    // job is over.
                    idle(seconds).await?;
                }
            }
        }
    }
}
