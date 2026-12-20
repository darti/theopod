//! Core 1 owns the card and everything stored on it: it identifies the card
//! over blocking SPI3, then runs LittleFS, the catalogue and the media units
//! without waiting for core 0 (ADR-0023). Only identification asks core 0 to
//! drive chip select over the shared I2C bus; core 0 sends owned requests and
//! receives owned replies.

use aligned::{A4, Aligned};
use alloc::rc::Rc;
#[cfg(feature = "sd-check")]
use alloc::vec::Vec;
use allocator_api2::boxed::Box;
#[cfg(feature = "sd-check")]
use core::cell::RefCell;
use core::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use embassy_time::{Duration, Instant, with_deadline};
use esp_hal::{
    peripherals::{CPU_CTRL, FROM_CPU_INTR1, GPIO1, GPIO2, GPIO3, SPI3},
    system::Stack,
};
use littlefs_rust::Error;
#[cfg(feature = "sd-check")]
use littlefs_rust::Filesystem;
use static_cell::{ConstStaticCell, StaticCell};
use theo_podcasts::{
    provision::CardId,
    runtime::{self},
};
use theo_storage::{
    LogBuffer,
    littlefs::{self, Geometry, RequestGuard},
    scope::{OWNER_MARGIN_MS, ReplyKind, after_failure, failure_scope},
};

use super::{HalDevice, SdInitError};

const IO_BUDGET: Duration = Duration::from_millis(500);
/// Budget of one podcast (`Domain`) request: at most one catalogue commit
/// (ADR-0022). User-approved 2026-11-12: cold-cache redb commits measured
/// ~250 commands (2 ms each), at the 500 ms `IO_BUDGET`; 1 s leaves room.
/// Log append, tail, rotation and mount keep their budgets.
pub(in crate::device) const PODCAST_BUDGET: Duration = Duration::from_secs(1);
/// Budget of the mount request: descriptors, log mount and catalogue open.
const MOUNT_BUDGET: Duration = Duration::from_secs(2);
// The owner's margin must leave it time to work within every request budget.
const _: () = assert!(
    0 < OWNER_MARGIN_MS
        && OWNER_MARGIN_MS < IO_BUDGET.as_millis()
        && OWNER_MARGIN_MS < PODCAST_BUDGET.as_millis()
        && OWNER_MARGIN_MS < MOUNT_BUDGET.as_millis()
);
/// Set once the card or a request failed: storage stays offline until
/// reboot (ADR-0010). Shared by core 0's requests and core 1's owner.
static DISABLED: AtomicBool = AtomicBool::new(false);
fn is_disabled() -> bool {
    DISABLED.load(Ordering::Acquire)
}
/// Identification's outcome, from core 1 to `init` on core 0.
static IDENTIFIED: Signal<CriticalSectionRawMutex, Result<(), SdInitError>> = Signal::new();
/// Identification's own budget; `init`'s caller allows 3 s in all.
const IDENTIFY_BUDGET: Duration = Duration::from_millis(2500);
static COMMANDS: Channel<CriticalSectionRawMutex, Request, 1> = Channel::new();
static REPLY: Signal<CriticalSectionRawMutex, Result<Reply, Error>> = Signal::new();
const STACK_SIZE: usize = 48 * 1024;
static STACK: ConstStaticCell<Stack<STACK_SIZE>> = ConstStaticCell::new(Stack::new());

pub use request::PodcastRequest;
use request::{Command, LogTarget, Reply, Request};

static LOGS_OFFLINE_WARNED: AtomicBool = AtomicBool::new(false);
/// Log records then stay on serial only; warn once per boot.
fn warn_logs_offline() {
    if !LOGS_OFFLINE_WARNED.swap(true, Ordering::Relaxed) {
        log::warn!("microSD logs offline until reboot; records stay on serial");
    }
}

/// Unique frontend token; a dropped token permanently disables this session.
/// No filesystem or HAL reference is ever handed to the calling executor.
#[derive(Debug)]
pub struct SdStorage {
    _private: (),
}

