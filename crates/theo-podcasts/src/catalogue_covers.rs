//! Show covers in the catalogue (t-265, ADR-0045).
//!
//! A cover is [`COVER_CHUNKS`] rows of `COVER_PIXELS` plus one `COVER_SOURCES`
//! row holding the URL it was fetched from. The source row is the commit
//! marker: [`Catalogue::begin_cover`] removes it before the first chunk and
//! [`Catalogue::finish_cover`] writes it after the last, so a write cut in
//! between reads as no cover. Both tables are created by the first write, so
//! a catalogue from before covers keeps opening, and a missing table reads as
//! empty.
use super::{Catalogue, Error, MAX_RECORD_BYTES, SubscriptionId, View, db_error};
use crate::{
    cover::{COVER_BYTES, COVER_CHUNK, COVER_CHUNKS, COVER_URL_BYTES},
    tables::{COVER_PIXELS, COVER_SOURCES, SUBSCRIPTIONS, SYNC},
};
use core::ops::Bound;
use heapless::String;
use redb::{ReadableDatabase, ReadableTable, TableError, WriteTransaction};

/// Most subscriptions one [`Catalogue::next_cover_job`] call examines.
const SCAN_STEP: usize = 8;

/// The outcome of one [`Catalogue::next_cover_job`] call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoverScan {
    /// The first show whose cover is to be fetched, with the URL.
    pub job: Option<(SubscriptionId, String<COVER_URL_BYTES>)>,
    /// The last subscription examined, when more remain after it; `None` at
    /// the end.
    pub resume: Option<SubscriptionId>,
}

/// Bytes of chunk `index` of a complete cover.
fn chunk_len(index: u8) -> usize {
    let start = usize::from(index) * COVER_CHUNK;
    COVER_BYTES.saturating_sub(start).min(COVER_CHUNK)
}

fn check_index(index: u8) -> Result<(), Error> {
    if usize::from(index) < COVER_CHUNKS {
        Ok(())
    } else {
        Err(Error::InvalidState)
    }
}

/// `None` when the table was never created.
pub(super) fn existing<T>(opened: Result<T, TableError>) -> Result<Option<T>, Error> {
    match opened {
        Ok(table) => Ok(Some(table)),
        Err(TableError::TableDoesNotExist(_)) => Ok(None),
        Err(e) => Err(db_error(e)),
    }
}

/// Remove `show`'s cover source row and pixels, in `tx`.
pub(super) fn clear(tx: &WriteTransaction, show: u64) -> Result<(), Error> {
    tx.open_table(COVER_SOURCES)
        .map_err(db_error)?
        .remove(show)
        .map_err(db_error)?;
    let mut pixels = tx.open_table(COVER_PIXELS).map_err(db_error)?;
    for index in 0..COVER_CHUNKS {
        let index = u8::try_from(index).map_err(|_| Error::Corrupt)?;
        pixels.remove((show, index)).map_err(db_error)?;
    }
    Ok(())
}

impl Catalogue {
    /// The first subscription after `after` whose checkpoint has a cover URL
    /// that differs from the one its stored cover came from. Examines at
    /// most [`SCAN_STEP`] subscriptions; `resume` is the last one examined
    /// when more remain. An unreadable checkpoint is skipped: the next sync
    /// rewrites it.
    pub fn next_cover_job(
        &mut self,
        after: Option<SubscriptionId>,
        scratch: &mut [u8],
    ) -> Result<CoverScan, Error> {
        if scratch.len() < MAX_RECORD_BYTES {
            return Err(Error::BufferTooSmall);
        }
        // Outside a batch every write is committed, so a read sees it all.
        if self.batch || self.tx.is_some() {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.cover_job(after, scratch);
        self.finish(result)
    }

    fn cover_job(
        &self,
        after: Option<SubscriptionId>,
        scratch: &mut [u8],
    ) -> Result<CoverScan, Error> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let subscriptions = tx.open_table(SUBSCRIPTIONS).map_err(db_error)?;
        let sync = tx.open_table(SYNC).map_err(db_error)?;
        let sources = existing(tx.open_table(COVER_SOURCES))?;
        let lower = Bound::Excluded(after.map_or(0, |id| id.0));
        let mut range = subscriptions
            .range((lower, Bound::Unbounded))
            .map_err(db_error)?;
        let mut last = None;
        for _ in 0..SCAN_STEP {
            let Some(entry) = range.next() else {
                return Ok(CoverScan::default());
            };
            let id = entry.map_err(db_error)?.0.value();
            last = Some(SubscriptionId(id));
            let Some(record) = sync.get(id).map_err(db_error)? else {
                continue;
            };
            let record = record.value();
            let Some(buf) = scratch.get_mut(..record.len()) else {
                continue;
            };
            buf.copy_from_slice(record);
            let Some(checkpoint) = crate::sync::Checkpoint::decode(buf) else {
                continue;
            };
            if checkpoint.cover.is_empty() {
                continue;
            }
            let stored = match &sources {
                Some(table) => table.get(id).map_err(db_error)?,
                None => None,
            };
            if stored.is_some_and(|url| url.value() == checkpoint.cover.as_str()) {
                continue;
            }
            let more = range.next().transpose().map_err(db_error)?.is_some();
            return Ok(CoverScan {
                job: Some((SubscriptionId(id), checkpoint.cover)),
                resume: more.then_some(SubscriptionId(id)),
            });
        }
        let more = range.next().transpose().map_err(db_error)?.is_some();
        Ok(CoverScan {
            job: None,
            resume: last.filter(|_| more),
        })
    }

