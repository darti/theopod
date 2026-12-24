//! Card mount path of the storage owner: descriptors, log LittleFS, then the
//! catalogue and media units (split out of `sd_worker`).

#[cfg(feature = "sd-provision")]
use super::provision;
use super::{Psram, card_io::CardIo, is_disabled};
use alloc::rc::Rc;
use allocator_api2::alloc::AllocError;
use embassy_time::Instant;
use littlefs_rust::{Error, Filesystem};
use theo_podcasts::{
    catalogue::{Catalogue, Error as CatalogueError},
    runtime::Runtime,
    unit_media::{UnitError, UnitMedia},
};
use theo_storage::{
    card_layout::{CardLayout, LayoutError},
    littlefs::{self, Geometry, SectorStorage},
    redb_backend::{BackendError, RegionBackend},
    regions::{self, RegionIo},
    sector::SectorIo,
};

pub(super) type MediaStorage = SectorStorage<MediaIo, &'static esp_alloc::ExternalMemory>;
pub(super) type MediaFs = Filesystem<MediaStorage>;
pub(super) type UnitStore = UnitMedia<RegionIo<CardIo>, &'static esp_alloc::ExternalMemory>;
pub(super) type PodcastOwner = Runtime<UnitStore>;
/// Largest one-shot future the owner places in PSRAM (`handle`'s is ~76 KB).
const STEP_FUTURE_BYTES: usize = 96 * 1024;
pub(super) enum MediaIo {
    Legacy(CardIo),
    Region(RegionIo<CardIo>),
}
impl SectorIo for MediaIo {
    fn read_sector(&mut self, sector: u32, out: &mut [u8; 512]) -> Result<(), Error> {
        match self {
            Self::Legacy(io) => io.read_sector(sector, out),
            Self::Region(io) => io.read_sector(sector, out),
        }
    }
    fn write_sector(&mut self, sector: u32, data: &[u8; 512]) -> Result<(), Error> {
        match self {
            Self::Legacy(io) => io.write_sector(sector, data),
            Self::Region(io) => io.write_sector(sector, data),
        }
    }
    fn sync(&mut self) -> Result<(), Error> {
        match self {
            Self::Legacy(io) => io.sync(),
            Self::Region(io) => io.sync(),
        }
    }
    fn check(&mut self) -> Result<(), Error> {
        match self {
            Self::Legacy(io) => io.check(),
            Self::Region(io) => io.check(),
        }
    }
    fn device_failed(&self) -> bool {
        match self {
            Self::Legacy(io) => io.device_failed(),
            Self::Region(io) => io.device_failed(),
        }
    }
}
/// Mount order: descriptors (bus scope), log LittleFS (log scope), catalogue
/// and media units (podcast scope). One scope failing leaves the other
/// mounted; the mount fails only on a descriptor error or a poisoned bus.
///
/// Core1's 48 KiB stack cannot hold the podcast state (t-121): the runtime
/// is built in PSRAM, never moved by value, and each large step runs
/// through [`in_psram`].
pub(super) async fn mount_owner(
    mut card: CardIo,
    legacy: Geometry,
    podcasts: &mut Option<Psram<PodcastOwner>>,
    allocated: bool,
    wipe: bool,
) -> Result<Option<Rc<MediaFs>>, Error> {
    let mut first = [0; 512];
    let mut second = [0; 512];
    card.read_sector(0, &mut first)?;
    card.read_sector(8, &mut second)?;
    // Actual capacity is retained, not rounded geometry, for descriptor checks.
    let layout = match CardLayout::select(&first, &second, card.sectors) {
        Ok(layout) => layout,
        Err(error) => {
            match error {
                LayoutError::Obsolete => log::warn!(
                    "microSD layout is older than v3: re-provision with `just sd-provision-v3`"
                ),
                LayoutError::Version => {
                    log::warn!("microSD layout version is unknown to this firmware")
                }
                _ => log::warn!("microSD layout refused: {error:?}"),
            }
            if wipe {
                log::error!("factory reset: catalogue not erased, layout refused");
            }
            return Err(Error::Corrupt);
        }
    };
    let (io, geometry, database) = match layout {
        None => (MediaIo::Legacy(card), Ok(legacy), None),
        Some(layout) => {
            let (db, log, media) = regions::split(card, layout);
            (
                MediaIo::Region(log),
                Geometry::new(layout.log().sectors() as u64),
                Some((db, media, layout)),
            )
        }
    };
    let legacy_card = database.is_none();
    let logs = match mount_logs(io, geometry, legacy_card) {
        Ok(fs) => Some(Rc::new(fs)),
        Err(error) => {
            log::warn!("SD logs offline: mount failed: {error:?}");
            None
        }
    };
    *podcasts = None;
    match database {
        Some((mut db, media, layout)) if allocated => {
            if wipe_catalogue(wipe, &mut db) {
                open_podcasts(db, media, layout, podcasts).await;
            }
        }
        Some(_) => {
            log::warn!("podcasts offline: PSRAM scratch allocation failed");
            if wipe {
                log::error!("factory reset: catalogue not erased, no PSRAM scratch");
            }
        }
        None => {
            log::info!("podcasts offline: existing whole-card LittleFS preserved");
            if wipe {
                log::error!("factory reset: catalogue not erased, card not v3");
            }
        }
    }
    if is_disabled() {
        return Err(Error::Io);
    }
    Ok(logs)
}

