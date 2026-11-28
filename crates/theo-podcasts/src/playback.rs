//! Saved playback positions (t-199): episode id → opaque `u64`.
//!
//! The table is created by the first write transaction, like the pruning
//! tables, so `validate` does not open it and no schema bump refuses an
//! existing card. A missing table reads as position 0.
use crate::{
    catalogue::{Catalogue, EpisodeId, Error, View, db_error},
    tables::PLAYBACK,
};
use redb::{ReadableTable, TableError};

impl Catalogue {
    /// The saved position of `id`; 0 when none was saved (or the table was
    /// never written).
    pub fn playback_position(&mut self, id: EpisodeId) -> Result<u64, Error> {
        self.begin()?;
        let result = self.view().and_then(|view| match view {
            View::Read(tx) => match tx.open_table(PLAYBACK) {
                Ok(table) => position(&table, id),
                Err(TableError::TableDoesNotExist(_)) => Ok(0),
                Err(e) => Err(db_error(e)),
            },
            View::Write(tx) => position(&tx.open_table(PLAYBACK).map_err(db_error)?, id),
        });
        self.finish(result)
    }

    /// Save `position` for the existing episode `id` in one commit; 0
    /// removes the entry. `NotFound` for an unknown episode.
    pub fn save_playback_position(
        &mut self,
        id: EpisodeId,
        position: u64,
        scratch: &mut [u8],
    ) -> Result<(), Error> {
        if self.get(id, scratch)?.is_none() {
            return Err(Error::NotFound);
        }
        self.begin()?;
        let result = self.save_inner(id, position);
        self.finish(result)
    }

    fn save_inner(&mut self, id: EpisodeId, position: u64) -> Result<(), Error> {
        let tx = self.write()?;
        let mut table = tx.open_table(PLAYBACK).map_err(db_error)?;
        if position == 0 {
            table.remove(id.0).map_err(db_error)?;
        } else {
            table.insert(id.0, position).map_err(db_error)?;
        }
        drop(table);
        self.done()
    }
}

fn position(table: &impl ReadableTable<u64, u64>, id: EpisodeId) -> Result<u64, Error> {
    Ok(table
        .get(id.0)
        .map_err(db_error)?
        .map_or(0, |value| value.value()))
}

#[cfg(test)]
#[path = "playback_tests.rs"]
mod tests;
