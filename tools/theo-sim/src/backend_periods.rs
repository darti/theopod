//! The selected show's years and months (t-286), resolved like the
//! firmware's `listing::Periods`: a level with a single entry selects it.

use super::{Backend, Episode};

/// The publication month of an episode; `UNDATED` without a date.
pub type Published = (u16, u8);

/// Year 0, month 0: the episodes without a publication date.
pub const UNDATED: Published = (0, 0);

/// A year (`month` 0) or a month of the selected show, with its counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodCount {
    /// Year, 0 for the undated episodes.
    pub year: u16,
    /// Month 1..=12; 0 for a year, or the undated episodes.
    pub month: u8,
    /// Its episodes.
    pub episodes: u32,
    /// Its episodes not marked played.
    pub unplayed: u32,
}

/// `asked` when listed, else the only entry, else none.
fn resolve<T: Copy + PartialEq>(asked: Option<T>, listed: &[T]) -> Option<T> {
    match asked {
        Some(asked) => listed.contains(&asked).then_some(asked),
        None if listed.len() == 1 => listed.first().copied(),
        None => None,
    }
}

/// Counts `episodes` by `key`, newest first (the undated, keyed 0, last).
fn count<'a>(
    episodes: impl Iterator<Item = &'a Episode>,
    key: impl Fn(&Episode) -> Published,
) -> Vec<PeriodCount> {
    let mut rows: Vec<PeriodCount> = Vec::new();
    for e in episodes {
        let (year, month) = key(e);
        let index = match rows.iter().position(|r| (r.year, r.month) == (year, month)) {
            Some(index) => index,
            None => {
                rows.push(PeriodCount {
                    year,
                    month,
                    episodes: 0,
                    unplayed: 0,
                });
                rows.len() - 1
            }
        };
        if let Some(row) = rows.get_mut(index) {
            row.episodes += 1;
            row.unplayed += u32::from(!e.played);
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse((r.year, r.month)));
    rows
}

impl Backend {
    fn of_selected_show(&self) -> impl Iterator<Item = &Episode> {
        self.episodes
            .iter()
            .filter(move |e| Some(e.show_id) == self.selected)
    }

    /// Selects a year of the selected show (none: back to its years); clears
    /// the month.
    pub fn select_year(&mut self, year: Option<u16>) {
        self.year = year;
        self.month = None;
    }

    /// Selects a month of the selected year (none: back to its months).
    pub fn select_month(&mut self, month: Option<u8>) {
        self.month = month;
    }

    /// The selected show's years, newest first, undated last.
    #[must_use]
    pub fn years(&self) -> Vec<PeriodCount> {
        count(self.of_selected_show(), |e| (e.published.0, 0))
    }

    /// The selected year's months, newest first; none without a year.
    #[must_use]
    pub fn months(&self) -> Vec<PeriodCount> {
        let Some(year) = self.selected_year() else {
            return Vec::new();
        };
        count(
            self.of_selected_show().filter(|e| e.published.0 == year),
            |e| e.published,
        )
    }

    /// The year asked when listed, else the show's only year.
    #[must_use]
    pub fn selected_year(&self) -> Option<u16> {
        let years: Vec<u16> = self.years().iter().map(|r| r.year).collect();
        resolve(self.year, &years)
    }

    /// The month asked when listed, else the year's only month.
    #[must_use]
    pub fn selected_month(&self) -> Option<u8> {
        let months: Vec<u8> = self.months().iter().map(|r| r.month).collect();
        resolve(self.month, &months)
    }

    /// Returns the selected month's episodes in catalogue order; none until
    /// a month is selected.
    #[must_use]
    pub fn episodes_of_selected(&self) -> Vec<&Episode> {
        let (Some(year), Some(month)) = (self.selected_year(), self.selected_month()) else {
            return Vec::new();
        };
        self.of_selected_show()
            .filter(|e| e.published == (year, month))
            .collect()
    }
}