#[cfg_attr(
    not(feature = "sd-provision"),
    expect(
        unused_variables,
        reason = "only the sd-provision build formats, and only a legacy card"
    )
)]
fn mount_logs(
    io: MediaIo,
    geometry: Result<Geometry, Error>,
    legacy_card: bool,
) -> Result<MediaFs, Error> {
    let geometry = geometry?;
    let storage = SectorStorage::try_new_in(io, geometry, &esp_alloc::ExternalMemory)?;
    // Explicit provisioning remains legacy-only; normal boot never formats.
    #[cfg(feature = "sd-provision")]
    if provision::REQUEST == provision::Request::Format && legacy_card {
        let (fs, _) = littlefs::provision_once(storage, geometry)?;
        littlefs::prepare_for_writes(&fs)?;
        return Ok(fs);
    }
    littlefs::mount_for_writes(storage, geometry)
}

/// Formats the catalogue region when `wipe` asks; false if that failed.
///
/// A failed format leaves podcasts offline for this boot rather than
/// reopening the catalogue the factory reset meant to erase (t-445).
fn wipe_catalogue(wipe: bool, db: &mut RegionIo<CardIo>) -> bool {
    if !wipe {
        return true;
    }
    match RegionBackend::<RegionIo<CardIo>>::format(db) {
        Ok(()) => {
            log::warn!("factory reset: catalogue erased");
            true
        }
        Err(error) => {
            log::error!("factory reset: catalogue format failed ({error:?}); podcasts offline");
            false
        }
    }
}

/// Open the catalogue and media units; a failure leaves podcasts offline.
///
/// The catalogue (redb, its page cache in PSRAM) and the unit table open
/// synchronously, each through [`in_psram`] so their frames stay off the
/// owner's; the runtime is then built in PSRAM by [`install`].
async fn open_podcasts(
    db: RegionIo<CardIo>,
    media: RegionIo<CardIo>,
    layout: CardLayout,
    slot: &mut Option<Psram<PodcastOwner>>,
) {
    let started = Instant::now();
    let Ok(opened) = in_psram(|| async { open_catalogue(db, layout) }).await else {
        log::warn!("podcasts offline: PSRAM open state allocation failed");
        return;
    };
    let Some(mut catalogue) = opened else {
        return;
    };
    let units = in_psram(|| async {
        UnitMedia::open_in(
            &mut catalogue,
            media,
            layout.media_units(),
            &esp_alloc::ExternalMemory,
        )
    })
    .await;
    match units {
        Ok(Ok(units)) => {
            if install(slot, catalogue, units) {
                log::info!(
                    "podcasts online: catalogue opened in {} ms",
                    started.elapsed().as_millis()
                );
            }
        }
        Ok(Err(UnitError::Alloc)) | Err(_) => {
            log::warn!("podcasts offline: PSRAM media unit allocation failed")
        }
        Ok(Err(error)) => log::warn!("podcasts offline: media units open failed: {error:?}"),
    }
}

