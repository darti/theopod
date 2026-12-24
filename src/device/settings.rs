//! The pod's settings in the `nvs` data partition of the internal flash:
//! the known Wi-Fi networks, the interface language (t-415) and whether
//! Wi-Fi is on (t-493).
//!
//! This module is the only owner of the store (ADR-0051):
//! - [`open`]: finds the partition, binds [`theo_wifi::Store`] to it and
//!   reads the language and the Wi-Fi choice, once at start.
//! - [`load_networks`] / [`save_networks`]: the radio's list.
//! - [`choose_language`] / [`choose_wifi`]: record a choice without
//!   waiting; [`run`] writes it once the flash is free
//!   ([`flash_busy::busy`]), [`flush_before_sleep`] before sleep.
//! - [`wifi_on`]: the latest Wi-Fi choice, what the toggle shows.
//!
//! The default partition table leaves `nvs` unused (ESP-IDF NVS is not
//! used by this firmware). The range comes from the table read at run
//! time, so a custom table moves the store without a code change.

use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};

use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_futures::select::select;
use embassy_sync::{
    blocking_mutex::{self, raw::CriticalSectionRawMutex},
    mutex::Mutex,
    signal::Signal,
};
use embassy_time::{Duration, Timer};
use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType, read_partition_table,
};
use esp_storage::FlashStorage;
use theo_wifi::{KnownNetworks, Language, Pending, Store, StoreError};

use super::flash_busy;

/// The internal flash as an async NOR flash.
type Flash = BlockingAsync<FlashStorage<'static>>;

/// Flash page the store erases at a time.
const PAGE: u32 = FlashStorage::SECTOR_SIZE;

/// Fewest pages `sequential-storage` needs.
const MIN_PAGES: u32 = 2;

/// Delay before retrying a write deferred by [`flash_busy::busy`].
const RETRY: Duration = Duration::from_secs(5);

/// Allowance for the writes before sleep: a 4 KB sector erase (up to
/// 400 ms on common SPI NOR parts; not measured on this board) and two
/// records of a few bytes, the language and the Wi-Fi choice, which erase
/// at most one sector together (tested in `theo-wifi`). Counted in
/// `storage::flush_before_sleep`'s bound.
pub(super) const FLUSH_BUDGET: Duration = Duration::from_millis(400);

/// The store; `None` until [`open`], and when the partition is unusable.
static STORE: Mutex<CriticalSectionRawMutex, Option<Region>> = Mutex::new(None);

/// The choices waiting to be written.
struct Choices {
    language: Pending<Language>,
    wifi_on: Pending<bool>,
}

impl Choices {
    /// Whether one is waiting.
    const fn waiting(&self) -> bool {
        self.language.peek().is_some() || self.wifi_on.peek().is_some()
    }
}

/// The choices waiting to be written. Whoever queues one signals [`WAKE`]:
/// an idle [`run`] has no timer.
static PENDING: blocking_mutex::Mutex<CriticalSectionRawMutex, RefCell<Choices>> =
    blocking_mutex::Mutex::new(RefCell::new(Choices {
        language: Pending::new(None),
        wifi_on: Pending::new(None),
    }));

/// The latest Wi-Fi choice; on when none was ever stored.
static WIFI_ON: AtomicBool = AtomicBool::new(true);

/// Wakes [`run`] after a choice or a sleep flush request.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// [`flush_before_sleep`] waits for the next pass of [`run`].
static FLUSH_REQUESTED: AtomicBool = AtomicBool::new(false);

/// [`run`] is running: a sleep flush has someone to answer it.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The pass [`flush_before_sleep`] asked for is done.
static FLUSHED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The settings, persisted in the `nvs` partition.
struct Region {
    store: Store<Flash>,
}