impl Drop for SdStorage {
    fn drop(&mut self) {
        disable();
    }
}

impl SdStorage {
    async fn request(&mut self, command: Command, budget: Duration) -> Result<Reply, Error> {
        let guard = RequestGuard::begin(&DISABLED)?;
        let deadline = Instant::now() + budget;
        let result = with_deadline(deadline, async {
            COMMANDS.send(Request { command, deadline }).await;
            REPLY.wait().await
        })
        .await
        .map_err(|_| Error::Io)??;
        guard.complete()?;
        Ok(result)
    }

    async fn request_done(&mut self, command: Command, budget: Duration) -> Result<(), Error> {
        match self.request(command, budget).await? {
            Reply::Done => Ok(()),
            _ => Err(Error::Io),
        }
    }
}

/// Start core 1, which identifies the card then runs the storage owner.
///
/// Core 0 drives chip select over the shared I2C bus while core 1
/// identifies; afterwards the card stays selected and core 1 drives SPI3
/// alone (ADR-0023).
pub async fn init(
    core: (CPU_CTRL<'static>, FROM_CPU_INTR1<'static>),
    spi: SPI3<'static>,
    clk: GPIO2<'static>,
    mosi: GPIO1<'static>,
    miso: GPIO3<'static>,
    expander: &'static crate::device::Expander,
) -> Result<SdStorage, SdInitError> {
    let guard = RequestGuard::begin(&DISABLED).map_err(|_| SdInitError::Host)?;
    let (cpu, interrupt) = core;
    let stack = STACK.take();
    let stack_bottom = stack.bottom() as usize;
    // SAFETY: core1 has not started yet; nothing uses its stack.
    #[cfg(feature = "stack-watch")]
    let watched = unsafe { crate::device::stack_watch::paint_core1(stack_bottom, STACK_SIZE) };
    esp_rtos::start_second_core(cpu, interrupt, stack, move || {
        let deadline = Instant::now() + IDENTIFY_BUDGET;
        let identified = super::identify(spi, clk, mosi, miso, deadline).and_then(
            |(device, sectors, card_id)| {
                Geometry::new(sectors)
                    .map(|geometry| (device, geometry, sectors, card_id))
                    .map_err(|_| SdInitError::Card(sdio::MmcError::BlockSize))
            },
        );
        let (device, geometry, sectors, card_id) = match identified {
            Ok(owner) => owner,
            Err(error) => {
                IDENTIFIED.signal(Err(error));
                return;
            }
        };
        // Core 0 gave up (its caller's timeout): stay offline.
        if is_disabled() {
            return;
        }
        IDENTIFIED.signal(Ok(()));
        // The player's feeder preempts this core's thread mode (t-201).
        #[cfg(not(feature = "audio-bench"))]
        let player = crate::device::player::start_core1();
        static EXECUTOR: StaticCell<esp_rtos::embassy::Executor> = StaticCell::new();
        EXECUTOR
            .init(esp_rtos::embassy::Executor::new())
            .run(|spawner| {
                spawner.spawn(
                    worker(device, geometry, sectors, card_id, stack_bottom)
                        .expect("SD owner once"),
                );
                #[cfg(feature = "stack-watch")]
                if let Some(water) = watched {
                    spawner.spawn(
                        crate::device::stack_watch::watch_core1(water).expect("stack watch once"),
                    );
                }
                #[cfg(feature = "audio-bench")]
                spawner.spawn(
                    crate::device::audio_bench::run(stack_bottom).expect("audio bench once"),
                );
                #[cfg(not(feature = "audio-bench"))]
                if let Some(producer) = player {
                    spawner.spawn(crate::device::player::run(producer).expect("player once"));
                }
            });
    });
    let deadline = Instant::now() + IDENTIFY_BUDGET + Duration::from_millis(OWNER_MARGIN_MS);
    let outcome = with_deadline(
        deadline,
        embassy_futures::select::select(super::serve_chip_select(expander), IDENTIFIED.wait()),
    )
    .await;
    match outcome {
        Ok(embassy_futures::select::Either::Second(Ok(()))) => {}
        Ok(embassy_futures::select::Either::Second(Err(error))) => return Err(error),
        Ok(embassy_futures::select::Either::First(never)) => match never {},
        Err(_) => return Err(SdInitError::Card(sdio::MmcError::Timeout)),
    }
    guard.complete().map_err(|_| SdInitError::Host)?;
    Ok(SdStorage { _private: () })
}

