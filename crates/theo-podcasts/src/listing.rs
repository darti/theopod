//! Compact show, period and episode rows for the device UI (t-268, t-289,
//! t-286).
//!
//! The UI lists shows through [`crate::runtime::Command::Shows`], a show's
//! years and months through [`crate::runtime::Command::Periods`] and one
//! month's episodes through [`crate::runtime::Command::ShowEpisodes`]: one
//! bounded page per request, read from the show index (ADR-0041, ADR-0042),
//! each record copied into an owned row so no view into the owner's scratch
//! buffer escapes.
use crate::catalogue::{
    AudioState, Catalogue, Episode, EpisodeId, Error, MAX_SCAN_RECORDS, Month, PERIOD_ROWS,
    ShowCursor, SubscriptionId,
};
use crate::runtime::LINED_UP;
use crate::sync::SHOW_TITLE_BYTES;
use alloc::vec::Vec as AllocVec;
use heapless::{String, Vec};

/// Most shows and most episodes of the selected show the UI lists.
pub const MAX_LISTED: usize = 50;

/// Longest episode title kept, in bytes; longer ones are cut on a char
/// boundary. Keeps a page of rows near the size of a URL reply.
pub const EPISODE_TITLE_BYTES: usize = 80;

/// One episode as the UI lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeRow {
    pub id: EpisodeId,
    pub subscription: SubscriptionId,
    pub title: String<EPISODE_TITLE_BYTES>,
    /// From the feed, when it announced one.
    pub duration_seconds: Option<u32>,
    pub published: Option<i64>,
    pub read: bool,
    pub audio: AudioState,
}

/// One page of a show's rows, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpisodePage {
    pub rows: Vec<EpisodeRow, MAX_SCAN_RECORDS>,
    /// Where the next page starts; `None` once the show is listed. It can
    /// follow an empty page: skipped entries also move it.
    pub resume: Option<ShowCursor>,
    /// Stale index entries passed over (ADR-0041); the caller logs them.
    pub skipped: u32,
}

impl EpisodeRow {
    fn new(episode: &Episode<'_>) -> Self {
        Self {
            id: episode.id,
            subscription: episode.subscription,
            title: displayed(episode.metadata.title),
            duration_seconds: episode.metadata.duration_seconds,
            published: episode.metadata.published,
            read: episode.state.read,
            audio: episode.state.audio,
        }
    }
}

/// The page of `show`'s rows older than `before` (from the newest when
/// `None`), only those of `period` when given, from the show index
/// (ADR-0041, ADR-0042).
pub fn episodes(
    catalogue: &mut Catalogue,
    show: SubscriptionId,
    period: Option<Month>,
    before: Option<ShowCursor>,
    scratch: &mut [u8],
) -> Result<EpisodePage, Error> {
    let mut rows = Vec::new();
    let scan = catalogue.show_episodes(show, period, before, scratch, |episode| {
        // Cannot fail: a page holds at most `MAX_SCAN_RECORDS`.
        let _ = rows.push(EpisodeRow::new(&episode));
    })?;
    Ok(EpisodePage {
        rows,
        resume: scan.resume,
        skipped: scan.skipped,
    })
}

/// One show as the Library screen lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowRow {
    pub id: SubscriptionId,
    /// Empty until the show's first complete sync.
    pub title: String<SHOW_TITLE_BYTES>,
    /// Episodes not marked read.
    pub unplayed: u32,
}

/// Episodes not marked read, over every show of `shows` (the home badge).
#[must_use]
pub fn unplayed_total(shows: &[ShowRow]) -> u64 {
    shows.iter().map(|show| u64::from(show.unplayed)).sum()
}

/// Shows listed per [`shows`] page.
pub const SHOW_PAGE: usize = 8;

/// One page of shows, in follow order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShowPage {
    pub rows: Vec<ShowRow, SHOW_PAGE>,
    /// Ask again after the last row while this holds.
    pub has_more: bool,
}