/// Opens the store on the `data/nvs` partition and reads the language and
/// the Wi-Fi choice ([`wifi_on`]).
///
/// `None` when no language is stored, or when the store is unusable or
/// unreadable (logged; nothing is erased). `erase` (a factory reset,
/// t-445) first erases the whole store, so Wi-Fi is on again. Call once,
/// before [`run`]: the flash peripheral is consumed. Writes park the second
/// core for their duration (`multicore_auto_park`).
pub async fn open(flash: esp_hal::peripherals::FLASH<'static>, erase: bool) -> Option<Language> {
    let region = bind(flash)?;
    // Free at start. Placed before the read: a region kept by value across
    // the await would sit in `main`'s static future for good.
    let Ok(mut store) = STORE.try_lock() else {
        log::error!("settings: store already open");
        return None;
    };
    let region = store.insert(region);
    if erase {
        match region.store.erase().await {
            Ok(()) => log::warn!("factory reset: settings erased"),
            Err(error) => log::error!("factory reset: settings erase failed: {error:?}"),
        }
    }
    let language = match region.store.load_language().await {
        Ok(language) => language,
        Err(StoreError::Corrupt) => {
            log::warn!("settings: stored language corrupt; asking again");
            None
        }
        Err(StoreError::Flash) => {
            log::warn!("settings: language unreadable; asking again");
            None
        }
    };
    let wifi_on = match region.store.load_wifi_on().await {
        Ok(on) => on,
        Err(error) => {
            log::warn!("settings: Wi-Fi choice unreadable ({error:?}); on");
            None
        }
    };
    WIFI_ON.store(wifi_on.unwrap_or(true), Ordering::Release);
    PENDING.lock(|pending| {
        *pending.borrow_mut() = Choices {
            language: Pending::new(language),
            wifi_on: Pending::new(wifi_on),
        };
    });
    language
}

/// Binds the store to the `data/nvs` partition, `None` when unusable.
fn bind(flash: esp_hal::peripherals::FLASH<'static>) -> Option<Region> {
    let mut storage = FlashStorage::new(flash).multicore_auto_park();
    let mut table_bytes = [0u8; PARTITION_TABLE_MAX_LEN];
    let range = read_partition_table(&mut storage, &mut table_bytes)
        .ok()
        .and_then(|table| {
            table
                .find_partition(PartitionType::Data(DataPartitionSubType::Nvs))
                .ok()
                .flatten()
        })
        .and_then(|entry| usable_range(entry.offset(), entry.len()));
    let Some(range) = range else {
        log::warn!("settings: no nvs partition; nothing will be stored");
        return None;
    };
    log::info!(
        "settings: store at {:#x}, {} KB",
        range.start,
        (range.end - range.start) / 1024
    );
    Some(Region {
        store: Store::new(BlockingAsync::new(storage), range),
    })
}

/// The partition as a store range if page-aligned and at least two pages.
fn usable_range(offset: u32, len: u32) -> Option<core::ops::Range<u32>> {
    let end = offset.checked_add(len)?;
    (offset.is_multiple_of(PAGE) && len.is_multiple_of(PAGE) && len / PAGE >= MIN_PAGES)
        .then_some(offset..end)
}

/// The stored networks; `None` without a store.
///
/// A corrupt list is removed (the whole store erased only if that fails);
/// a flash fault reads as an empty list.
pub async fn load_networks() -> Option<KnownNetworks> {
    let mut store = STORE.lock().await;
    let region = store.as_mut()?;
    let known = match region.store.load().await {
        Ok(known) => known,
        Err(StoreError::Corrupt) => {
            if region.store.remove_networks().await.is_ok() {
                log::warn!("wifi: credential store corrupt; networks removed");
            } else if region.store.erase().await.is_ok() {
                // The choices went with it: those shown are written again.
                PENDING.lock(|pending| {
                    let mut pending = pending.borrow_mut();
                    pending.language.forget_stored();
                    pending.wifi_on.forget_stored();
                });
                // Regression (t-441): `run` waits on `WAKE` alone when idle.
                WAKE.signal(());
                log::warn!("settings: credential store corrupt; erased");
            } else {
                log::warn!("settings: credential store corrupt; erase failed");
            }
            KnownNetworks::default()
        }
        Err(StoreError::Flash) => {
            log::warn!("wifi: credential store unreadable; starting empty");
            KnownNetworks::default()
        }
    };
    Some(known)
}

/// Why [`save_networks`] wrote nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// A flash write would stall playback or a job: retry later.
    Busy,
    /// The write failed.
    Failed,
    /// No usable store.
    NoStore,
}

/// Replaces the stored networks unless the flash is busy
/// ([`flash_busy::busy`]) right before the write.
pub async fn save_networks(known: &KnownNetworks) -> Result<(), SaveError> {
    let mut store = STORE.lock().await;
    let region = store.as_mut().ok_or(SaveError::NoStore)?;
    // Checked under the lock, just before the write: playback may have
    // started while the lock was awaited (ADR-0051).
    if flash_busy::busy() {
        return Err(SaveError::Busy);
    }
    region.store.save(known).await.map_err(|error| {
        log::warn!("wifi: save failed: {error:?}");
        SaveError::Failed
    })
}

