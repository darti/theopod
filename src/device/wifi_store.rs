//! Known Wi-Fi networks in the `nvs` data partition of the internal flash.
//!
//! - [`open`]: finds the partition and binds [`theo_wifi::Store`] to it.
//! - [`load_or_reset`]: reads the list at start, erasing a corrupt store.
//!
//! The default partition table leaves `nvs` unused (ESP-IDF NVS is not
//! used by this firmware). The range comes from the table read at run
//! time, so a custom table moves the store without a code change.

use embassy_embedded_hal::adapter::BlockingAsync;
use esp_bootloader_esp_idf::partitions::{
    DataPartitionSubType, PARTITION_TABLE_MAX_LEN, PartitionType, read_partition_table,
};
use esp_storage::FlashStorage;
use theo_wifi::{KnownNetworks, Store, StoreError};

/// The internal flash as an async NOR flash.
pub type Flash = BlockingAsync<FlashStorage<'static>>;

/// Flash page the store erases at a time.
const PAGE: u32 = FlashStorage::SECTOR_SIZE;

/// Fewest pages `sequential-storage` needs.
const MIN_PAGES: u32 = 2;

/// The known networks, persisted in the `nvs` partition.
pub struct Region {
    store: Store<Flash>,
}

impl Region {
    /// Reads the stored list; empty when nothing was stored.
    pub async fn load(&mut self) -> Result<KnownNetworks, StoreError> {
        self.store.load().await
    }

    /// Replaces the stored list.
    pub async fn save(&mut self, known: &KnownNetworks) -> Result<(), StoreError> {
        self.store.save(known).await
    }

    /// Erases the whole partition.
    pub async fn erase(&mut self) -> Result<(), StoreError> {
        self.store.erase().await
    }
}

/// Opens the store on the `data/nvs` partition, `None` when unusable.
///
/// Call once: the flash peripheral is consumed. Writes park the second
/// core for their duration (`multicore_auto_park`).
pub fn open(flash: esp_hal::peripherals::FLASH<'static>) -> Option<Region> {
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
        log::warn!("wifi: no nvs partition; networks not stored");
        return None;
    };
    log::info!(
        "wifi: credential store at {:#x}, {} KB",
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

/// Reads the list at start; a corrupt store is erased, a flash fault ignored.
pub async fn load_or_reset(region: &mut Region) -> KnownNetworks {
    match region.load().await {
        Ok(known) => known,
        Err(StoreError::Corrupt) => {
            if region.erase().await.is_err() {
                log::warn!("wifi: credential store corrupt; erase failed");
            } else {
                log::warn!("wifi: credential store corrupt; erased");
            }
            KnownNetworks::default()
        }
        Err(StoreError::Flash) => {
            log::warn!("wifi: credential store unreadable; starting empty");
            KnownNetworks::default()
        }
    }
}
