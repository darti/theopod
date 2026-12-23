//! Catalogue work: boot recovery, then sync, covers and downloads.
//!
//! Recovery needs only the SD card. The jobs also need the gate
//! [`super::catalogue_ready`] (DHCP up and a trusted time), checked before
//! each one; a job already running when the link drops fails on its own
//! bounded network waits, and a radio action (scan, connect, disconnect)
//! cuts it the same way (t-342). A show search cuts it too, and is served
//! between jobs (t-343, ADR-0059).
use core::sync::atomic::Ordering;
use embassy_net::Stack;
use embassy_time::{Duration, Instant};
use theo_podcasts::{
    runtime::{Command, Reply},
    sync::Depth,
    worker::{self, Error},
};

use super::{
    SPACE, STATUS, STOP, SYNC, StackState, TRUST_CHANGED, audio::AudioIo, catalogue_ready, covers,
    domain, idle, job, search, sync, transfer, transfer::Buffers,
};

/// Between two full walks a sync trusts an unchanged first page (ADR-0071).
const FULL_WALK_SECS: u64 = 24 * 3600;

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
        // No catalogue to mark the followed shows: a search fails at once.
        search::refuse();
        idle(86400).await?;
    }
}

async fn jobs(stack: Stack<'_>, buffers: &mut Buffers) -> Result<(), Error> {
    let mut waiting = false;
    let mut failure = 0usize;
    let mut next_sync = Instant::now();
    // The first sync after boot walks every history (ADR-0071).
    let mut next_full = Instant::now();
    let mut download_after: Option<theo_podcasts::runtime::JobCursor> = None;
    // End of a backoff a show search interrupted (ADR-0059).
    let mut retry_at: Option<Instant> = None;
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
            // A search wakes this too, and is answered at once.
            search::refuse();
            // DHCP up and a trusted time both wake this.
            idle(60).await?;
            continue;
        }
        // The job a follow cut has ended: the cut never reaches the next.
        sync::take_cut();
        if let Some((ticket, query)) = search::take() {
            search::serve(stack, buffers, ticket, query).await?;
            continue;
        }
        // The rest of a backoff a search interrupted; a search may
        // interrupt it again. A show just followed does not wait for it.
        if let Some(until) = retry_at.take_if(|_| !sync::first_waiting()) {
            let left = until.saturating_duration_since(Instant::now()).as_secs();
            if left > 0 {
                idle(left).await?;
                if search::pending() {
                    retry_at = Some(until);
                }
                continue;
            }
        }
        // Seen by the radio: it cuts the job before a scan or a switch.
        let running = job::Job::start();
        let result = if sync::first_waiting() {
            // A show just followed is walked alone, before anything else
            // (t-480); the full sync keeps its schedule.
            STATUS.store(4, Ordering::Release);
            let result = sync::synchronize_first(stack, buffers).await;
            synced(stack, buffers, result).await
        } else if SYNC.swap(false, Ordering::AcqRel) || Instant::now() >= next_sync {
            STATUS.store(4, Ordering::Release);
            // Covers the last sync named go first: a long walk does not
            // hold them back (t-487).
            // Only STOP fails it: the sync asked for stays asked for.
            covers::fetch_covers(stack, buffers)
                .await
                .inspect_err(|_| SYNC.store(true, Ordering::Release))?;
            let depth = if Instant::now() >= next_full {
                Depth::Full
            } else {
                Depth::FirstPage
            };
            let result = sync::synchronize(stack, buffers, depth).await;
            if result.is_ok() {
                next_sync = Instant::now() + Duration::from_secs(6 * 3600);
                if depth == Depth::Full {
                    next_full = Instant::now() + Duration::from_secs(FULL_WALK_SECS);
                }
            } else {
                SYNC.store(true, Ordering::Release);
            }
            synced(stack, buffers, result).await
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
                // Cut by a show search or a just-followed show (the cut
                // reads as `Network`): serve it, then pick the job up again
                // without a backoff (ADR-0029, ADR-0059, t-480). Any other
                // error keeps its backoff.
                if matches!(error, Error::Network) && (search::pending() || sync::cutting()) {
                    continue;
                }
                if matches!(error, Error::Trust) {
                    STATUS.store(7, Ordering::Release);
                    TRUST_CHANGED.store(false, Ordering::Release);
                    while !TRUST_CHANGED.swap(false, Ordering::AcqRel) {
                        // A search would meet the same rejection: it fails.
                        search::refuse();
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
                    // job is over. A search only interrupts it: the rest
                    // of the backoff follows the search.
                    let until = Instant::now() + Duration::from_secs(seconds);
                    idle(seconds).await?;
                    if search::pending() {
                        retry_at = Some(until);
                    }
                }
            }
        }
    }
}

/// Ends a sync pass: its covers once it succeeded. Only STOP fails the pass
/// there: a cover never fails a sync.
async fn synced(
    stack: Stack<'_>,
    buffers: &mut Buffers,
    result: Result<(), Error>,
) -> Result<bool, Error> {
    #[cfg(feature = "stack-watch")]
    crate::device::stack_watch::step("sync");
    if result.is_ok() {
        let covers = covers::fetch_covers(stack, buffers).await;
        #[cfg(feature = "stack-watch")]
        crate::device::stack_watch::step("covers");
        covers?;
    }
    result.map(|()| true)
}