/// Mounts the card; `wipe` formats its catalogue first (factory reset).
pub async fn mount(mut storage: SdStorage, wipe: bool) -> Result<SdStorage, Error> {
    storage
        .request_done(Command::Mount { wipe }, MOUNT_BUDGET)
        .await?;
    Ok(storage)
}

pub async fn append_log<const N: usize>(
    storage: &mut SdStorage,
    buffer: &mut LogBuffer<N>,
) -> Result<(), Error> {
    // The sole caller has a 4 KiB bounded queue. Reject accidental unbounded
    // requests before allocating a cross-core copy.
    if buffer.len() > 4096 {
        return Err(Error::Invalid);
    }
    match storage
        .request(
            Command::Append(buffer.pending().to_vec(), LogTarget::Live),
            IO_BUDGET,
        )
        .await?
    {
        Reply::Done => {}
        // Completed request: the bus stays healthy for podcasts.
        Reply::Offline => warn_logs_offline(),
        _ => return Err(Error::Io),
    }
    buffer.consume(buffer.len());
    Ok(())
}

pub fn disable() {
    DISABLED.store(true, Ordering::Release);
}

/// Whether this build provisions layout v3 (ADR-0021).
///
/// Core0 must then send no request: the run holds the owner for minutes,
/// and a timed-out request would poison the bus mid-run.
pub const fn provisions_v3() -> bool {
    #[cfg(feature = "sd-provision")]
    return matches!(provision::REQUEST, provision::Request::V3(_));
    #[cfg(not(feature = "sd-provision"))]
    false
}
pub fn guard() -> Result<RequestGuard<'static>, Error> {
    RequestGuard::begin(&DISABLED)
}

pub async fn domain(
    storage: &mut SdStorage,
    command: PodcastRequest,
) -> Result<runtime::Reply, Error> {
    match storage
        .request(Command::Domain(command), PODCAST_BUDGET)
        .await?
    {
        Reply::Domain(reply) => Ok(reply),
        _ => Err(Error::Io),
    }
}

pub async fn report_log_tail(storage: &mut SdStorage) -> Result<(), Error> {
    let tail = match storage.request(Command::Tail, IO_BUDGET).await? {
        Reply::Tail(tail) => tail,
        Reply::Offline => {
            warn_logs_offline();
            return Ok(());
        }
        _ => return Err(Error::Io),
    };
    esp_println::println!(
        "INFO - microSD previous theo.log: {} bytes; tail:\n{}",
        tail.size,
        core::str::from_utf8(&tail.bytes[..tail.len]).unwrap_or("<UTF-8 boundary>")
    );
    Ok(())
}

