//! Flash store of the known networks, the language and whether Wi-Fi is on:
//! three `sequential-storage` map records.

use core::ops::Range;

use embedded_storage_async::nor_flash::{MultiwriteNorFlash, NorFlash};
use sequential_storage::cache::{Cache, Uncached};
use sequential_storage::map::{MapConfig, MapStorage, SerializationError, Value};
use snafu::Snafu;
use zeroize::{Zeroize, Zeroizing};

use crate::known::KnownNetworks;
use crate::language::Language;
use crate::store_codec::{MAX_ENCODED, decode, encode};

/// Scratch size the map needs: one record plus item header, word-padded.
pub const STORE_BUFFER: usize = 640;

// Record, item header and word padding fit the scratch buffer.
const _: () = assert!(MAX_ENCODED + 64 <= STORE_BUFFER);

/// The map key of the known networks.
const NETWORKS_KEY: u8 = 0;
/// The map key of the language.
const LANGUAGE_KEY: u8 = 1;
/// Layout version of the language record `[version, code]`.
const LANGUAGE_VERSION: u8 = 1;
/// The map key of whether Wi-Fi is on (t-493).
const WIFI_ON_KEY: u8 = 2;
/// Layout version of the Wi-Fi record `[version, 0 or 1]`.
const WIFI_ON_VERSION: u8 = 1;

/// Why the store failed. Carries no data, so nothing secret can leak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(context(suffix(false)), visibility(pub(crate)))]
pub enum StoreError {
    /// The flash read, write or erase failed.
    #[snafu(display("flash access failed"))]
    Flash,
    /// A stored record is not valid.
    #[snafu(display("stored record is corrupt"))]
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

/// The settings persisted in a flash range.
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
            .fetch_item::<&[u8]>(&mut self.buffer[..], &NETWORKS_KEY)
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
            .store_item(&mut self.buffer[..], &NETWORKS_KEY, &Encoded(known))
            .await
            .map_err(map_error);
        self.buffer.zeroize();
        result
    }

    /// Reads the language; `None` when absent or of an unknown code.
    pub async fn load_language(&mut self) -> Result<Option<Language>, StoreError> {
        let fetched = self
            .map
            .fetch_item::<&[u8]>(&mut self.buffer[..], &LANGUAGE_KEY)
            .await
            .map_err(map_error);
        let result = match fetched {
            Ok(Some([LANGUAGE_VERSION, code])) => Ok(Language::from_code(*code)),
            Ok(Some(_)) => Err(StoreError::Corrupt),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        self.buffer.zeroize();
        result
    }

    /// Replaces the stored language.
    pub async fn save_language(&mut self, language: Language) -> Result<(), StoreError> {
        let record = [LANGUAGE_VERSION, language.code()];
        let result = self
            .map
            .store_item(&mut self.buffer[..], &LANGUAGE_KEY, &record.as_slice())
            .await
            .map_err(map_error);
        self.buffer.zeroize();
        result
    }

    /// Reads whether Wi-Fi is on; `None` when never chosen.
    pub async fn load_wifi_on(&mut self) -> Result<Option<bool>, StoreError> {
        let fetched = self
            .map
            .fetch_item::<&[u8]>(&mut self.buffer[..], &WIFI_ON_KEY)
            .await
            .map_err(map_error);
        let result = match fetched {
            Ok(Some([WIFI_ON_VERSION, on @ (0 | 1)])) => Ok(Some(*on == 1)),
            Ok(Some(_)) => Err(StoreError::Corrupt),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        self.buffer.zeroize();
        result
    }

    /// Replaces the stored Wi-Fi choice.
    pub async fn save_wifi_on(&mut self, on: bool) -> Result<(), StoreError> {
        let record = [WIFI_ON_VERSION, u8::from(on)];
        let result = self
            .map
            .store_item(&mut self.buffer[..], &WIFI_ON_KEY, &record.as_slice())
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

/// Removal clears bits in place, so it needs a multiwrite flash.
impl<F: MultiwriteNorFlash> Store<F> {
    /// Removes the networks and keeps the other settings.
    pub async fn remove_networks(&mut self) -> Result<(), StoreError> {
        let result = self
            .map
            .remove_item(&mut self.buffer[..], &NETWORKS_KEY)
            .await
            .map_err(map_error);
        self.buffer.zeroize();
        result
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
