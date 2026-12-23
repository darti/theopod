//! Bounded domain protocol, executed only by the unique filesystem/database owner.
use crate::{
    catalogue::{self, *},
    cover::{COVER_CHUNK, COVER_URL_BYTES},
    download::*,
    erase::{EraseStep, erase_step},
    listing::{EpisodePage, PeriodPage, ShowPage},
    media::*,
    network_policy::{ContentRange, range_validator},
    reclaim::Reclaim,
    recovery::Recovery,
    resume::Resume,
    subscriptions::Subscription,
    sync::*,
    unfollow::{PurgeStep, purge_step},
};
use allocator_api2::alloc::Allocator;
use heapless::{String, Vec};
use theo_storage::future::apart;
/// The one sync session, kept in place in the runtime (PSRAM): starting or
/// ending a sync never moves its 28 KB through core1's stack (t-133).
struct SyncSlot {
    session: SyncSession,
    active: bool,
}
impl SyncSlot {
    fn get(&self) -> Option<&SyncSession> {
        self.active.then_some(&self.session)
    }
    fn get_mut(&mut self) -> Option<&mut SyncSession> {
        self.active.then_some(&mut self.session)
    }
    fn is_some(&self) -> bool {
        self.active
    }
}
/// Why a runtime request failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The request was refused; the runtime stays enabled.
    Invalid,
    /// A storage failure disabled the runtime until it is reopened.
    Storage(Fault),
}
/// What disabled the runtime, for the log (t-246).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// A catalogue (redb) read or commit failed.
    Catalogue(catalogue::Error),
    /// The media store failed.
    Media(MediaFault),
    /// An earlier storage failure already disabled the runtime.
    Disabled,
}
pub struct Runtime<M: MediaStore> {
    catalogue: Catalogue,
    pub media: M,
    recovery: Recovery,
    /// The eviction in progress, carried across `DownloadStart`/`DownloadChunk`
    /// requests (each makes at most one commit, ADR-0022).
    reclaim: Reclaim,
    sync: SyncSlot,
    download: Option<DownloadSession>,
    /// The partial kept for a same-boot resume (t-156), in place.
    resume: Resume,
    /// The episodes the listener asked for, oldest tap first: each offered
    /// once, by `NextJob` after the kept partial (t-463).
    wanted: heapless::Deque<EpisodeId, MAX_WANTED>,
    /// The leased episode and its published length (`PlayStart`).
    playing: Option<(EpisodeId, u64)>,
    /// Allocator of `Reply::Audio` chunks; `ReadAudio` is refused without it.
    chunks: Option<ChunkAllocator>,
    enabled: bool,
}
impl<M: MediaStore> Runtime<M> {
    /// `Command::Want`: queue `id` if needed and offer it next.
    async fn want(&mut self, id: EpisodeId, scratch: &mut [u8]) -> Result<Reply, Error> {
        let Some(episode) = self.catalogue.get(id, scratch).map_err(cat_error)? else {
            return Ok(Reply::Rejected);
        };
        let (state, show) = (episode.state, episode.subscription);
        if state.read
            || self.catalogue.show_removed(show).map_err(cat_error)?
            || self.catalogue.erasing(id).map_err(cat_error)?
        {
            return Ok(Reply::Rejected);
        }
        match state.audio {
            AudioState::Missing => {
                self.catalogue
                    .transition_audio(id, AudioState::Queued, scratch)
                    .map_err(cat_error)?;
            }
            AudioState::Queued => {}
            AudioState::Downloading => return Ok(Reply::Done),
            AudioState::Available | AudioState::Deleting | AudioState::Reclaimed => {
                return Ok(Reply::Rejected);
            }
        }
        // A kept partial is offered first anyway, with its range; a repeated
        // tap keeps its place; a full queue forgets its oldest tap.
        if self.resume.kept() != Some(id) && !self.wanted.iter().any(|&w| w == id) {
            if self.wanted.is_full() {
                self.wanted.pop_front();
            }
            let _ = self.wanted.push_back(id);
        }
        Ok(Reply::Done)
    }
    /// Drops `id` from the wanted episodes.
    fn forget_wanted(&mut self, id: EpisodeId) {
        let kept = self.wanted.len();
        for _ in 0..kept {
            if let Some(w) = self.wanted.pop_front()
                && w != id
            {
                let _ = self.wanted.push_back(w);
            }
        }
    }