/// The page of shows followed after `after` (from the first when `None`),
/// each with its unplayed count from the show index (ADR-0041), in one read
/// transaction.
pub fn shows(catalogue: &mut Catalogue, after: Option<SubscriptionId>) -> Result<ShowPage, Error> {
    let mut rows = Vec::new();
    let has_more = catalogue.shows(after, SHOW_PAGE, |subscription, unplayed| {
        // Cannot fail: a page holds at most `SHOW_PAGE`.
        let _ = rows.push(ShowRow {
            id: subscription.id,
            title: displayed(&subscription.title),
            unplayed: u32::try_from(unplayed).unwrap_or(u32::MAX),
        });
    })?;
    Ok(ShowPage { rows, has_more })
}

/// Most years listed for one show: the newest dated ones, then the undated
/// one, which always keeps its row.
pub const MAX_YEARS: usize = 32;

/// A year, or a month of it, with its episode counts. `month` is 0 in a
/// year row; the undated episodes are year 0, month 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PeriodRow {
    /// Year, 0 for the undated episodes.
    pub year: u16,
    /// Month 1..=12; 0 in a year row and for the undated episodes.
    pub month: u8,
    /// Episodes in the period.
    pub episodes: u32,
    /// Episodes not marked read.
    pub unplayed: u32,
}

/// A show's years, and the months of the selected one (ADR-0042).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Periods {
    /// Newest first, undated last; at most [`MAX_YEARS`].
    pub years: Vec<PeriodRow, MAX_YEARS>,
    /// The months of `year` with episodes, newest first.
    pub months: Vec<PeriodRow, 12>,
    /// The year asked for when listed, else the only year; `None` when the
    /// UI must pick one.
    pub year: Option<u16>,
    /// The month of `year` asked for when listed, else its only month.
    pub month: Option<u8>,
    /// False when the pages stopped early: the counts may miss older
    /// periods, and no single entry is selected on the UI's behalf.
    pub complete: bool,
    /// The year whose months [`Periods::add`] keeps; the newest when `None`.
    asked: Option<u16>,
}

/// One page of a show's periods, newest first (ADR-0042): add each to a
/// [`Periods`] with [`Periods::add`], then [`Periods::resolve`] it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeriodPage {
    /// Months, with the undated episodes as [`crate::catalogue::UNDATED`]
    /// last; the last row may continue on the next page.
    pub rows: Vec<PeriodRow, PERIOD_ROWS>,
    /// Where the next page starts; `None` once listed.
    pub resume: Option<ShowCursor>,
}

/// `show`'s periods older than `before` (from the newest when `None`), one
/// page bounded to a request's budget (ADR-0042).
pub fn period_page(
    catalogue: &mut Catalogue,
    show: SubscriptionId,
    before: Option<ShowCursor>,
) -> Result<PeriodPage, Error> {
    let mut page = PeriodPage::default();
    page.resume =
        catalogue.show_periods(show, before, |Month { year, month }, episodes, unplayed| {
            // Cannot fail: a page emits at most `PERIOD_ROWS` periods.
            let _ = page.rows.push(PeriodRow {
                year,
                month,
                episodes,
                unplayed,
            });
        })?;
    Ok(page)
}

/// `into` plus `row`'s counts, saturating.
fn count(into: &mut PeriodRow, row: &PeriodRow) {
    into.episodes = into.episodes.saturating_add(row.episodes);
    into.unplayed = into.unplayed.saturating_add(row.unplayed);
}

impl Periods {
    /// Empty, keeping the months of `year` (of the newest year when `None`).
    #[must_use]
    pub fn asking(year: Option<u16>) -> Self {
        Self {
            asked: year,
            ..Self::default()
        }
    }

    /// The month whose episodes the UI lists, once resolved.
    #[must_use]
    pub fn selected(&self) -> Option<Month> {
        Some(Month::new(self.year?, self.month?))
    }

    /// Adds `page`, the next one, to the years and to the months of the
    /// asked year.
    pub fn add(&mut self, page: &PeriodPage) {
        for row in &page.rows {
            // Past `MAX_YEARS - 1` dated years the oldest are left out; the
            // undated one, listed last, keeps the last slot.
            let full = row.year != 0 && self.years.len() + 1 >= MAX_YEARS;
            match self.years.last_mut() {
                Some(last) if last.year == row.year => count(last, row),
                _ if full => {}
                _ => {
                    let _ = self.years.push(PeriodRow { month: 0, ..*row });
                }
            }
            let year = self.asked.or(self.years.first().map(|first| first.year));
            if Some(row.year) != year {
                continue;
            }
            match self.months.last_mut() {
                // A month cut between two pages.
                Some(last) if last.month == row.month => count(last, row),
                // Cannot fail: a year has at most 12 months, or the undated one.
                _ => {
                    let _ = self.months.push(*row);
                }
            }
        }
    }

