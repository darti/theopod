//! The episodes lined up for download, for the list's states (t-474).
use heapless::Vec;

use super::{Error, MAX_WANTED, MediaStore, Reply, Runtime, cat_error};
use crate::catalogue::{AUTO_DOWNLOADS, EpisodeId, EpisodeState, SubscriptionId, WindowEnd};

/// Most episodes `LinedUp` names: a window, the wanted ones, the kept one.
pub const LINED_UP: usize = AUTO_DOWNLOADS as usize + MAX_WANTED + 1;
/// Most bounded index walks one `LinedUp` makes: a window behind more read
/// episodes than that is listed short (its rows read as off the pod).
pub const MAX_WINDOW_WALKS: usize = 4;

/// One episode's state, and whether the download loop will take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading {
    pub state: EpisodeState,
    /// Named by `LinedUp` for its show: in the window, wanted or kept.
    pub lined_up: bool,
}

impl<M: MediaStore> Runtime<M> {
    /// `Command::LinedUp`: `show`'s window, then the wanted and kept ones.
    pub(super) fn lined_up(&mut self, show: SubscriptionId) -> Result<Reply, Error> {
        self.line_up(show).map(Reply::LinedUp)
    }

    /// `Command::EpisodeState`: a wanted or kept episode is lined up at
    /// once; another one only if its show's window holds it.
    pub(super) fn heading(&mut self, id: EpisodeId, scratch: &mut [u8]) -> Result<Reply, Error> {
        let Some(episode) = self.catalogue.get(id, scratch).map_err(cat_error)? else {
            return Ok(Reply::EpisodeState(None));
        };
        let (state, show) = (episode.state, episode.subscription);
        let lined_up = self.wanted.iter().any(|&w| w == id)
            || self.resume.kept() == Some(id)
            || self.line_up(show)?.contains(&id);
        Ok(Reply::EpisodeState(Some(Heading { state, lined_up })))
    }

    fn line_up(&mut self, show: SubscriptionId) -> Result<Vec<EpisodeId, LINED_UP>, Error> {
        let mut ids: Vec<EpisodeId, LINED_UP> = Vec::new();
        let mut below = None;
        for _ in 0..MAX_WINDOW_WALKS {
            let found = u8::try_from(ids.len()).map_err(|_| Error::Invalid)?;
            let left = AUTO_DOWNLOADS.saturating_sub(found);
            if left == 0 {
                break;
            }
            let end = self
                .catalogue
                .unread_below(show, below, left, |key| {
                    // Room by construction: window, wanted and kept.
                    let _ = ids.push(key.id);
                })
                .map_err(cat_error)?;
            match end {
                WindowEnd::Bounded(last) => below = Some(last),
                WindowEnd::Full | WindowEnd::Exhausted => break,
            }
        }
        for id in self.wanted.iter().copied().chain(self.resume.kept()) {
            if !ids.contains(&id) {
                let _ = ids.push(id);
            }
        }
        Ok(ids)
    }
}
