//! Compact show and episode rows for the device UI (t-268, t-289).
//!
//! The UI lists shows through [`crate::runtime::Command::Shows`] and a
//! show's episodes through [`crate::runtime::Command::ShowEpisodes`]: one
//! bounded page per request, read from the show index (ADR-0041), each
//! record copied into an owned row so no view into the owner's scratch
//! buffer escapes.
use crate::catalogue::{
    AudioState, Catalogue, Episode, EpisodeId, Error, MAX_SCAN_RECORDS, ShowCursor, SubscriptionId,
};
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
            title: truncated(episode.metadata.title),
            duration_seconds: episode.metadata.duration_seconds,
            published: episode.metadata.published,
            read: episode.state.read,
            audio: episode.state.audio,
        }
    }
}

/// The page of `show`'s rows older than `before` (from the newest when
/// `None`), from the show index (ADR-0041).
pub fn episodes(
    catalogue: &mut Catalogue,
    show: SubscriptionId,
    before: Option<ShowCursor>,
    scratch: &mut [u8],
) -> Result<EpisodePage, Error> {
    let mut rows = Vec::new();
    let scan = catalogue.show_episodes(show, before, scratch, |episode| {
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
            title: subscription.title,
            unplayed: u32::try_from(unplayed).unwrap_or(u32::MAX),
        });
    })?;
    Ok(ShowPage { rows, has_more })
}

/// What the UI lists: the shows, and the selected show's episodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    /// In follow order, at most [`MAX_LISTED`].
    pub shows: AllocVec<ShowRow>,
    /// The selected show's newest [`MAX_LISTED`], newest first.
    pub episodes: AllocVec<EpisodeRow>,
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
