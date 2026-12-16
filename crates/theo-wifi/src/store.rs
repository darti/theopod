//! Flash store of the known networks, one `sequential-storage` map record.

use core::ops::Range;

use embedded_storage_async::nor_flash::NorFlash;
use sequential_storage::cache::{Cache, Uncached};
use sequential_storage::map::{MapConfig, MapStorage, SerializationError, Value};
use snafu::Snafu;
use zeroize::{Zeroize, Zeroizing};

use crate::known::KnownNetworks;
use crate::store_codec::{MAX_ENCODED, decode, encode};

/// Scratch size the map needs: one record plus item header, word-padded.
pub const STORE_BUFFER: usize = 640;

// Record, item header and word padding fit the scratch buffer.
const _: () = assert!(MAX_ENCODED + 64 <= STORE_BUFFER);

/// The single map key under which the list is stored.
const KEY: u8 = 0;

/// Why the store failed. Carries no data, so nothing secret can leak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(context(suffix(false)), visibility(pub(crate)))]
pub enum StoreError {
    /// The flash read, write or erase failed.
    #[snafu(display("flash access failed"))]
    Flash,
    /// The stored record is not a valid list.
    #[snafu(display("stored networks are corrupt"))]
    Corrupt,
}

/// Cache-less map over the flash type.
type Map<F> = MapStorage<u8, F, Cache<Uncached, Uncached, Uncached, u8>>;

/// Serializes a list straight into the map's scratch buffer.
struct Encoded<'a>(&'a KnownNetworks);

impl Value<'_> for Encoded<'_> {
    fn serialize_into(&self, buffer: &mut [u8]) -> Result<usize, SerializationError> {
        encode(self.0, buffer).ok_or(SerializationError::InvalidData)
    }

    fn deserialize_from(_: &[u8]) -> Result<(Self, usize), SerializationError> {
        Err(SerializationError::InvalidFormat)
    }
}

/// The known networks persisted in a flash range.
///
/// The scratch buffer holds passphrases and is zeroed after every call
/// and on drop.
pub struct Store<F: NorFlash> {
    map: Map<F>,
    buffer: Zeroizing<[u8; STORE_BUFFER]>,
}

impl<F: NorFlash> Store<F> {
    /// Opens the store over `range` (erase-aligned, at least two pages).
    pub fn new(flash: F, range: Range<u32>) -> Self {
        Self {
            map: MapStorage::new(flash, MapConfig::new(range), Cache::new_uncached()),
            buffer: Zeroizing::new([0; STORE_BUFFER]),
        }
    }

    /// Returns the flash, for tests that simulate a reboot.
    #[cfg(test)]
    pub(crate) fn into_flash(self) -> F {
        self.map.destroy().0
    }

    /// Reads the list; empty when nothing was stored.
    pub async fn load(&mut self) -> Result<KnownNetworks, StoreError> {
        let fetched = self
            .map
            .fetch_item::<&[u8]>(&mut self.buffer[..], &KEY)
            .await
            .map_err(map_error);
        let result = match fetched {
            Ok(Some(bytes)) => decode(bytes),
            Ok(None) => Ok(KnownNetworks::new()),
            Err(error) => Err(error),
        };
        self.buffer.zeroize();
        result
    }

    /// Replaces the stored list.
    ///
    /// A power loss during the call leaves the old or the new list.
    pub async fn save(&mut self, known: &KnownNetworks) -> Result<(), StoreError> {
        let result = self
            .map
            .store_item(&mut self.buffer[..], &KEY, &Encoded(known))
            .await
            .map_err(map_error);
        self.buffer.zeroize();
        result
    }

    /// Erases the whole range.
    pub async fn erase(&mut self) -> Result<(), StoreError> {
        self.map.erase_all().await.map_err(map_error)
    }
}

/// Maps a map error: damaged flash content is `Corrupt`, the rest `Flash`.
fn map_error<E>(error: sequential_storage::Error<E>) -> StoreError {
    match error {
        sequential_storage::Error::Corrupted { .. }
        | sequential_storage::Error::SerializationError(_) => StoreError::Corrupt,
        _ => StoreError::Flash,
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod store_tests;