#[embassy_executor::task]
async fn worker(
    device: HalDevice,
    geometry: Geometry,
    sectors: u64,
    card_id: Option<CardId>,
    stack_bottom: usize,
) {
    // Keep Embassy's task header/atomic wake state in internal memory. Only
    // the large, pinned domain future is placed externally; cache-sensitive
    // HAL and sector I/O tasks retain their existing internal storage.
    match theo_storage::future::try_pin_in(
        move || owner(device, geometry, sectors, card_id, stack_bottom),
        &esp_alloc::ExternalMemory,
        114000,
    ) {
        Ok(future) => {
            log::info!(
                "storage owner future: {} PSRAM bytes",
                core::mem::size_of_val(future.as_ref().get_ref())
            );
            future.await;
        }
        Err(_) => {
            disable();
            log::warn!("storage offline: PSRAM owner allocation failed");
        }
    }
}
async fn owner(
    device: HalDevice,
    geometry: Geometry,
    sectors: u64,
    card_id: Option<CardId>,
    _stack_bottom: usize,
) {
    #[cfg(feature = "sd-check")]
    let measurements = Rc::new(Measurements {
        stack_bottom: _stack_bottom,
        min_sampled_headroom: Cell::new(STACK_SIZE),
        reads: Cell::new(0),
        writes: Cell::new(0),
        syncs: Cell::new(0),
        io_us: Cell::new(0),
        max_io_us: Cell::new(0),
        read_sectors: RefCell::new(Vec::with_capacity(TRACED_SECTORS)),
        untracked_reads: Cell::new(0),
    });
    let deadline = Rc::new(Cell::new(Instant::now()));
    let soft = Rc::new(Cell::new(Instant::now()));
    let Ok(staged) = Box::try_new_in(
        [Aligned::<A4, _>([0u8; 512]); STAGED_SECTORS],
        &esp_alloc::ExternalMemory,
    ) else {
        disable();
        log::warn!("storage offline: PSRAM staging allocation failed");
        return;
    };
    let mut card = Some(CardIo {
        sectors,
        device,
        staged,
        #[cfg(feature = "sd-check")]
        measurements: measurements.clone(),
        deadline: deadline.clone(),
        soft: soft.clone(),
    });
    let mut volume = None;
    let mut podcasts = None;
    let mut scratch = allocator_api2::vec::Vec::new_in(&esp_alloc::ExternalMemory);
    if scratch.try_reserve_exact(4096).is_ok() {
        scratch.resize(4096, 0);
    }
    // Explicit provisioning build only: runs before any request is served.
    #[cfg(feature = "sd-provision")]
    if provision::run(&mut card, card_id).await {
        // The card was being erased: keep it offline for this boot; the
        // normal firmware mounts the new layout.
        card = None;
    }
    #[cfg(not(feature = "sd-provision"))]
    let _ = card_id;

    loop {
        let request = COMMANDS.receive().await;
        deadline.set(request.deadline);
        // Stop early enough for the error reply to beat the caller's deadline.
        soft.set(
            request
                .deadline
                .checked_sub(Duration::from_millis(OWNER_MARGIN_MS))
                .unwrap_or_else(Instant::now),
        );
        let kind = request.command.kind();
        #[cfg(feature = "sd-check")]
        let label = match &request.command {
            Command::Mount { .. } => "mount",
            Command::Domain(_) => "podcast",
            Command::Append(..) => "append",
            Command::Tail => "tail",
            Command::RotationStart => "rotation-start",
            Command::RotationFinish => "rotation-finish",
        };
        #[cfg(feature = "sd-check")]
        let started = {
            measurements.reads.set(0);
            measurements.writes.set(0);
            measurements.syncs.set(0);
            measurements.io_us.set(0);
            measurements.max_io_us.set(0);
            measurements.read_sectors.borrow_mut().clear();
            measurements.untracked_reads.set(0);
            Instant::now()
        };
        let disabled = is_disabled();
        let now = Instant::now();
        let result = if disabled || now >= soft.get() {
            if !disabled {
                log::warn!(
                    "SD {kind:?} request reached the owner {} ms past its deadline",
                    now.saturating_duration_since(soft.get()).as_millis()
                );
            }
            Err(Error::Io)
        } else {
            match request.command {
                Command::Mount { wipe } => match card.take() {
                    Some(card) => {
                        let allocated = !scratch.is_empty();
                        match in_psram(|| {
                            mount_owner(card, geometry, &mut podcasts, allocated, wipe)
                        })
                        .await
                        .unwrap_or(Err(Error::Io))
                        {
                            Ok(logs) => {
                                volume = logs;
                                Ok(Reply::Done)
                            }
                            Err(error) => Err(error),
                        }
                    }
                    None => Err(Error::Io),
                },
                Command::Domain(command) => match podcasts.as_mut() {
                    Some(owner) => {
                        // A static name: the command itself stays in PSRAM (t-133).
                        let name = command.name();
                        let received = Instant::now();
                        let budget = soft.get().saturating_duration_since(received);
                        card_io::take_deadline_refusal();
                        match in_psram(|| owner.handle(Box::into_inner(command), &mut scratch))
                            .await
                            // No PSRAM for this request's state: refuse it, the runtime is intact.
                            .unwrap_or(Err(runtime::Error::Invalid))
                        {
                            Ok(reply) => Ok(Reply::Domain(reply)),
                            Err(runtime::Error::Storage(fault)) => {
                                // The cause, before the generic offline warning (t-246).
                                // A refusal means the request outran its budget,
                                // not that the card failed.
                                log::warn!(
                                    "podcasts: {name} failed: {fault:?} after {} of {} ms{}",
                                    received.elapsed().as_millis(),
                                    budget.as_millis(),
                                    if card_io::take_deadline_refusal() {
                                        ", card access refused at the deadline"
                                    } else {
                                        ""
                                    }
                                );
                                Err(Error::Io)
                            }
                            Err(runtime::Error::Invalid) => {
                                Ok(Reply::Domain(runtime::Reply::Rejected))
                            }
                        }
                    }
                    None => Ok(Reply::Domain(runtime::Reply::Offline)),
                },
                Command::Append(bytes, target) => match volume.as_ref() {
                    Some(fs) => append(fs.as_ref(), &bytes, target),
                    None => Ok(Reply::Offline),
                },
                Command::Tail => match volume.as_ref() {
                    Some(fs) => littlefs::log_tail(fs.as_ref(), "/theo.log").map(Reply::Tail),
                    None => Ok(Reply::Offline),
                },
                #[cfg(feature = "sd-check")]
                Command::RotationStart => match volume.as_ref() {
                    Some(fs) => rotation_start(fs.as_ref()).map(|()| Reply::Done),
                    None => Ok(Reply::Offline),
                },
                #[cfg(feature = "sd-check")]
                Command::RotationFinish => match volume.as_ref() {
                    Some(fs) => {
                        let (name, archive) = LogTarget::Rotation.paths();
                        if fs.stat(name).map(|m| m.size) == Ok(4096)
                            && fs.stat(archive).map(|m| m.size as u64)
                                == Ok(theo_storage::LOG_FILE_LIMIT)
                        {
                            Ok(Reply::Done)
                        } else {
                            Err(Error::Io)
                        }
                    }
                    None => Ok(Reply::Offline),
                },
            }
        };
        let poisoned = is_disabled();
        let result = if result.is_ok() && !poisoned {
            result
        } else {
            // A scope failure is a completed reply: the caller's guard
            // completes and only a bus failure poisons the session.
            let effect = after_failure(failure_scope(poisoned, kind));
            if effect.disable_bus {
                disable();
                card = None;
            }
            if effect.drop_logs {
                // On a legacy whole-card mount the log volume holds the only
                // `CardIo`: dropping it disables the card, as losing the last live scope does on a
                // region card.
                volume = None;
            }
            if effect.drop_podcasts {
                podcasts = None;
            }
            match effect.reply {
                ReplyKind::Error => result,
                ReplyKind::LogsOffline => {
                    log::warn!("SD logs offline until reboot: {:?}", result.err());
                    Ok(Reply::Offline)
                }
                ReplyKind::PodcastsOffline => {
                    log::warn!("podcasts offline until reboot: {:?}", result.err());
                    Ok(Reply::Domain(runtime::Reply::Offline))
                }
            }
        };
        #[cfg(feature = "sd-check")]
        let (unique, hottest, hot_reads) = {
            let trace = measurements.read_sectors.borrow();
            let (sector, count) = trace
                .iter()
                .max_by_key(|(_, count)| count)
                .copied()
                .unwrap_or((0, 0));
            (trace.len(), sector, count)
        };
        #[cfg(feature = "sd-check")]
        esp_println::println!(
            "INFO - SD measurement: op={} elapsed_us={} sampled_stack_margin={} status={} reads={} writes={} syncs={} io_us={} max_io_us={} unique={} hottest={} hot_reads={} untracked={}",
            label,
            started.elapsed().as_micros(),
            measurements.min_sampled_headroom.get(),
            if result.is_ok() { "ok" } else { "error" },
            measurements.reads.get(),
            measurements.writes.get(),
            measurements.syncs.get(),
            measurements.io_us.get(),
            measurements.max_io_us.get(),
            unique,
            hottest,
            hot_reads,
            measurements.untracked_reads.get(),
        );
        REPLY.signal(result);
    }
}

