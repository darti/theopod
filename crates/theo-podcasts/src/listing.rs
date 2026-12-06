//! Compact episode rows for the device UI (t-268).
//!
//! The UI lists episodes through [`crate::runtime::Command::Episodes`]: one
//! bounded catalogue scan page per request, each record copied into an
//! owned [`EpisodeRow`] so no view into the owner's scratch buffer escapes.
use crate::catalogue::{
    AudioState, Catalogue, Episode, EpisodeId, Error, MAX_SCAN_RECORDS, SubscriptionId,
};
use crate::{subscriptions::Subscription, sync::SHOW_TITLE_BYTES};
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

/// One scan page of rows, in import (id) order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpisodePage {
    pub rows: Vec<EpisodeRow, MAX_SCAN_RECORDS>,
    /// Ask again after this id while [`Self::has_more`] holds.
    pub resume_after: Option<EpisodeId>,
    pub has_more: bool,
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

/// The page of rows after `after` (from the first when `None`).
pub fn page(
    catalogue: &mut Catalogue,
    after: Option<EpisodeId>,
    scratch: &mut [u8],
) -> Result<EpisodePage, Error> {
    let mut rows = Vec::new();
    let scan = catalogue.scan(after, scratch, |episode| {
        // Cannot fail: a scan page holds at most `MAX_SCAN_RECORDS`.
        let _ = rows.push(EpisodeRow::new(&episode));
    })?;
    Ok(EpisodePage {
        rows,
        resume_after: scan.resume_after.or(after),
        has_more: scan.has_more,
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

/// What the UI lists: the shows, and the selected show's episodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    /// In follow order, at most [`MAX_LISTED`].
    pub shows: AllocVec<ShowRow>,
    /// The selected show's newest [`MAX_LISTED`], newest first.
    pub episodes: AllocVec<EpisodeRow>,
}

/// Builds a [`Library`] from every subscription, then every episode page.
#[derive(Debug, Default)]
pub struct LibraryBuilder {
    selected: Option<SubscriptionId>,
    library: Library,
}

impl LibraryBuilder {
    /// Keeps the episodes of `selected` only.
    pub fn new(selected: Option<SubscriptionId>) -> Self {
        Self {
            selected,
            library: Library::default(),
        }
    }

    /// Lists `subscription`, unless [`MAX_LISTED`] shows already are.
    pub fn show(&mut self, subscription: &Subscription) {
        if self.library.shows.len() < MAX_LISTED {
            self.library.shows.push(ShowRow {
                id: subscription.id,
                title: subscription.title.clone(),
                unplayed: 0,
            });
        }
    }

    /// Counts `row` for its show and keeps it when its show is selected.
    pub fn episode(&mut self, row: EpisodeRow) {
        if !row.read
            && let Some(show) = self
                .library
                .shows
                .iter_mut()
                .find(|s| s.id == row.subscription)
        {
            show.unplayed = show.unplayed.saturating_add(1);
        }
        if Some(row.subscription) != self.selected {
            return;
        }
        let episodes = &mut self.library.episodes;
        episodes.push(row);
        // Bounded: trims back to the newest whenever twice the limit piles up.
        if episodes.len() >= 2 * MAX_LISTED {
            newest_first(episodes);
        }
    }

    pub fn finish(mut self) -> Library {
        newest_first(&mut self.library.episodes);
        self.library
    }
}

/// Sorts newest first (publication date, then import order) and keeps
/// [`MAX_LISTED`].
fn newest_first(episodes: &mut AllocVec<EpisodeRow>) {
    episodes.sort_unstable_by_key(|e| core::cmp::Reverse((e.published, e.id.0)));
    episodes.truncate(MAX_LISTED);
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
