//! Selected Wi-Fi/DNS/strict TLS/streaming HTTP adapter (ADR-0016).
use core::{
    future::Future,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
};
use embassy_crypto_rustcrypto as _;
use embassy_futures::select::{Either, select};
use embassy_net::StackResources;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, with_timeout};
use embedded_tls::TlsClock;
use esp_hal::peripherals::WIFI;
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, ControllerConfig, Interface, WifiController,
    sta::StationConfig,
};
use static_cell::StaticCell;
use theo_podcasts::{
    catalogue::EpisodeId,
    runtime::{Command, Reply},
};

mod audio;
mod covers;
mod sync;
mod transfer;
use audio::AudioIo;
use sync::synchronize;
use transfer::Buffers;

static RF_READY: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static STOP_WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static STOPPED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static SYNC: AtomicBool = AtomicBool::new(true);
static TRUST_CHANGED: AtomicBool = AtomicBool::new(false);
static SPACE: AtomicBool = AtomicBool::new(false);
static UTC: AtomicU32 = AtomicU32::new(0);
static UTC_AT: AtomicU32 = AtomicU32::new(0);
static STATUS: AtomicU8 = AtomicU8::new(0);
/// Coalesced triggers never admit simultaneous transfers.
pub fn sync() {
    SYNC.store(true, Ordering::Release);
    WAKE.signal(());
}
pub fn retry() {
    TRUST_CHANGED.store(true, Ordering::Release);
    SPACE.store(true, Ordering::Release);
    sync();
}
pub fn trusted_time(unix: u32) {
    TRUST_CHANGED.store(true, Ordering::Release);
    UTC_AT.store(Instant::now().as_secs() as u32, Ordering::Release);
    UTC.store(unix, Ordering::Release);
    sync();
}
pub fn status() -> &'static str {
    match STATUS.load(Ordering::Acquire) {
        1 => "waiting for current UTC",
        2 => "connecting",
        3 => "ready",
        4 => "synchronizing",
        5 => "downloading",
        6 => "waiting for space",
        7 => "TLS trust rejected; supply time and RETRY",
        8 => "storage unavailable until reboot",
        9 => "stopped",
        10 => "network retry scheduled",
        _ => "offline (local Wi-Fi configuration required)",
    }
}
/// Coarse network state shown by the UI (t-270).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Offline,
    Connecting,
    /// Connected: ready, synchronizing or downloading.
    Online,
}

/// The [`Link`] behind the current [`status`].
pub fn link() -> Link {
    match STATUS.load(Ordering::Acquire) {
        // Associated, still waiting for the time or the access point.
        1 | 2 => Link::Connecting,
        // Connected; 6 only waits for free space on the card.
        3..=6 => Link::Online,
        // TLS rejected, storage gone, stopped, retry later, or no Wi-Fi.
        _ => Link::Offline,
    }
}

/// Marks `id` read, then lets the network task reconsider downloads.
pub async fn mark_read(id: EpisodeId) -> Result<(), ()> {
    if !matches!(
        super::storage::command(Command::MarkRead(id)).await?,
        Reply::Done
    ) {
        return Err(());
    }
    retry();
    Ok(())
}