/// Chooses `language`; [`run`] writes it once the flash is free. Never
/// blocks.
pub fn choose_language(language: Language) {
    PENDING.lock(|pending| pending.borrow_mut().language.choose(language));
    WAKE.signal(());
}

/// Chooses whether Wi-Fi is on, stored as [`choose_language`] does. The
/// caller asks the radio itself (`network::wifi::request`).
pub fn choose_wifi(on: bool) {
    WIFI_ON.store(on, Ordering::Release);
    PENDING.lock(|pending| pending.borrow_mut().wifi_on.choose(on));
    WAKE.signal(());
}

/// The latest Wi-Fi choice. The radio follows it, late when it is busy.
pub fn wifi_on() -> bool {
    WIFI_ON.load(Ordering::Acquire)
}

/// Writes the choices after each one; retries a deferred write after
/// [`RETRY`], and waits on [`WAKE`] alone while nothing is pending.
#[embassy_executor::task]
pub async fn run() {
    RUNNING.store(true, Ordering::Release);
    let mut waiting = false;
    loop {
        if waiting {
            select(WAKE.wait(), Timer::after(RETRY)).await;
        } else {
            WAKE.wait().await;
        }
        // Read before the pass: a request made during it waits for the next.
        let flushing = FLUSH_REQUESTED.swap(false, Ordering::AcqRel);
        let kept = write_pending(flushing).await;
        // A deferred write, or a choice made during the pass, is retried.
        waiting = PENDING.lock(|pending| pending.borrow().waiting());
        if flushing {
            if !kept {
                log::warn!("settings: a choice is not kept across sleep");
            }
            FLUSHED.signal(());
        }
    }
}

/// Writes the pending choices once: deferred while the flash is busy,
/// dropped (logged) on a failed write.
///
/// Before sleep (`at_sleep`) playback does not defer them: the last moments
/// of audio may stall, the choices are kept. A job still does. Returns
/// whether nothing is left unwritten.
async fn write_pending(at_sleep: bool) -> bool {
    let (language, wifi_on) = PENDING.lock(|pending| {
        let mut pending = pending.borrow_mut();
        (pending.language.take(), pending.wifi_on.take())
    });
    if language.is_none() && wifi_on.is_none() {
        return true;
    }
    let mut store = STORE.lock().await;
    let Some(region) = store.as_mut() else {
        log::warn!("settings: no store; choice not kept");
        return false;
    };
    // Checked under the lock, just before the writes (ADR-0051).
    let busy = if at_sleep {
        flash_busy::job()
    } else {
        flash_busy::busy()
    };
    if busy {
        log::debug!("settings: flash busy; write deferred");
        PENDING.lock(|pending| {
            let mut pending = pending.borrow_mut();
            pending.language.restore();
            pending.wifi_on.restore();
        });
        return false;
    }
    // A failed write is dropped on purpose, so as not to hammer a failing
    // erase.
    let mut kept = true;
    if let Some(language) = language {
        match region.store.save_language(language).await {
            Ok(()) => {
                PENDING.lock(|pending| pending.borrow_mut().language.written(language));
                log::info!("settings: language {language:?} stored");
            }
            Err(error) => {
                log::warn!("settings: language not stored: {error:?}");
                kept = false;
            }
        }
    }
    if let Some(on) = wifi_on {
        match region.store.save_wifi_on(on).await {
            Ok(()) => {
                PENDING.lock(|pending| pending.borrow_mut().wifi_on.written(on));
                log::info!("settings: Wi-Fi {} stored", if on { "on" } else { "off" });
            }
            Err(error) => {
                log::warn!("settings: Wi-Fi choice not stored: {error:?}");
                kept = false;
            }
        }
    }
    kept
}

/// Writes the pending choices before sleep, once.
///
/// Called by `storage::flush_before_sleep` once the radio stopped, inside
/// its bound ([`FLUSH_BUDGET`]). [`run`] makes the writes: awaited here, the
/// write's future made the sleep path's static future 2.5 KB larger.
pub async fn flush_before_sleep() {
    if !RUNNING.load(Ordering::Acquire) {
        // No task to write it.
        if PENDING.lock(|pending| pending.borrow().waiting()) {
            log::warn!("settings: no settings task; a choice is not kept across sleep");
        }
        return;
    }
    FLUSHED.reset();
    FLUSH_REQUESTED.store(true, Ordering::Release);
    WAKE.signal(());
    FLUSHED.wait().await;
}