    /// Start replacing `show`'s cover: remove its source row and pixels, so
    /// the old cover reads as absent until [`Self::finish_cover`].
    pub fn begin_cover(&mut self, show: SubscriptionId) -> Result<(), Error> {
        self.begin()?;
        let result = self.begin_cover_inner(show.0);
        self.finish(result)
    }

    fn begin_cover_inner(&mut self, show: u64) -> Result<(), Error> {
        self.ensure_not_removed(show)?;
        clear(self.write()?, show)?;
        self.done()
    }

    /// Store chunk `index` (of at most [`COVER_CHUNK`] bytes) of `show`'s
    /// cover being written.
    pub fn put_cover_chunk(
        &mut self,
        show: SubscriptionId,
        index: u8,
        bytes: &[u8],
    ) -> Result<(), Error> {
        check_index(index)?;
        if bytes.len() > COVER_CHUNK {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.put_chunk_inner(show.0, index, bytes);
        self.finish(result)
    }

    fn put_chunk_inner(&mut self, show: u64, index: u8, bytes: &[u8]) -> Result<(), Error> {
        self.ensure_not_removed(show)?;
        let tx = self.write()?;
        tx.open_table(COVER_PIXELS)
            .map_err(db_error)?
            .insert((show, index), bytes)
            .map_err(db_error)?;
        self.done()
    }

    /// Commit `show`'s cover: refused with `InvalidState` unless every chunk
    /// is stored at its full length. `url` is the cover URL it came from.
    pub fn finish_cover(&mut self, show: SubscriptionId, url: &str) -> Result<(), Error> {
        if url.is_empty() || url.len() > COVER_URL_BYTES {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.finish_cover_inner(show.0, url);
        self.finish(result)
    }

    fn finish_cover_inner(&mut self, show: u64, url: &str) -> Result<(), Error> {
        self.ensure_not_removed(show)?;
        let tx = self.write()?;
        let pixels = tx.open_table(COVER_PIXELS).map_err(db_error)?;
        let mut total = 0;
        for index in 0..COVER_CHUNKS {
            let index = u8::try_from(index).map_err(|_| Error::Corrupt)?;
            let stored = pixels.get((show, index)).map_err(db_error)?;
            let len = stored.map_or(0, |chunk| chunk.value().len());
            if len != chunk_len(index) {
                return Err(Error::InvalidState);
            }
            total += len;
        }
        drop(pixels);
        if total != COVER_BYTES {
            return Err(Error::InvalidState);
        }
        tx.open_table(COVER_SOURCES)
            .map_err(db_error)?
            .insert(show, url)
            .map_err(db_error)?;
        self.done()
    }

    /// Copy chunk `index` of `show`'s cover into `out`; its length. `None`
    /// when the cover is absent: no source row, or the chunk is missing or
    /// short (a torn write).
    pub fn cover_chunk(
        &mut self,
        show: SubscriptionId,
        index: u8,
        out: &mut [u8],
    ) -> Result<Option<usize>, Error> {
        check_index(index)?;
        if out.len() < chunk_len(index) {
            return Err(Error::BufferTooSmall);
        }
        self.begin()?;
        let result = self.view().and_then(|view| match view {
            View::Read(tx) => {
                let Some(sources) = existing(tx.open_table(COVER_SOURCES))? else {
                    return Ok(None);
                };
                let Some(pixels) = existing(tx.open_table(COVER_PIXELS))? else {
                    return Ok(None);
                };
                read_chunk(&sources, &pixels, show.0, index, out)
            }
            View::Write(tx) => {
                let sources = tx.open_table(COVER_SOURCES).map_err(db_error)?;
                let pixels = tx.open_table(COVER_PIXELS).map_err(db_error)?;
                read_chunk(&sources, &pixels, show.0, index, out)
            }
        });
        self.finish(result)
    }
}

fn read_chunk(
    sources: &impl ReadableTable<u64, &'static str>,
    pixels: &impl ReadableTable<(u64, u8), &'static [u8]>,
    show: u64,
    index: u8,
    out: &mut [u8],
) -> Result<Option<usize>, Error> {
    if sources.get(show).map_err(db_error)?.is_none() {
        return Ok(None);
    }
    let Some(chunk) = pixels.get((show, index)).map_err(db_error)? else {
        return Ok(None);
    };
    let chunk = chunk.value();
    if chunk.len() != chunk_len(index) {
        return Ok(None);
    }
    out.get_mut(..chunk.len())
        .ok_or(Error::BufferTooSmall)?
        .copy_from_slice(chunk);
    Ok(Some(chunk.len()))
}

#[cfg(test)]
#[path = "catalogue_covers_tests.rs"]
mod tests;
