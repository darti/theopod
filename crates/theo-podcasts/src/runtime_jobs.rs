//! `NextJob`: the next episode to download, one show per reply (t-463).
use super::*;

/// Where a download pass resumes: a show and the last of its unread index
/// keys counted, `taken` of at most [`AUTO_DOWNLOADS`] (t-463).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobCursor {
    pub show: SubscriptionId,
    pub below: Option<ShowKey>,
    pub taken: u8,
}

/// The next queued episode among each show's [`AUTO_DOWNLOADS`] newest
/// unread ones, after `after`, as a `Reply::Job` (t-463). One show per
/// reply: at most [`MAX_VISITED`](crate::catalogue) index keys and
/// [`AUTO_DOWNLOADS`] records read. A reply without a job and not `done`
/// carries the cursor to resume from. Before the show index is complete
/// nothing is offered.
/// Not inlined: its 2 KiB job stays out of the `NextJob` frame, which is
/// live under `recover_one`'s commit chain on the SD worker's stack (t-265).
#[inline(never)]
pub(super) fn next_job(
    catalogue: &mut Catalogue,
    after: Option<JobCursor>,
    scratch: &mut [u8],
) -> Result<Reply, Error> {
    let done = Reply::Job {
        job: None,
        after: None,
        done: true,
    };
    if !catalogue.shows_indexed() {
        return Ok(done);
    }
    let cursor = match after {
        Some(cursor) if following(catalogue, cursor.show)? => cursor,
        Some(cursor) => match next_show(catalogue, Some(cursor.show))? {
            Some(cursor) => cursor,
            None => return Ok(done),
        },
        None => match next_show(catalogue, None)? {
            Some(cursor) => cursor,
            None => return Ok(done),
        },
    };
    let mut keys: Vec<ShowKey, { AUTO_DOWNLOADS as usize }> = Vec::new();
    let end = catalogue
        .unread_below(
            cursor.show,
            cursor.below,
            AUTO_DOWNLOADS.saturating_sub(cursor.taken),
            |key| {
                let _ = keys.push(key);
            },
        )
        .map_err(cat_error)?;
    let mut taken = cursor.taken;
    for key in keys {
        taken = taken.saturating_add(1);
        let Some(episode) = catalogue.get(key.id, scratch).map_err(cat_error)? else {
            continue;
        };
        if !episode.state.read
            && episode.state.audio == AudioState::Queued
            && let Ok(job) = DownloadJob::from_episode(episode)
        {
            return Ok(Reply::Job {
                job: Some(job),
                after: Some(JobCursor {
                    show: cursor.show,
                    below: Some(key),
                    taken,
                }),
                done: false,
            });
        }
    }
    let after = match end {
        WindowEnd::Bounded(last) => Some(JobCursor {
            show: cursor.show,
            below: Some(last),
            taken,
        }),
        WindowEnd::Full | WindowEnd::Exhausted => next_show(catalogue, Some(cursor.show))?,
    };
    Ok(Reply::Job {
        job: None,
        done: after.is_none(),
        after,
    })
}

/// Whether `show` is still followed.
fn following(catalogue: &mut Catalogue, show: SubscriptionId) -> Result<bool, Error> {
    let Some(before) = show.0.checked_sub(1) else {
        return Ok(false);
    };
    let next = catalogue
        .next_subscription(Some(SubscriptionId(before)))
        .map_err(cat_error)?;
    Ok(next.is_some_and(|s| s.id == show))
}

/// The start of the first show followed after `show`.
fn next_show(
    catalogue: &mut Catalogue,
    show: Option<SubscriptionId>,
) -> Result<Option<JobCursor>, Error> {
    Ok(catalogue
        .next_subscription(show)
        .map_err(cat_error)?
        .map(|s| JobCursor {
            show: s.id,
            below: None,
            taken: 0,
        }))
}
