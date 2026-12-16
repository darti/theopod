//! Forgetting an unfollowed show's episodes, one bounded step at a time
//! (ADR-0052).
//!
//! `Catalogue::unfollow` removes the show in one commit and marks it; each
//! [`purge_step`] then forgets up to `MAX_SCAN_RECORDS` of its identities
//! and `PURGE_EPISODES` of its episodes in one commit; an episode with audio
//! goes alone, its unlink in the same batch, like a reclaim step (ADR-0022). The marker survives a
//! reboot, so the owner repeats the step until [`PurgeStep::Done`].
use crate::{
    catalogue::{Catalogue, EpisodeId, Purge},
    media::{MediaError, MediaStore, end_batch},
};

/// What one [`purge_step`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PurgeStep {
    /// No unfollowed show is left to forget; nothing was committed.
    Done,
    /// One commit made: repeat the step.
    Pending,
    /// The next episode's audio is leased for playback, or it is being
    /// downloaded; nothing was committed. Repeat once that ends.
    Busy,
}

/// Forget the next part of the first unfollowed show, in at most one commit.
///
/// `downloading` is the episode of the download in flight, if any: like a
/// leased one, its temp file is in use, so reaching it is `Busy`.
pub async fn purge_step<M: MediaStore>(
    cat: &mut Catalogue,
    media: &mut M,
    downloading: Option<EpisodeId>,
) -> Result<PurgeStep, MediaError<M::Error>> {
    match cat
        .purge_plan(|id| media.active(id) || downloading == Some(id))
        .map_err(MediaError::Catalogue)?
    {
        Purge::Done => Ok(PurgeStep::Done),
        Purge::Busy => Ok(PurgeStep::Busy),
        Purge::Leftovers(subscription) => {
            cat.forget_leftovers(subscription)
                .map_err(MediaError::Catalogue)?;
            Ok(PurgeStep::Pending)
        }
        Purge::Forget {
            subscription,
            doomed,
            media: owner,
        } => {
            cat.begin_batch().map_err(MediaError::Catalogue)?;
            let result = async {
                if let Some(id) = owner {
                    media
                        .unlink_temp(cat, id)
                        .await
                        .map_err(MediaError::Media)?;
                    media
                        .unlink_audio(cat, id)
                        .await
                        .map_err(MediaError::Media)?;
                }
                cat.forget(subscription, &doomed)
                    .map_err(MediaError::Catalogue)
            }
            .await;
            end_batch::<M, _>(cat, result)?;
            Ok(PurgeStep::Pending)
        }
    }
}

#[cfg(test)]
#[path = "unfollow_guards_tests.rs"]
mod guards_tests;
#[cfg(test)]
#[path = "unfollow_tests.rs"]
mod tests;
