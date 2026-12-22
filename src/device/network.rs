//! Selected Wi-Fi/DNS/strict TLS/streaming HTTP adapter (ADR-0016).
//!
//! The radio starts at boot, without the SD card or the trusted time; the
//! catalogue work ([`catalogue`]) waits for both and runs while connected.
use core::{
    future::Future,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
};
use embassy_crypto_rustcrypto as _;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::{Stack, StackResources};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, with_timeout};
use embedded_tls::TlsClock;
use esp_hal::peripherals::WIFI;
use esp_radio::wifi::{Config, ControllerConfig, Interface, WifiController, sta::StationConfig};
use static_cell::StaticCell;
use theo_podcasts::{
    catalogue::{EpisodeId, SubscriptionId},
    first_walks::Queued,
    runtime::{Command, Reply},
};
pub use theo_wifi::Link;
use theo_wifi::State;

mod audio;
mod catalogue;
mod covers;
mod job;
pub mod search;
mod sync;
mod transfer;
pub mod wifi;

static RF_READY: AtomicBool = AtomicBool::new(false);
/// DHCP is up on the current association; lowered on link down.
static LINK_UP: AtomicBool = AtomicBool::new(false);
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

/// Walks `show`, just followed, before any other job: a running download
/// is cut (it resumes after, ADR-0029) so the show gets its title and
/// episodes at once (ADR-0068). A full queue falls back to a full sync.
pub fn sync_show(show: SubscriptionId) {
    match sync::first(show) {
        Queued::New => {
            WAKE.signal(());
            job::cut();
        }
        Queued::Already => {}
        Queued::Full => {
            log::warn!(
                "podcasts: first walks full, show {} waits for the full sync",
                show.0
            );
            sync();
        }
    }
}
pub fn retry() {
    TRUST_CHANGED.store(true, Ordering::Release);
    SPACE.store(true, Ordering::Release);
    sync();
}
/// Trusts `unix` for TLS for 24 h: from USB `TIME` or the RTC (ADR-0062).
pub fn trusted_time(unix: u32) {
    TRUST_CHANGED.store(true, Ordering::Release);
    UTC_AT.store(Instant::now().as_secs() as u32, Ordering::Release);
    UTC.store(unix, Ordering::Release);
    sync();
}
/// The status code: storage loss and STOP, then the radio, then the catalogue.
///
/// The catalogue writes [`STATUS`]; the radio's state is the network
/// task's view ([`wifi::state`]), so a reconnect never leaves a stale
/// catalogue code behind.
fn status_code() -> u8 {
    let catalogue = STATUS.load(Ordering::Acquire);
    if matches!(catalogue, 8 | 9) {
        return catalogue;
    }
    match wifi::state() {
        State::Offline => 0,
        State::WaitingForTime => 1,
        State::Connecting => 2,
        State::WrongPassword => 11,
        State::Unreachable => 12,
        // Connected before the catalogue's first step.
        State::Connected if catalogue == 0 => 3,
        State::Connected => catalogue,
    }
}
pub fn status() -> &'static str {
    match status_code() {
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
        11 => "Wi-Fi password refused",
        12 => "Wi-Fi network unreachable",
        _ => "offline (choose a network on the device, or `WIFI <ssid> <password>`)",
    }
}
/// Whether catalogue work may run: DHCP up and a trusted time.
pub fn catalogue_ready() -> bool {
    LINK_UP.load(Ordering::Acquire) && has_time()
}