    pub fn new(catalogue: Catalogue, media: M) -> Self {
        Self {
            catalogue,
            media,
            recovery: Recovery::new(),
            reclaim: Reclaim::new(),
            sync: SyncSlot {
                session: SyncSession::idle(),
                active: false,
            },
            download: None,
            resume: Resume::new(),
            wanted: heapless::Deque::new(),
            playing: None,
            chunks: None,
            enabled: true,
        }
    }
    /// [`Self::new`] built directly in a fresh allocation from `allocator`:
    /// the runtime (tens of KB) never exists as a by-value temporary, so it
    /// cannot overflow core1's stack whatever the optimiser does (t-205).
    pub fn new_in<A: allocator_api2::alloc::Allocator>(
        catalogue: Catalogue,
        media: M,
        allocator: A,
    ) -> Result<allocator_api2::boxed::Box<Self, A>, allocator_api2::alloc::AllocError> {
        use core::ptr::addr_of_mut;
        let mut memory = allocator_api2::boxed::Box::<Self, A>::try_new_uninit_in(allocator)?;
        let this = memory.as_mut_ptr();
        // SAFETY: `this` is valid, aligned and writable; each field is
        // written exactly once (the moved-in `catalogue` and `media` are
        // small handles) before `assume_init`. The sync session is built
        // in place by `SyncSession::init_idle`.
        unsafe {
            addr_of_mut!((*this).catalogue).write(catalogue);
            addr_of_mut!((*this).media).write(media);
            addr_of_mut!((*this).recovery).write(Recovery::new());
            addr_of_mut!((*this).reclaim).write(Reclaim::new());
            let sync = addr_of_mut!((*this).sync);
            SyncSession::init_idle(&mut *addr_of_mut!((*sync).session).cast());
            addr_of_mut!((*sync).active).write(false);
            addr_of_mut!((*this).download).write(None);
            addr_of_mut!((*this).resume).write(Resume::new());
            addr_of_mut!((*this).wanted).write(heapless::Deque::new());
            addr_of_mut!((*this).playing).write(None);
            addr_of_mut!((*this).chunks).write(None);
            addr_of_mut!((*this).enabled).write(true);
            Ok(memory.assume_init())
        }
    }
    /// Set where `Reply::Audio` chunks are allocated (PSRAM on the board).
    /// Without it `ReadAudio` is rejected.
    pub fn set_chunk_allocator(&mut self, allocator: ChunkAllocator) {
        self.chunks = Some(allocator);
    }
    pub async fn handle(&mut self, command: Command, scratch: &mut [u8]) -> Result<Reply, Error> {
        if !self.enabled {
            return Err(Error::Storage(Fault::Disabled));
        }
        // Cancellation cannot leave this domain owner reusable. The board also
        // drops its one shared-sector session guard on cancelled requests.
        self.enabled = false;
        // Borrowed: the command stays in this future's state (PSRAM), never
        // copied through core1's stack into an arm (t-133).
        let result = self.execute(&command, scratch).await;
        self.enabled = !matches!(result, Err(Error::Storage(_)));
        result
    }
    async fn execute(&mut self, command: &Command, scratch: &mut [u8]) -> Result<Reply, Error> {
        // Each arm is polled in a frame of its own (`apart`): inlined together,
        // their temporaries shared one 53 KB frame and overflowed core1 (t-133).
        match command {
            Command::Recover => {
                apart(async move {
                    Ok(Reply::Recovered(
                        self.recovery
                            .step(&mut self.catalogue, &mut self.media, scratch)
                            .await
                            .map_err(media_error::<M>)?,
                    ))
                })
                .await
            }
            Command::Follow(url) => {
                apart(async move {
                    Ok(Reply::Followed(
                        self.catalogue.follow(url).map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::MarkRead(id) => {
                apart(async move {
                    self.catalogue.mark_read(*id, scratch).map_err(cat_error)?;
                    self.forget_wanted(*id);
                    Ok(Reply::Done)
                })
                .await
            }
            Command::Subscription(after) => {
                apart(async move {
                    Ok(Reply::Subscription(
                        self.catalogue
                            .next_subscription(*after)
                            .map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::SyncStart(id, url, depth) => {
                apart(async move {
                    if self.download.is_some() || self.sync.is_some() {
                        return Err(Error::Invalid);
                    }
                    let prior = self
                        .catalogue
                        .sync_checkpoint(*id, scratch)
                        .map_err(cat_error)?;
                    self.sync
                        .session
                        .restart(*id, url, prior, *depth)
                        .map_err(|_| Error::Invalid)?;
                    self.sync.active = true;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::SyncConditionals => {
                apart(async move {
                    let validators = self.sync.get().ok_or(Error::Invalid)?.conditional();
                    Ok(Reply::Conditionals {
                        etag: validators
                            .etag
                            .unwrap_or("")
                            .try_into()
                            .map_err(|_| Error::Invalid)?,
                        modified: validators
                            .last_modified
                            .unwrap_or("")
                            .try_into()
                            .map_err(|_| Error::Invalid)?,
                    })
                })
                .await
            }
            Command::SyncHeaders {
                status,
                etag,
                modified,
            } => {
                apart(async move {
                    self.sync
                        .get_mut()
                        .ok_or(Error::Invalid)?
                        .response(
                            *status,
                            Validators {
                                etag: (!etag.is_empty()).then_some(etag.as_str()),
                                last_modified: (!modified.is_empty()).then_some(modified.as_str()),
                            },
                        )
                        .map_err(sync_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::SyncChunk(bytes) => {
                apart(async move {
                    Ok(Reply::Consumed(
                        self.sync
                            .get_mut()
                            .ok_or(Error::Invalid)?
                            .push(&mut self.catalogue, bytes, scratch)
                            .map_err(sync_error)?,
                    ))
                })
                .await
            }
            Command::SyncEnd => {
                apart(async move {
                    let sync = self.sync.get_mut().ok_or(Error::Invalid)?;
                    // A full walk sweeps tombstones before its checkpoint
                    // commit, one bounded step per request (ADR-0022,
                    // ADR-0031); `Pending` asks for the next step.
                    let reply = if sync.sweeping() {
                        sync.sweep(&mut self.catalogue)
                            .map(|_| Reply::Pending)
                            .map_err(sync_error)
                    } else if sync.ready() {
                        sync.complete(&mut self.catalogue, scratch)
                            .map(Reply::Synced)
                            .map_err(sync_error)
                    } else {
                        match sync.end_page() {
                            Ok(true) => String::try_from(sync.url())
                                .map(Reply::Url)
                                .map_err(|_| Error::Invalid),
                            Ok(false) if sync.begin_sweep() => Ok(Reply::Pending),
                            Ok(false) => sync
                                .complete(&mut self.catalogue, scratch)
                                .map(Reply::Synced)
                                .map_err(sync_error),
                            Err(error) => Err(sync_error(error)),
                        }
                    };
                    // Only a next page or a sweep step keeps the session.
                    if !matches!(reply, Ok(Reply::Url(_) | Reply::Pending)) {
                        self.sync.active = false;
                    }
                    reply
                })
                .await
            }
            Command::NextJob(after) => {
                apart(async move {
                    // A kept partial comes first, wherever the cursor is.
                    if let Some(job) = self
                        .resume
                        .offer(&mut self.catalogue, &mut self.media, scratch)
                        .await
                        .map_err(media_error::<M>)?
                    {
                        self.forget_wanted(job.id);
                        return Ok(Reply::Job {
                            job: Some(job),
                            after: *after,
                            done: false,
                        });
                    }
                    // Then the wanted ones, each once, the cursor kept as is.
                    while let Some(id) = self.wanted.pop_front() {
                        if let Some(episode) = self.catalogue.get(id, scratch).map_err(cat_error)?
                            && !episode.state.read
                            && episode.state.audio == AudioState::Queued
                            && let Ok(job) = DownloadJob::from_episode(episode)
                        {
                            return Ok(Reply::Job {
                                job: Some(job),
                                after: *after,
                                done: false,
                            });
                        }
                    }
                    next_job(&mut self.catalogue, *after, scratch)
                })
                .await
            }
            Command::Want(id) => apart(self.want(*id, scratch)).await,
            Command::LinedUp(show) => apart(async move { self.lined_up(*show) }).await,
            Command::EpisodeState(id) => apart(async move { self.heading(*id, scratch) }).await,
            Command::DownloadStart(job) => {
                apart(async move {
                    if self.download.is_some() || self.sync.is_some() {
                        return Err(Error::Invalid);
                    }
                    Ok(
                        match DownloadSession::start(
                            &mut self.catalogue,
                            &mut self.media,
                            &mut self.reclaim,
                            &mut self.resume,
                            job,
                            scratch,
                        )
                        .await
                        .map_err(media_error::<M>)?
                        {
                            Start::Ready(session) => {
                                self.download = Some(session);
                                Reply::Ready
                            }
                            Start::Pending => Reply::Pending,
                            Start::WaitingForSpace => {
                                Reply::Downloaded(DownloadOutcome::WaitingForSpace)
                            }
                            Start::Skip => Reply::Downloaded(DownloadOutcome::RetryLater),
                        },
                    )
                })
                .await
            }
            Command::DownloadRange => {
                apart(async move {
                    let from = self.download.as_ref().ok_or(Error::Invalid)?.from();
                    let validator = match self.resume.validator() {
                        Some(validator) if from > 0 => validator,
                        _ => "",
                    };
                    Ok(Reply::Range {
                        from,
                        validator: validator.try_into().map_err(|_| Error::Invalid)?,
                    })
                })
                .await
            }
            Command::DownloadHeaders {
                status,
                length,
                range,
                etag,
                modified,
            } => {
                apart(async move {
                    self.download
                        .as_mut()
                        .ok_or(Error::Invalid)?
                        .response(
                            *status,
                            *length,
                            *range,
                            range_validator(etag, modified),
                            &mut self.resume,
                        )
                        .map_err(|_| Error::Invalid)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::DownloadChunk(_) if self.download.as_ref().is_some_and(|d| d.restarting()) => {
                // Its own frame, not push's: the store's reset is deep.
                apart(async move {
                    self.download
                        .as_mut()
                        .ok_or(Error::Invalid)?
                        .restart(&mut self.catalogue, &mut self.media)
                        .await
                        .map_err(media_error::<M>)?;
                    Ok(Reply::Pending)
                })
                .await
            }
            Command::DownloadChunk(bytes) => {
                apart(async move {
                    Ok(
                        match self
                            .download
                            .as_mut()
                            .ok_or(Error::Invalid)?
                            .push(
                                &mut self.catalogue,
                                &mut self.media,
                                &mut self.reclaim,
                                bytes.as_slice(),
                                scratch,
                            )
                            .await
                            .map_err(media_error::<M>)?
                        {
                            ChunkOutcome::Written => Reply::Done,
                            ChunkOutcome::Pending => Reply::Pending,
                            ChunkOutcome::WaitingForSpace => {
                                Reply::Downloaded(DownloadOutcome::WaitingForSpace)
                            }
                        },
                    )
                })
                .await
            }
            Command::DownloadEnd(complete) => {
                apart(async move {
                    Ok(Reply::Downloaded(
                        self.download
                            .take()
                            .ok_or(Error::Invalid)?
                            .finish(&mut self.catalogue, &mut self.media, *complete, scratch)
                            .await
                            .map_err(media_error::<M>)?,
                    ))
                })
                .await
            }
            Command::Abort => {
                apart(async move {
                    self.sync.active = false;
                    if let Some(download) = self.download.take() {
                        download
                            .abort(
                                &mut self.catalogue,
                                &mut self.media,
                                &mut self.resume,
                                scratch,
                            )
                            .await
                            .map_err(media_error::<M>)?;
                    }
                    Ok(Reply::Done)
                })
                .await
            }
            Command::PlayStart(id) => apart(self.play_start(*id, scratch)).await,
            Command::Unfollow(show) => {
                apart(async move {
                    self.catalogue.unfollow(*show).map_err(cat_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::PurgeStep => {
                apart(async move {
                    let downloading = self.download.as_ref().map(DownloadSession::episode);
                    let step = purge_step(&mut self.catalogue, &mut self.media, downloading)
                        .await
                        .map_err(media_error::<M>)?;
                    Ok(match step {
                        PurgeStep::Done => Reply::Done,
                        PurgeStep::Pending => Reply::Pending,
                        PurgeStep::Busy => Reply::Busy,
                    })
                })
                .await
            }
            Command::EraseAll => {
                apart(async move {
                    self.catalogue.erase_all().map_err(cat_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::EraseStep => {
                apart(async move {
                    // The download in flight must be passed, or the step
                    // would unlink its temp file under the session.
                    let downloading = self.download.as_ref().map(DownloadSession::episode);
                    let step =
                        erase_step(&mut self.catalogue, &mut self.media, downloading, scratch)
                            .await
                            .map_err(media_error::<M>)?;
                    Ok(match step {
                        EraseStep::Done => Reply::Done,
                        EraseStep::Pending => Reply::Pending,
                        EraseStep::Busy => Reply::Busy,
                    })
                })
                .await
            }
            Command::IndexShows => {
                apart(async move {
                    let done = self.catalogue.index_shows(scratch).map_err(cat_error)?;
                    Ok(if done { Reply::Done } else { Reply::Pending })
                })
                .await
            }
            Command::Shows(after) => {
                apart(async move {
                    Ok(Reply::Shows(
                        crate::listing::shows(&mut self.catalogue, *after).map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::Periods { show, before } => {
                apart(async move {
                    Ok(Reply::Periods(
                        crate::listing::period_page(&mut self.catalogue, *show, *before)
                            .map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::ShowEpisodes {
                show,
                period,
                before,
            } => {
                apart(async move {
                    Ok(Reply::ShowEpisodes(
                        crate::listing::episodes(
                            &mut self.catalogue,
                            *show,
                            *period,
                            *before,
                            scratch,
                        )
                        .map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::NextCover(after) => {
                apart(async move {
                    Ok(Reply::Cover(
                        self.catalogue
                            .next_cover_job(*after, scratch)
                            .map_err(cat_error)?,
                    ))
                })
                .await
            }
            Command::CoverStart(show) => {
                apart(async move {
                    self.catalogue.begin_cover(*show).map_err(cat_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::CoverChunk { show, index, bytes } => {
                apart(async move {
                    self.catalogue
                        .put_cover_chunk(*show, *index, bytes)
                        .map_err(cat_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::CoverEnd { show, url } => {
                apart(async move {
                    self.catalogue.finish_cover(*show, url).map_err(cat_error)?;
                    Ok(Reply::Done)
                })
                .await
            }
            Command::ReadCover { show, index } => {
                apart(async move {
                    let allocator = self.chunks.ok_or(Error::Invalid)?;
                    let mut chunk = AudioChunk::new_in(allocator);
                    chunk
                        .try_reserve_exact(COVER_CHUNK)
                        .map_err(|_| Error::Invalid)?;
                    chunk.resize(COVER_CHUNK, 0);
                    let read = self
                        .catalogue
                        .cover_chunk(*show, *index, &mut chunk)
                        .map_err(cat_error)?;
                    Ok(Reply::CoverChunk(read.map(|len| {
                        chunk.truncate(len);
                        chunk
                    })))
                })
                .await
            }
            Command::ReadAudio { id, offset, max } => {
                apart(self.read_audio(*id, *offset, *max)).await
            }
            Command::PlayStop {
                id,
                position,
                finished,
            } => {
                apart(async move {
                    // Regression (t-199): a failed save returned before this
                    // release, so the episode stayed leased until reboot.
                    if self.playing.is_some_and(|(leased, _)| leased == *id) {
                        self.playing = None;
                        self.media.lease(None);
                    }
                    self.catalogue
                        .save_playback_position(*id, *position, scratch)
                        .map_err(cat_error)?;
                    // Two commits: a failed mark (or a crash between) leaves
                    // it rewound but unread, as before ADR-0055.
                    if *finished {
                        self.catalogue.mark_read(*id, scratch).map_err(cat_error)?;
                    }
                    Ok(Reply::Done)
                })
                .await
            }
        }
    }
    async fn play_start(
        &mut self,
        id: Option<EpisodeId>,
        scratch: &mut [u8],
    ) -> Result<Reply, Error> {
        let id = match id {
            Some(id) => id,
            None => {
                let mut first = None;
                self.catalogue
                    .scan(None, scratch, |episode| {
                        if first.is_none() && episode.state.audio == AudioState::Available {
                            first = Some(episode.id);
                        }
                    })
                    .map_err(cat_error)?;
                match first {
                    Some(id) => id,
                    None => return Ok(Reply::NothingToPlay),
                }
            }
        };
        let Some(show) = self
            .catalogue
            .get(id, scratch)
            .map_err(cat_error)?
            .filter(|e| e.state.audio == AudioState::Available)
            .map(|e| e.subscription)
        else {
            return Err(Error::Invalid);
        };
        let published = self.catalogue.completed_audio_len(id).map_err(cat_error)?;
        let stored = self
            .media
            .audio_len(&mut self.catalogue, id)
            .await
            .map_err(|e| media_error::<M>(MediaError::Media(e)))?;
        let len = match (published, stored) {
            (Some(a), Some(b)) if a == b => a,
            _ => return Err(Error::Invalid),
        };
        let position = self.catalogue.playback_position(id).map_err(cat_error)?;
        self.media.lease(Some(id));
        self.playing = Some((id, len));
        Ok(Reply::Playing {
            id,
            show,
            len,
            position,
        })
    }
    async fn read_audio(&mut self, id: EpisodeId, offset: u64, max: u32) -> Result<Reply, Error> {
        let (leased, len) = self.playing.ok_or(Error::Invalid)?;
        let allocator = self.chunks.ok_or(Error::Invalid)?;
        if leased != id || !self.media.active(id) {
            return Err(Error::Invalid);
        }
        let want = usize::try_from(len.saturating_sub(offset))
            .unwrap_or(usize::MAX)
            .min(AUDIO_CHUNK)
            .min(max as usize);
        let mut chunk = AudioChunk::new_in(allocator);
        chunk.try_reserve_exact(want).map_err(|_| Error::Invalid)?;
        chunk.resize(want, 0);
        let read = self
            .media
            .read_audio(&mut self.catalogue, id, offset, &mut chunk)
            .await
            .map_err(|e| media_error::<M>(MediaError::Media(e)))?;
        chunk.truncate(read);
        Ok(Reply::Audio(chunk))
    }
}
fn cat_error(error: catalogue::Error) -> Error {
    match error {
        catalogue::Error::FieldTooLong
        | catalogue::Error::InvalidMetadata
        | catalogue::Error::BufferTooSmall
        | catalogue::Error::NotFound
        | catalogue::Error::InvalidState => Error::Invalid,
        _ => Error::Storage(Fault::Catalogue(error)),
    }
}
fn sync_error(error: SyncError) -> Error {
    match error {
        SyncError::Catalogue(e) => cat_error(e),
        _ => Error::Invalid,
    }
}
/// A non-fatal store error left the store enabled: reject the request only.
fn media_error<M: MediaStore>(error: MediaError<M::Error>) -> Error {
    match error {
        MediaError::Catalogue(e) => cat_error(e),
        MediaError::Media(e) if M::is_fatal(&e) => Error::Storage(Fault::Media(M::fault(&e))),
        _ => Error::Invalid,
    }
}
#[path = "runtime_command.rs"]
mod command;
pub use command::*;
#[path = "runtime_jobs.rs"]
mod jobs;
pub use jobs::JobCursor;
use jobs::next_job;
#[path = "runtime_lined_up.rs"]
mod lined_up;
pub use lined_up::{Heading, LINED_UP, MAX_WINDOW_WALKS};
#[cfg(test)]
#[path = "runtime_covers_tests.rs"]
mod covers_tests;
#[cfg(test)]
#[path = "runtime_erase_tests.rs"]
mod erase_tests;
#[cfg(test)]
#[path = "runtime_fault_tests.rs"]
mod fault_tests;
#[cfg(test)]
#[path = "runtime_jobs_tests.rs"]
mod jobs_tests;
#[cfg(test)]
#[path = "runtime_lined_up_tests.rs"]
mod lined_up_tests;
#[cfg(test)]
#[path = "runtime_played_tests.rs"]
mod played_tests;
#[cfg(test)]
#[path = "runtime_shows_tests.rs"]
mod shows_tests;
#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "runtime_unfollow_tests.rs"]
mod unfollow_tests;
#[cfg(test)]
#[path = "runtime_want_tests.rs"]
mod want_tests;
