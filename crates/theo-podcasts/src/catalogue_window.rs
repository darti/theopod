//! A show's unread episodes, newest first, by index key only (t-463).
use super::shows::MAX_VISITED;
use super::{Catalogue, EpisodeId, Error, SubscriptionId, db_error};
use crate::tables::SHOW_INDEX;
use core::ops::Bound;
use redb::{ReadableDatabase, ReadableTable};

/// Episodes of each show kept downloaded ahead of the listener.
pub const AUTO_DOWNLOADS: u8 = 10;

/// A `SHOW_INDEX` key without its show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowKey {
    pub dated: u8,
    pub date: i64,
    pub id: EpisodeId,
}

/// How a walk ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowEnd {
    Full,
    Exhausted,
    Bounded(ShowKey),
}

impl Catalogue {
    /// Whether the show index holds every episode (ADR-0041).
    pub fn shows_indexed(&self) -> bool {
        self.shows_indexed
    }

    /// Up to `max` unread keys of `show` strictly older than `below` (from
    /// the newest when `None`), newest first, as `show_episodes` orders
    /// them. Reads index keys only and visits at most [`MAX_VISITED`] of
    /// them in one read transaction. `InvalidState` until the show index is
    /// complete.
    pub fn unread_below(
        &mut self,
        show: SubscriptionId,
        below: Option<ShowKey>,
        max: u8,
        emit: impl FnMut(ShowKey),
    ) -> Result<WindowEnd, Error> {
        if !self.shows_indexed {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.unread_below_inner(show, below, max, emit);
        self.finish(result)
    }

    fn unread_below_inner(
        &self,
        show: SubscriptionId,
        below: Option<ShowKey>,
        max: u8,
        mut emit: impl FnMut(ShowKey),
    ) -> Result<WindowEnd, Error> {
        if max == 0 {
            return Ok(WindowEnd::Full);
        }
        let tx = self.db.begin_read().map_err(db_error)?;
        let index = tx.open_table(SHOW_INDEX).map_err(db_error)?;
        let lower = Bound::Included((show.0, 0, i64::MIN, 0));
        let upper = match below {
            Some(key) => Bound::Excluded((show.0, key.dated, key.date, key.id.0)),
            None => Bound::Included((show.0, u8::MAX, i64::MAX, u64::MAX)),
        };
        let (mut visited, mut emitted, mut last) = (0, 0, None);
        for entry in index.range((lower, upper)).map_err(db_error)?.rev() {
            if let (MAX_VISITED, Some(last)) = (visited, last) {
                return Ok(WindowEnd::Bounded(last));
            }
            let (key, unread) = entry.map_err(db_error)?;
            let (_, dated, date, id) = key.value();
            let key = ShowKey {
                dated,
                date,
                id: EpisodeId(id),
            };
            visited += 1;
            last = Some(key);
            if unread.value() == 1 {
                emit(key);
                emitted += 1;
                if emitted == max {
                    return Ok(WindowEnd::Full);
                }
            }
        }
        Ok(WindowEnd::Exhausted)
    }
}

#[cfg(test)]
#[path = "catalogue_window_tests.rs"]
mod tests;
