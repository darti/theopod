//! Periods: a show's episodes per calendar month (t-286, ADR-0042).
//!
//! The UI drills a show down by year, then month, each with its episode
//! and unplayed counts. The show index (ADR-0041) keeps each show's episodes
//! by date with their read flags, so the months and both counts are counted
//! from its keys: no counts to keep in step. A show can hold the whole
//! catalogue, so its keys are read in bounded pages (`show_scale_tests`).
//!
//! Months are UTC calendar months. MVP: #t-300 the catalogue does not know
//! the pod's time zone, so an episode published near midnight on a month's
//! last day can land in the next month.
use super::shows::{ShowCursor, cursor, show_key};
use super::{Catalogue, Error, SubscriptionId, db_error};
use crate::tables::SHOW_INDEX;
use core::ops::Bound;
use redb::{ReadableDatabase, ReadableTable};

/// A calendar month of years 1..=9999, or [`UNDATED`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    /// 1..=9999; 0 when undated.
    pub year: u16,
    /// 1..=12; 0 when undated.
    pub month: u8,
}

/// The month of episodes without a publication date.
pub const UNDATED: Month = Month::new(0, 0);

/// Dates before year 1 count in its first month, after 9999 in its last.
const FIRST: Month = Month::new(1, 1);
const LAST: Month = Month::new(9999, 12);
const DAY: i64 = 86_400;

/// Most index keys one [`Catalogue::show_periods`] page reads: about 26
/// leaves, half the request budget on a cold cache.
pub const PERIOD_KEYS: usize = 2048;

/// Most periods one page lists: eight years of months.
pub const PERIOD_ROWS: usize = 96;

impl Month {
    /// `month` of `year`, unchecked.
    #[must_use]
    pub const fn new(year: u16, month: u8) -> Self {
        Self { year, month }
    }

    /// The calendar month (UTC) of a publication date.
    #[must_use]
    pub fn of(published: Option<i64>) -> Self {
        let Some(seconds) = published else {
            return UNDATED;
        };
        let (year, month) = civil(seconds.div_euclid(DAY));
        match u16::try_from(year) {
            Ok(year @ 1..=9999) => Self::new(year, month),
            _ if year < 1 => FIRST,
            _ => LAST,
        }
    }

    /// True for [`UNDATED`] and real months of years 1..=9999.
    #[must_use]
    pub fn valid(self) -> bool {
        self == UNDATED || ((1..=9999).contains(&self.year) && (1..=12).contains(&self.month))
    }
}

/// Year and month of a day count since 1970-01-01 (proleptic Gregorian;
/// H. Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    // `month` is 1..=12.
    (year, u8::try_from(month).unwrap_or(1))
}

/// Days from 1970-01-01 to the first day of `month` of `year` (Hinnant's
/// `days_from_civil`).
pub(crate) fn first_day(year: i64, month: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The `SHOW_INDEX` key part of `period`'s episodes: dated (1) or not (0),
/// then the first and last date, both included. `None` when invalid.
pub(super) fn dates(period: Month) -> Option<(u8, i64, i64)> {
    if !period.valid() {
        return None;
    }
    if period == UNDATED {
        return Some((0, i64::MIN, i64::MAX));
    }
    let (year, month) = (i64::from(period.year), i64::from(period.month));
    let start = if period == FIRST {
        i64::MIN
    } else {
        first_day(year, month) * DAY
    };
    let end = if period == LAST {
        i64::MAX
    } else {
        let (year, month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        first_day(year, month) * DAY - 1
    };
    Some((1, start, end))
}

impl Catalogue {
    /// The periods of `subscription` that hold episodes, older than `before`
    /// (from the newest when `None`), newest first and [`UNDATED`] last,
    /// each with its episode and unplayed counts: one page of at most
    /// [`PERIOD_KEYS`] index keys and [`PERIOD_ROWS`] periods, in one read
    /// transaction. Returns where the next page starts, `None` once listed;
    /// a period cut by the key bound continues on the next page.
    /// `InvalidState` until the show index is complete.
    pub fn show_periods(
        &mut self,
        subscription: SubscriptionId,
        before: Option<ShowCursor>,
        emit: impl FnMut(Month, u32, u32),
    ) -> Result<Option<ShowCursor>, Error> {
        if !self.shows_indexed {
            return Err(Error::InvalidState);
        }
        self.begin()?;
        let result = self.show_periods_inner(subscription, before, emit);
        self.finish(result)
    }

    fn show_periods_inner(
        &self,
        subscription: SubscriptionId,
        before: Option<ShowCursor>,
        mut emit: impl FnMut(Month, u32, u32),
    ) -> Result<Option<ShowCursor>, Error> {
        let tx = self.db.begin_read().map_err(db_error)?;
        let index = tx.open_table(SHOW_INDEX).map_err(db_error)?;
        let first = (subscription.0, 0, i64::MIN, 0);
        let upper = match before {
            Some((published, id)) => Bound::Excluded(show_key(subscription, id, published)),
            None => Bound::Included((subscription.0, u8::MAX, i64::MAX, u64::MAX)),
        };
        // The period being counted: keys come by date, so each period's
        // keys are consecutive.
        let mut run: Option<(Month, u32, u32)> = None;
        let (mut visited, mut emitted, mut last) = (0, 0, None);
        for entry in index
            .range((Bound::Included(first), upper))
            .map_err(db_error)?
            .rev()
        {
            let (key, unplayed) = entry.map_err(db_error)?;
            let key = key.value();
            let (_, dated, date, _) = key;
            let month = Month::of((dated != 0).then_some(date));
            let unplayed = u32::from(unplayed.value() != 0);
            match &mut run {
                Some((current, episodes, fresh)) if *current == month => {
                    *episodes += 1;
                    *fresh += unplayed;
                }
                _ => {
                    // The last row is kept for the run, emitted below.
                    if emitted + 1 == PERIOD_ROWS {
                        break;
                    }
                    if let Some((done, episodes, fresh)) = run.replace((month, 1, unplayed)) {
                        emit(done, episodes, fresh);
                        emitted += 1;
                    }
                }
            }
            visited += 1;
            last = Some(key);
            if visited == PERIOD_KEYS {
                break;
            }
        }
        // A page that stops exactly on the show's last key still returns a
        // cursor: the next page, empty, ends the listing.
        let more = visited == PERIOD_KEYS || emitted + 1 == PERIOD_ROWS;
        if let Some((done, episodes, fresh)) = run {
            emit(done, episodes, fresh);
        }
        Ok(last.filter(|_| more).map(cursor))
    }
}

#[cfg(test)]
#[path = "catalogue_periods_tests.rs"]
mod tests;
