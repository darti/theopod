//! Erasing every episode's audio, one bounded step at a time (ADR-0053).
//!
//! `Catalogue::erase_all` records the ids to visit in one commit; each
//! [`erase_step`] then rewrites up to `ERASE_EPISODES` of them read and
//! without audio in one commit; an episode with audio goes alone, its unlink
//! in the same batch, like a reclaim step (ADR-0022). The cursor survives a
//! reboot, so the owner repeats the step until [`EraseStep::Done`].
use crate::{
    catalogue::{Catalogue, EpisodeId, Erase},
    media::{MediaError, MediaStore, end_batch, unlink_media},
};

/// What one [`erase_step`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EraseStep {
    /// No erase is in progress; nothing was committed.
    Done,
    /// One commit made, which may only have moved the cursor: repeat the
    /// step.
    Pending,
    /// The next episode's audio is leased for playback, or it is being
    /// downloaded; nothing was committed. Repeat once that ends.
    Busy,
}

/// Erase the next episodes, in at most one commit.
///
/// `downloading` is the episode of the download in flight, if any: like a
/// leased one, its temp file is in use, so reaching it is `Busy`. The
/// caller must pass it: the erase would otherwise unlink the temp file under
/// the session.
pub async fn erase_step<M: MediaStore>(
    cat: &mut Catalogue,
    media: &mut M,
    downloading: Option<EpisodeId>,
    scratch: &mut [u8],
) -> Result<EraseStep, MediaError<M::Error>> {
    match cat
        .erase_plan(|id| media.active(id) || downloading == Some(id))
        .map_err(MediaError::Catalogue)?
    {
        Erase::Done => Ok(EraseStep::Done),
        Erase::Busy => Ok(EraseStep::Busy),
        Erase::Step {
            episodes,
            media: owner,
            next,
        } => {
            cat.begin_batch().map_err(MediaError::Catalogue)?;
            let result = async {
                if let Some(id) = owner {
                    unlink_media(cat, media, id).await?;
                }
                cat.erase(&episodes, next, scratch)
                    .map_err(MediaError::Catalogue)
            }
            .await;
            end_batch::<M, _>(cat, result)?;
            Ok(EraseStep::Pending)
        }
    }
}

#[cfg(test)]
#[path = "erase_guards_tests.rs"]
mod guards_tests;
#[cfg(test)]
#[path = "erase_tests.rs"]
mod tests;