/// Appends `bytes` to the log file `target` names.
/// Not inlined: its 4 KiB buffer stays out of the owner's poll frame, which
/// is live under the podcast commit chain on this stack (t-265).
#[inline(never)]
fn append<S: littlefs_rust::Storage>(
    fs: &littlefs_rust::Filesystem<S>,
    bytes: &[u8],
    target: LogTarget,
) -> Result<Reply, Error> {
    let mut buffer = LogBuffer::<4096>::new();
    buffer.push(bytes);
    let (name, archive) = target.paths();
    littlefs::append_log(fs, &mut buffer, name, archive).map(|()| Reply::Done)
}

#[cfg(feature = "sd-check")]
fn rotation_start<S: littlefs_rust::Storage>(fs: &Filesystem<S>) -> Result<(), Error> {
    let (name, archive) = LogTarget::Rotation.paths();
    for path in [name, archive] {
        match fs.stat(path) {
            Err(Error::NoEntry) => {}
            Ok(_) => return Err(Error::Exists),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Exercise the real rotation path with isolated, bounded batches.
#[cfg(feature = "sd-check")]
pub async fn test_rotation(storage: &mut SdStorage) -> Result<(), Error> {
    storage
        .request_done(Command::RotationStart, IO_BUDGET)
        .await?;
    let mut payload = alloc::vec![b'R'; 2048];
    payload[2047] = b'\n';
    for _ in 0..66 {
        storage
            .request_done(
                Command::Append(payload.clone(), LogTarget::Rotation),
                IO_BUDGET,
            )
            .await?;
        embassy_time::Timer::after_millis(1).await;
    }
    storage
        .request_done(Command::RotationFinish, IO_BUDGET)
        .await?;
    esp_println::println!(
        "INFO - SD rotation check passed: active=4096 archive=131072 (isolated sdtest files retained)"
    );
    Ok(())
}

/// Appends one isolated 2 KiB batch to the `sdtest2` rotation files.
///
/// `sd-check stress` calls it whenever the storage task is idle, so the card
/// writes almost continuously while podcast and log requests keep priority:
/// a physical power cut or card removal then lands on an active write (t-103).
#[cfg(feature = "sd-check")]
pub async fn stress_append(storage: &mut SdStorage) -> Result<(), Error> {
    let mut payload = alloc::vec![b'S'; 2048];
    payload[2047] = b'\n';
    storage
        .request_done(Command::Append(payload, LogTarget::Rotation), IO_BUDGET)
        .await
}

type Psram<T> = Box<T, &'static esp_alloc::ExternalMemory>;

#[path = "sd_request.rs"]
mod request;

#[path = "sd_mount.rs"]
mod mount;
use mount::{in_psram, mount_owner};

#[path = "sd_card_io.rs"]
mod card_io;
use card_io::{CardIo, STAGED_SECTORS};
#[cfg(feature = "sd-check")]
use card_io::{Measurements, TRACED_SECTORS};

#[cfg(feature = "sd-provision")]
#[path = "sd_provision.rs"]
mod provision;