/// A corrupt catalogue is never repaired at boot (ADR-0015); the explicit
/// provisioning build accepts such a v3 card.
const CORRUPT_HINT: &str = "Corrupt; re-provision (erases the card) with `just sd-provision-v3`";

/// Open the redb catalogue on the database region; `None` (logged) leaves
/// podcasts offline.
#[inline(never)]
fn open_catalogue(db: RegionIo<CardIo>, layout: CardLayout) -> Option<Catalogue> {
    let sectors = layout.database().sectors();
    // SAFETY: the storage owner creates, uses and drops the catalogue and
    // this backend on core1 only; `PodcastOwner` holds `Rc`s, so it is
    // `!Send` and the compiler keeps the database on this core.
    let backend = match unsafe { RegionBackend::new(db, sectors) } {
        Ok(backend) => backend,
        Err(BackendError::Corrupt) => {
            log::warn!("podcasts offline: database region unusable: {CORRUPT_HINT}");
            return None;
        }
        Err(error) => {
            log::warn!("podcasts offline: database region unusable: {error:?}");
            return None;
        }
    };
    // Regression (t-498): a catalogue recreated without a factory reset left
    // no trace; log the record it opens and what the open did.
    let record = backend.record();
    log::info!(
        "podcasts: database record gen {} len {} fresh {}",
        record.generation,
        record.len,
        record.fresh
    );
    match Catalogue::open(backend) {
        Ok(catalogue) => {
            let opened = catalogue.opened();
            if opened.created || opened.reset_creation {
                log::warn!(
                    "podcasts: new empty catalogue (created {}, unfinished creation reset {})",
                    opened.created,
                    opened.reset_creation
                );
            }
            Some(catalogue)
        }
        Err(CatalogueError::Corrupt) => {
            log::warn!("podcasts offline: catalogue open failed: {CORRUPT_HINT}");
            None
        }
        Err(error) => {
            log::warn!("podcasts offline: catalogue open failed: {error:?}");
            None
        }
    }
}

/// Build the runtime in PSRAM; out of line so its temporaries stay off the
/// owner's frame. Whether the runtime was installed.
#[inline(never)]
fn install(slot: &mut Option<Psram<PodcastOwner>>, catalogue: Catalogue, units: UnitStore) -> bool {
    // Built field by field in its PSRAM allocation: no by-value `Runtime`
    // crosses core1's stack, whatever the optimiser does (t-205).
    match Runtime::new_in(catalogue, units, &esp_alloc::ExternalMemory) {
        Ok(mut runtime) => {
            // `ReadAudio` replies are allocated in PSRAM (t-199).
            runtime.set_chunk_allocator(&esp_alloc::ExternalMemory);
            *slot = Some(runtime);
            true
        }
        Err(_) => {
            log::warn!("podcasts offline: PSRAM runtime allocation failed");
            false
        }
    }
}

/// Await `make()`'s future from PSRAM, polled in a frame of its own: built
/// in place it is neither moved through core1's stack nor inlined into the
/// owner's frame. `Err` when PSRAM cannot hold it.
pub(super) async fn in_psram<F: core::future::Future>(
    make: impl FnOnce() -> F,
) -> Result<F::Output, AllocError> {
    theo_storage::future::run_in(make, &esp_alloc::ExternalMemory, STEP_FUTURE_BYTES).await
}