    /// Once the pages are added (`complete` when all were), selects the
    /// asked year and `month` when listed. A level with a single entry
    /// selects it, so the UI can skip it, unless the listing is incomplete;
    /// an asked period that is not listed selects nothing.
    pub fn resolve(&mut self, month: Option<u8>, complete: bool) {
        self.complete = complete;
        let years = self.years.iter().map(|row| row.year);
        self.year = pick(self.asked, years, complete);
        self.month = None;
        if self.year.is_some() {
            let months = self.months.iter().map(|row| row.month);
            self.month = pick(month, months, complete);
        } else {
            self.months.clear();
        }
    }
}

/// `show`'s years with their counts, then the months of `year`, every page
/// at once; the board sends each page as its own request.
#[cfg(test)]
pub(crate) fn periods(
    catalogue: &mut Catalogue,
    show: SubscriptionId,
    year: Option<u16>,
    month: Option<u8>,
) -> Result<Periods, Error> {
    let mut all = Periods::asking(year);
    let mut before = None;
    loop {
        let page = period_page(catalogue, show, before)?;
        all.add(&page);
        before = page.resume;
        if before.is_none() {
            break;
        }
    }
    all.resolve(month, true);
    Ok(all)
}

/// `asked` when listed; else the only listed value when `complete`.
fn pick<T: PartialEq + Copy>(
    asked: Option<T>,
    mut listed: impl Iterator<Item = T>,
    complete: bool,
) -> Option<T> {
    let first = listed.next()?;
    let mut only = Some(first);
    let mut found = asked == Some(first);
    for value in listed {
        only = None;
        found |= asked == Some(value);
    }
    match asked {
        Some(asked) if found => Some(asked),
        Some(_) => None,
        None => only.filter(|_| complete),
    }
}

/// What the UI lists: the shows, the selected show's periods and the
/// selected month's episodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    /// In follow order, at most [`MAX_LISTED`].
    pub shows: AllocVec<ShowRow>,
    /// The selected show's years and months.
    pub periods: Periods,
    /// The selected month's newest [`MAX_LISTED`], newest first.
    pub episodes: AllocVec<EpisodeRow>,
    /// The selected show's episodes lined up for download
    /// (`Command::LinedUp`, t-474): the others not on the pod are remote.
    pub lined_up: Vec<EpisodeId, LINED_UP>,
}

/// `text` fit for the screen (t-282): control characters become one space,
/// bidi formatting and invisible characters are dropped (an override would
/// reverse the rest of the row), the ends are trimmed, and it is cut on a
/// char boundary to fit `N` bytes. Every title the UI shows goes through
/// it; the catalogue keeps the feed's text.
pub fn displayed<const N: usize>(text: &str) -> String<N> {
    let mut out = String::<N>::new();
    let mut space = false;
    for c in text.chars() {
        if invisible(c) {
            continue;
        }
        if c.is_control() || c.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if space && out.push(' ').is_err() {
            break;
        }
        space = false;
        if out.push(c).is_err() {
            break;
        }
    }
    // A space pushed before a char that did not fit.
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Unicode bidi formatting characters (marks, embeddings, overrides and
/// isolates), and the invisible ones the fonts would draw as tofu: zero
/// width space, word joiner, BOM, soft hyphen. ZWJ and ZWNJ stay (emoji
/// sequences, some scripts).
fn invisible(c: char) -> bool {
    matches!(
        c,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{200B}'
            | '\u{2060}'
            | '\u{FEFF}'
            | '\u{00AD}'
    )
}

/// `text` cut to `N` bytes on a char boundary.
pub fn truncated<const N: usize>(text: &str) -> String<N> {
    let mut end = text.len().min(N);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::new();
    // Cannot fail: `end` is within the capacity.
    let _ = out.push_str(&text[..end]);
    out
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