pub async fn stop() {
    STOP.store(true, Ordering::Release);
    STOP_WAKE.signal(());
    WAKE.signal(());
    if RUNNING.load(Ordering::Acquire) {
        STOPPED.wait().await;
    }
}
struct Entropy;
impl embassy_crypto::driver::Rng for Entropy {
    fn fill_bytes(out: &mut [u8]) {
        assert!(RF_READY.load(Ordering::Acquire), "RF entropy is inactive");
        esp_hal::rng::Rng::new().read(out);
    }
}
embassy_crypto::rng_impl!(Entropy);
struct Clock;
impl TlsClock for Clock {
    fn now() -> Option<u64> {
        let unix = UTC.load(Ordering::Acquire);
        let elapsed =
            (Instant::now().as_secs() as u32).wrapping_sub(UTC_AT.load(Ordering::Acquire));
        // Trusted setup is per powered session, with a bounded24h lifetime.
        if unix == 0 || elapsed > 86400 {
            None
        } else {
            Some(unix as u64 + elapsed as u64)
        }
    }
}
use theo_podcasts::worker::{self, Error};
async fn bounded<T>(seconds: u64, future: impl Future<Output = T>) -> Result<T, Error> {
    if STOP.load(Ordering::Acquire) {
        return Err(Error::Stopped);
    }
    worker::cancellable(
        async {
            with_timeout(Duration::from_secs(seconds), future)
                .await
                .map_err(|_| Error::Network)
        },
        STOP_WAKE.wait(),
    )
    .await
}
/// Logs where a transfer failed before passing its error on.
fn at(stage: &'static str) -> impl Fn(Error) -> Error {
    move |error| {
        log::warn!("network: {error:?} at {stage}");
        error
    }
}
/// A `Protocol` error, logged with the stage that raised it.
fn protocol(stage: &'static str) -> Error {
    at(stage)(Error::Protocol)
}
async fn idle(seconds: u64) -> Result<(), Error> {
    match bounded(seconds, WAKE.wait()).await {
        Ok(()) | Err(Error::Network) => Ok(()),
        Err(e) => Err(e),
    }
}
/// Not `async`: the request moves into PSRAM before any future exists, so
/// no `Command` (4 KB) lives in the callers' or these futures' frames (t-265).
fn domain(command: Command) -> impl core::future::Future<Output = Result<Reply, Error>> {
    let name = command.name();
    let boxed = super::storage::boxed(command).map_err(|_| Error::Storage);
    async move { domain_boxed(name, boxed?).await }
}
async fn domain_boxed(
    name: &'static str,
    command: super::sd::PodcastRequest,
) -> Result<Reply, Error> {
    if STOP.load(Ordering::Acquire) {
        return Err(Error::Stopped);
    }
    // Storage owns the complete queue/admission/I/O deadline. A shorter
    // network timer would cancel a healthy queued request and poison its mount.
    worker::cancellable(request_boxed(name, command), STOP_WAKE.wait()).await
}
/// One owner request, without STOP: the caller races it against STOP.
fn request(command: Command) -> impl core::future::Future<Output = Result<Reply, Error>> {
    let name = command.name();
    let boxed = super::storage::boxed(command).map_err(|_| Error::Storage);
    async move { request_boxed(name, boxed?).await }
}
async fn request_boxed(
    name: &'static str,
    command: super::sd::PodcastRequest,
) -> Result<Reply, Error> {
    match super::storage::command_boxed(command)
        .await
        .map_err(|_| Error::Storage)?
    {
        Reply::Offline => Err(Error::Storage),
        Reply::Rejected => {
            log::warn!("network: storage rejected {name}");
            Err(Error::Protocol)
        }
        reply => Ok(reply),
    }
}
/// Upper bound of the network future placed in PSRAM (measured 64 KB).
const NETWORK_FUTURE_BYTES: usize = 80 * 1024;
/// Size of the future `make` returns, without calling it.
fn future_bytes<F: Future>(_: &impl FnOnce() -> F) -> usize {
    core::mem::size_of::<F>()
}
#[embassy_executor::task]
pub async fn run(wifi: WIFI<'static>) {
    RUNNING.store(true, Ordering::Release);
    STOPPED.reset();
    // The 64 KB transfer state lives in PSRAM, polled in a frame of its own:
    // as this task's static storage it took that much internal RAM from the
    // main stack, which the TLS/storage call chain overflowed (t-133).
    let make = move || start(wifi);
    let bytes = future_bytes(&make);
    log::debug!("network: task future {bytes} B of {NETWORK_FUTURE_BYTES} B");
    let result =
        theo_storage::future::run_in(make, &esp_alloc::ExternalMemory, NETWORK_FUTURE_BYTES)
            .await
            .unwrap_or_else(|_| {
                log::error!("network: task future ({bytes} B) not placed in PSRAM");
                Err(Error::Network)
            });
    RF_READY.store(false, Ordering::Release);
    if let Err(error) = result {
        if matches!(error, Error::Storage) {
            STATUS.store(8, Ordering::Release);
        }
        log::info!("podcasts network stopped: {error:?}");
    }
    RUNNING.store(false, Ordering::Release);
    STOPPED.signal(());
}
async fn start(wifi: WIFI<'static>) -> Result<(), Error> {
    loop {
        if STOP.load(Ordering::Acquire) {
            return Err(Error::Stopped);
        }
        if matches!(domain(Command::Recover).await?, Reply::Recovered(true)) {
            break;
        }
        embassy_futures::yield_now().await;
    }
    let (Some(ssid), Some(password)) = (
        option_env!("THEO_WIFI_SSID"),
        option_env!("THEO_WIFI_PASSWORD"),
    ) else {
        return Ok(());
    };
    while Clock::now().is_none() {
        STATUS.store(1, Ordering::Release);
        bounded(3600, WAKE.wait()).await.or_else(|e| {
            if matches!(e, Error::Network) {
                Ok(())
            } else {
                Err(e)
            }
        })?;
    }
    let station = StationConfig::default()
        .with_ssid(ssid.try_into().map_err(|_| Error::Protocol)?)
        .with_authentication(AuthenticationMethodConfig::Wpa2Personal(
            password.try_into().map_err(|_| Error::Protocol)?,
        ));
    let config = ControllerConfig::default()
        // Wi-Fi RX buffering (internal RAM, ~1.6 KB per buffer). At 6/8
        // buffers, a BA window of 3 and an RX queue of 2, the socket ran dry
        // and a download stayed near 150 KB/s whatever the TCP window; with
        // these, ~195 KB/s and 66-77 KB of internal heap left free (t-161).
        // With AMPDU RX off (below), 10/16 downloads as fast as 16/32 (about
        // 555 KB/s over 7 episodes of 52-68 MiB) and leaves 9.7 KB more
        // internal heap (58.8 KB at the lowest during a download, 86 KB at
        // connect); 6/12 lost about 20 % (431-451 KB/s, t-180).
        .with_static_rx_buf_num(10)
        .with_dynamic_rx_buf_num(16)
        .with_dynamic_tx_buf_num(4)
        // Inert while AMPDU RX is off (below); kept for when it returns.
        .with_rx_ba_win(16)
        .with_rx_queue_size(16)
        .with_tx_queue_size(2)
        // AMPDU RX off: the blob's reorder path kept all 32 dynamic RX
        // buffers after ~30 s of download, so no frame (not even a beacon)
        // was received again until reset. Without it, full episodes
        // download at ~187 KB/s (t-172, ADR-0027).
        .with_ampdu_rx_enable(false)
        .with_initial_config(Config::Station(station));
    let mut controller = WifiController::new(wifi, config).map_err(|_| Error::Network)?;
    static RESOURCES: StaticCell<StackResources<4>> = StaticCell::new();
    let (stack, mut runner) = embassy_net::new(
        Interface::station(),
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        esp_hal::rng::Rng::new().random() as u64,
    );
    let mut buffers = Buffers::new()?;
    match select(runner.run(), work(&mut controller, stack, &mut buffers)).await {
        Either::First(never) => match never {},
        Either::Second(result) => result,
    }
}
/// Free internal heap: the Wi-Fi driver's RX/TX buffers come from it.
fn internal_free() -> usize {
    esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into())
}
/// Controller, stack and internal-heap facts for a failure log (t-172).
struct LinkState<'a, 'c>(&'a WifiController<'c>, embassy_net::Stack<'a>);
impl core::fmt::Display for LinkState<'_, '_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self(controller, stack) = self;
        write!(
            f,
            "at {} ms: station connected {}, rssi {:?}, link up {}, config up {}, internal heap free {} B, TX heals {}",
            Instant::now().as_millis(),
            controller.is_connected(),
            controller.rssi(),
            stack.is_link_up(),
            stack.is_config_up(),
            internal_free(),
            esp_radio::wifi::tx_heals(),
        )
    }
}
async fn work(
    controller: &mut WifiController<'_>,
    stack: embassy_net::Stack<'_>,
    buffers: &mut Buffers,
) -> Result<(), Error> {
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
        if !controller.is_connected() {
            RF_READY.store(false, Ordering::Release);
            STATUS.store(2, Ordering::Release);
            match bounded(20, controller.connect_async()).await {
                Ok(Ok(info)) => log::info!(
                    "wifi: connected, channel {}, {}",
                    info.channel,
                    LinkState(controller, stack)
                ),
                Err(Error::Stopped) => return Err(Error::Stopped),
                Ok(Err(error)) => {
                    log::warn!(
                        "wifi: connect failed: {error:?}; {}",
                        LinkState(controller, stack)
                    );
                    idle(30).await?;
                    continue;
                }
                Err(error) => {
                    log::warn!(
                        "wifi: connect {error:?} (20 s); {}",
                        LinkState(controller, stack)
                    );
                    idle(30).await?;
                    continue;
                }
            }
            RF_READY.store(true, Ordering::Release);
            match bounded(20, stack.wait_config_up()).await {
                Ok(()) => (),
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(error) => {
                    log::warn!(
                        "wifi: DHCP {error:?} (20 s); {}",
                        LinkState(controller, stack)
                    );
                    idle(30).await?;
                    continue;
                }
            }
            SYNC.store(true, Ordering::Release);
        }
        // Diagnostic (t-172): report a Wi-Fi drop when it happens, not when
        // a transfer later times out. It never ends the transfer itself. It
        // takes one of esp-radio's 2 event subscriber slots (default
        // `event_channel_subscribers`), whose exhaustion panics: nothing else
        // may wait on controller events while a job runs.
        let shared: &WifiController<'_> = controller;
        let watch = async {
            match shared.wait_for_disconnect_async().await {
                Ok(info) => log::warn!(
                    "wifi: disconnected: {:?}, rssi {}; {}",
                    info.reason,
                    info.rssi,
                    LinkState(shared, stack)
                ),
                Err(error) => log::warn!("wifi: disconnect watch {error:?}"),
            }
            core::future::pending::<core::convert::Infallible>().await
        };
        let job = async {
            if SYNC.swap(false, Ordering::AcqRel) || Instant::now() >= next_sync {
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
            }
        };
        let result = match select(job, watch).await {
            Either::First(result) => result,
            Either::Second(never) => match never {},
        };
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
            Err(Error::Storage) => {
                STATUS.store(8, Ordering::Release);
                return Err(Error::Storage);
            }
            Err(Error::Stopped) => {
                STATUS.store(9, Ordering::Release);
                return Err(Error::Stopped);
            }
            Err(error) => {
                log::warn!(
                    "network: {error:?}, retrying; {}",
                    LinkState(controller, stack)
                );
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
                    match bounded(seconds, WAKE.wait()).await {
                        Ok(()) | Err(Error::Network) => (),
                        Err(e) => return Err(e),
                    }
                }
            }
        }
    }
}