/// Whether TLS has a trusted time (ADR-0018, ADR-0062).
fn has_time() -> bool {
    Clock::now().is_some()
}
/// The banner's state: the radio's alone, so joined without a card is
/// online (t-342).
pub fn link() -> Link {
    theo_wifi::link(wifi::state())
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

/// The download windows changed: walk them again from the start.
pub fn jobs_changed() {
    SPACE.store(true, Ordering::Release);
    WAKE.signal(());
}

/// Downloads `id` next, after the one in flight (t-463).
pub async fn want(id: EpisodeId) -> Result<(), ()> {
    if !matches!(
        super::storage::command(Command::Want(id)).await?,
        Reply::Done
    ) {
        return Err(());
    }
    // Wake the download loop without a sync, keeping its cursor: the
    // wanted episode is offered by the next `NextJob`.
    WAKE.signal(());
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
        // A seed (USB `TIME`, or the RTC it set) lasts 24 h; the RTC
        // keeper seeds again before that (ADR-0018, ADR-0062).
        if unix == 0 || elapsed > 86400 {
            None
        } else {
            Some(unix as u64 + elapsed as u64)
        }
    }
}
use theo_podcasts::worker::{self, Error};
/// Bounds a job's network wait; STOP or a radio action cut it.
///
/// A cut reads as `Error::Network`, so a download resumes (ADR-0029).
/// Not `async`: each async layer stores its future twice (argument and
/// awaitee), and a TLS handshake would double the network future.
fn bounded<T>(
    seconds: u64,
    future: impl Future<Output = T>,
) -> impl Future<Output = Result<T, Error>> {
    guarded(seconds, future, job::aborted())
}
/// Bounds a wait; only STOP ends it early.
fn timed<T>(
    seconds: u64,
    future: impl Future<Output = T>,
) -> impl Future<Output = Result<T, Error>> {
    guarded(seconds, future, core::future::pending::<()>())
}
/// Bounds `future` by `seconds`; STOP or `cut` end it early.
async fn guarded<T>(
    seconds: u64,
    future: impl Future<Output = T>,
    cut: impl Future<Output = ()>,
) -> Result<T, Error> {
    if STOP.load(Ordering::Acquire) {
        return Err(Error::Stopped);
    }
    worker::cancellable(
        async {
            match with_timeout(Duration::from_secs(seconds), select(future, cut)).await {
                Ok(Either::First(value)) => Ok(value),
                Ok(Either::Second(())) | Err(_) => Err(Error::Network),
            }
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
/// Waits `seconds` or for `WAKE`; only STOP fails it.
async fn idle(seconds: u64) -> Result<(), Error> {
    match timed(seconds, WAKE.wait()).await {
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
/// Upper bound of the radio future placed in PSRAM (measured 10 KB).
const WIFI_FUTURE_BYTES: usize = 16 * 1024;
/// Size of the future `make` returns, without calling it.
fn future_bytes<F: Future>(_: &impl FnOnce() -> F) -> usize {
    core::mem::size_of::<F>()
}
/// Spawns the network task, radio first.
pub fn start(spawner: Spawner, wifi: WIFI<'static>) {
    // A collection session keeps the radio off: downloads in the background
    // halved the touch samples and starved the shared I2C bus (t-457).
    if cfg!(feature = "ink-collect") {
        log::info!("network: off during ink collection");
        return;
    }
    match run(wifi) {
        Ok(task) => spawner.spawn(task),
        Err(error) => log::error!("network: task not spawned: {error:?}"),
    }
}
#[embassy_executor::task]
async fn run(wifi: WIFI<'static>) {
    RUNNING.store(true, Ordering::Release);
    STOPPED.reset();
    // The 64 KB transfer state lives in PSRAM, polled in a frame of its own:
    // as this task's static storage it took that much internal RAM from the
    // main stack, which the TLS/storage call chain overflowed (t-133).
    let make = || serve(wifi);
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
    LINK_UP.store(false, Ordering::Release);
    wifi::clear();
    if let Err(error) = result {
        match error {
            Error::Storage => STATUS.store(8, Ordering::Release),
            Error::Stopped => STATUS.store(9, Ordering::Release),
            _ => (),
        }
        log::info!("podcasts network stopped: {error:?}");
    }
    RUNNING.store(false, Ordering::Release);
    STOPPED.signal(());
}

/// The radio's configuration, at boot and when [`wifi`] reinitializes it.
///
/// A reinit applies only its country and initial configuration: the
/// init-only settings (buffers, queues) keep their boot values.
fn controller_config() -> ControllerConfig {
    ControllerConfig::default()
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
        // No network yet: the session sets one before each connect.
        .with_initial_config(Config::Station(StationConfig::default()))
}

/// Radio from boot; the catalogue waits for the card and the time.
///
/// The radio stays up for the session: [`wifi::serve`] scans, joins and
/// remembers the networks chosen on the device (t-342).
async fn serve(wifi: WIFI<'static>) -> Result<(), Error> {
    let config = controller_config();
    let mut controller = WifiController::new(wifi, config).map_err(|_| Error::Network)?;
    // The controller started the PHY; it runs until the controller drops,
    // so TLS keeps its entropy even across a reconnect mid-job.
    RF_READY.store(true, Ordering::Release);
    static RESOURCES: StaticCell<StackResources<4>> = StaticCell::new();
    let (stack, mut runner) = embassy_net::new(
        Interface::station(),
        embassy_net::Config::dhcpv4(Default::default()),
        RESOURCES.init(StackResources::new()),
        esp_hal::rng::Rng::new().random() as u64,
    );
    match select3(
        runner.run(),
        // Its own PSRAM placement keeps the 10 KB radio state out of this
        // future and of the placement temporary in `run`.
        async {
            theo_storage::future::run_in(
                || wifi::serve(&mut controller, stack),
                &esp_alloc::ExternalMemory,
                WIFI_FUTURE_BYTES,
            )
            .await
            .unwrap_or_else(|_| {
                log::error!("wifi: radio future not placed in PSRAM");
                Err(Error::Network)
            })
        },
        catalogue::run(stack),
    )
    .await
    {
        Either3::First(never) => match never {},
        Either3::Second(result) | Either3::Third(result) => result,
    }
}
/// Free internal heap: the Wi-Fi driver's RX/TX buffers come from it.
fn internal_free() -> usize {
    esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into())
}
/// Stack and internal-heap facts for a failure log (t-172).
struct StackState<'a>(Stack<'a>);
impl core::fmt::Display for StackState<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self(stack) = self;
        write!(
            f,
            "at {} ms: link up {}, config up {}, internal heap free {} B, TX heals {}",
            Instant::now().as_millis(),
            stack.is_link_up(),
            stack.is_config_up(),
            internal_free(),
            esp_radio::wifi::tx_heals(),
        )
    }
}
/// Controller facts, then [`StackState`], for a failure log (t-172).
struct LinkState<'a, 'c>(&'a WifiController<'c>, Stack<'a>);
impl core::fmt::Display for LinkState<'_, '_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self(controller, stack) = self;
        write!(
            f,
            "station connected {}, rssi {:?}, {}",
            controller.is_connected(),
            controller.rssi(),
            StackState(*stack),
        )
    }
}
