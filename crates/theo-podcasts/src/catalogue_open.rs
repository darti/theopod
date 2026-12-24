//! Opening the catalogue, and what the open did (t-498).
use super::{CACHE_BYTES, Catalogue, Error, MAX_EPISODES, db_error, open_error, shows};
use crate::tables::*;
use redb::{Database, ReadableDatabase, StorageBackend};
use theo_storage::{redb_backend::RegionBackend, sector::SectorIo};

/// What [`Catalogue::open`] did; the default is a plain reopen.
///
/// The boot logs it: a catalogue recreated without a factory reset left no
/// trace before (t-498).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Opened {
    /// The database had no tables: they were created empty.
    pub created: bool,
    /// A creation cut short on a fresh region was reset first.
    pub reset_creation: bool,
}

impl Catalogue {
    /// Open the catalogue; create its tables if the database has none.
    ///
    /// Only an explicitly provisioned region holds a database without
    /// tables (`RegionBackend` refuses a missing length record), so this
    /// never formats user data. A database with tables is only validated:
    /// a missing table or another schema is refused: no catalogue table is
    /// created or rewritten (redb still writes its own header and allocator
    /// state).
    ///
    /// A fresh region (provisioned, catalogue not yet created) whose redb
    /// file lacks its magic is a creation cut short: it is reset to empty
    /// and created again. The fresh flag is cleared once the tables are
    /// durable, so a region that may hold data is never reset (ADR-0015).
    pub fn open<D: SectorIo + 'static>(backend: RegionBackend<D>) -> Result<Self, Error> {
        let reset_creation = backend.reset_unfinished_creation().map_err(db_error)?;
        let fresh_flag = backend.fresh_flag();
        let mut catalogue = Self::open_database(backend)?;
        catalogue.opened.reset_creation = reset_creation;
        if let Some(flag) = fresh_flag {
            flag.clear().map_err(db_error)?;
        }
        Ok(catalogue)
    }

    fn open_database(backend: impl StorageBackend) -> Result<Self, Error> {
        let db = Database::builder()
            .set_cache_size(CACHE_BYTES)
            .create_with_backend(backend)
            .map_err(open_error)?;
        let mut catalogue = Self {
            tx: None,
            db,
            next: 0,
            enabled: true,
            batch: false,
            commits: 0,
            limit: MAX_EPISODES,
            shows_indexed: false,
            opened: Opened::default(),
        };
        let fresh = {
            let tx = catalogue.db.begin_read().map_err(db_error)?;
            tx.list_tables().map_err(db_error)?.next().is_none()
        };
        if fresh {
            catalogue.create_tables()?;
        }
        catalogue.opened.created = fresh;
        catalogue.validate()?;
        Ok(catalogue)
    }

    fn create_tables(&mut self) -> Result<(), Error> {
        let mut tx = self.db.begin_write().map_err(db_error)?;
        tx.set_quick_repair(true);
        tx.open_table(EPISODES).map_err(db_error)?;
        tx.open_table(EPISODE_IDENTITY).map_err(db_error)?;
        tx.open_table(AUDIO).map_err(db_error)?;
        tx.open_table(SUBSCRIPTIONS).map_err(db_error)?;
        tx.open_table(SHOWS).map_err(db_error)?;
        tx.open_table(SYNC).map_err(db_error)?;
        tx.open_table(UNIT_PAGES).map_err(db_error)?;
        tx.open_table(UNIT_EXTENTS).map_err(db_error)?;
        tx.open_table(EVICTABLE).map_err(db_error)?;
        tx.open_table(PRUNABLE).map_err(db_error)?;
        tx.open_table(SUBSCRIPTION_EPISODES).map_err(db_error)?;
        tx.open_table(SUBSCRIPTION_SIZES).map_err(db_error)?;
        tx.open_table(SHOW_INDEX).map_err(db_error)?;
        tx.open_table(SHOW_UNPLAYED).map_err(db_error)?;
        {
            let mut counters = tx.open_table(COUNTERS).map_err(db_error)?;
            for (key, value) in [
                (SCHEMA_KEY, SCHEMA),
                (NEXT_EPISODE, 1),
                (NEXT_SUBSCRIPTION, 1),
                (UNITS_USED, 0),
                (SHOW_INDEXED, shows::INDEXED),
            ] {
                counters.insert(key, value).map_err(db_error)?;
            }
        }
        tx.commit().map_err(db_error)
    }

    /// What the open of this catalogue did.
    pub fn opened(&self) -> Opened {
        self.opened
    }
}
