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
/// Most feed bytes one `SyncChunk` carries; the owner may consume fewer.
pub const FEED_CHUNK: usize = 4096;
/// Taps remembered for `NextJob` (t-463); a ninth forgets the oldest.
pub const MAX_WANTED: usize = 8;
/// Feed bytes, inline: the owner consumes them in parts (`Reply::Consumed`).
pub type FeedChunk = Vec<u8, FEED_CHUNK>;
/// Allocator owning an [`AudioChunk`]; PSRAM on the board.
pub type ChunkAllocator = &'static (dyn Allocator + Sync);
/// Audio bytes for one `DownloadChunk`, at most [`AUDIO_CHUNK`].
///
/// Owned out of line: a record-sized inline array would make every
/// `Command` 16 KiB, built on the owner's 48 KiB stack (t-162).
pub type AudioChunk = allocator_api2::vec::Vec<u8, ChunkAllocator>;
/// Copies `bytes` into a new [`AudioChunk`], or `None` if too long or out of memory.
pub fn audio_chunk(bytes: &[u8], allocator: ChunkAllocator) -> Option<AudioChunk> {
    if bytes.len() > AUDIO_CHUNK {
        return None;
    }
    let mut chunk = allocator_api2::vec::Vec::new_in(allocator);
    chunk.try_reserve_exact(bytes.len()).ok()?;
    chunk.extend_from_slice(bytes);
    Some(chunk)
}
#[expect(
    clippy::large_enum_variant,
    reason = "every request is boxed in PSRAM; `SyncChunk` stays inline (t-162)"
)]
#[derive(strum::IntoStaticStr)]
pub enum Command {
    Recover,
    Follow(String<256>),
    MarkRead(EpisodeId),
    Subscription(Option<SubscriptionId>),
    SyncStart(SubscriptionId, String<256>),
    SyncConditionals,
    SyncHeaders {
        status: u16,
        etag: String<512>,
        modified: String<128>,
    },
    SyncChunk(FeedChunk),
    SyncEnd,
    NextJob(Option<JobCursor>),
    /// Download this unread episode next, after the one in flight (t-463):
    /// `Done` (queued and wanted, or already downloading) or `Rejected`
    /// (unknown, read, downloaded, or of an unfollowed or erasing show),
    /// which changes nothing.
    Want(EpisodeId),
    /// The episodes the download loop takes without a tap: the show's
    /// window (its [`AUTO_DOWNLOADS`] newest unread), the wanted episodes
    /// of every show and the kept partial: `LinedUp` (t-474). Bounded: at
    /// most [`MAX_WINDOW_WALKS`] bounded index walks.
    LinedUp(SubscriptionId),
    /// One episode's state: `EpisodeState`, `None` when unknown (t-474).
    EpisodeState(EpisodeId),
    DownloadStart(DownloadJob),
    /// The `Range` start and `If-Range` validator of the started download.
    DownloadRange,
    DownloadHeaders {
        status: u16,
        length: Option<u64>,
        range: Option<ContentRange>,
        etag: String<512>,
        modified: String<128>,
    },
    DownloadChunk(AudioChunk),
    DownloadEnd(bool),
    Abort,
    /// Lease the published audio of the episode (`None`: the first
    /// `Available` one in id order within one bounded scan page) for
    /// playback, replacing any previous lease. Answers `Playing`,
    /// `NothingToPlay` (`None` and nothing found) or `Rejected` (an episode
    /// that is not downloaded and published).
    PlayStart(Option<EpisodeId>),
    /// Up to `min(max, AUDIO_CHUNK)` bytes of the leased episode at `offset`;
    /// `Audio`, empty at or after the end, `Rejected` unless `id` is leased.
    ReadAudio {
        id: EpisodeId,
        offset: u64,
        max: u32,
    },
    /// Save `position` (0 clears it) for `id` and release the lease if `id`
    /// holds it. `finished` (the end was heard) also marks it read
    /// (ADR-0055).
    PlayStop {
        id: EpisodeId,
        position: u64,
        finished: bool,
    },
    /// One bounded step filling the show index of a migrated catalogue:
    /// `Pending` (send again) or `Done` once complete, which reads nothing
    /// (ADR-0041).
    IndexShows,
    /// The shows followed after this one (from the first when `None`), with
    /// their unplayed counts, one page: `Shows` (t-289).
    Shows(Option<SubscriptionId>),
    /// The show's periods older than `before` (from the newest when
    /// `None`) with their counts, one page: `Periods` (t-286, ADR-0042).
    Periods {
        show: SubscriptionId,
        before: Option<ShowCursor>,
    },
    /// The show's episode rows older than `before` (from the newest when
    /// `None`), only those of `period` when given, newest first, one page:
    /// `ShowEpisodes` (t-289, t-286).
    ShowEpisodes {
        show: SubscriptionId,
        period: Option<Month>,
        before: Option<ShowCursor>,
    },
    /// The first show after this one (from the first when `None`) whose
    /// cover is to be fetched: `Cover` (t-265).
    NextCover(Option<SubscriptionId>),
    /// Begin replacing the show's cover: the old one reads as absent until
    /// `CoverEnd`. `Done`.
    CoverStart(SubscriptionId),
    /// Store chunk `index` of the show's cover being written. `Done`;
    /// `Invalid` for an index past the last chunk.
    CoverChunk {
        show: SubscriptionId,
        index: u8,
        /// At most [`COVER_CHUNK`] bytes, out of line like `DownloadChunk`:
        /// inline they grew the network task's frames past their bound.
        bytes: AudioChunk,
    },
    /// Commit the show's cover, decoded from `url`: `Done`, `Invalid` unless
    /// every chunk is stored.
    CoverEnd {
        show: SubscriptionId,
        url: String<COVER_URL_BYTES>,
    },
    /// Chunk `index` of the show's stored cover: `CoverChunk`, `None` when
    /// it has no cover.
    ReadCover {
        show: SubscriptionId,
        index: u8,
    },
    /// Stop following the show, in one commit: `Done`, `Invalid` when it
    /// is not followed. Its episodes go through `PurgeStep` (ADR-0052).
    Unfollow(SubscriptionId),
    /// One bounded step forgetting an unfollowed show: `Pending` (send
    /// again), `Busy` (its next episode is playing or downloading: send
    /// again later) or `Done` once none is left (ADR-0052).
    PurgeStep,
    /// Erase every episode imported so far, in one commit recording the
    /// walk: `Done`. Its episodes go through `EraseStep` (ADR-0053).
    EraseAll,
    /// One bounded step deleting the audio and marking episodes read:
    /// `Pending` (send again), `Busy` (the next episode is playing or
    /// downloading: send again later) or `Done` once the walk ended
    /// (ADR-0053).
    EraseStep,
}
#[derive(strum::IntoStaticStr)]
pub enum Reply {
    Offline,
    Rejected,
    Done,
    Recovered(bool),
    Followed(SubscriptionId),
    Subscription(Option<Subscription>),
    Url(String<MAX_URL_BYTES>),
    Synced(Progress),
    Conditionals {
        etag: String<512>,
        modified: String<128>,
    },
    Job {
        job: Option<DownloadJob>,
        after: Option<JobCursor>,
        done: bool,
    },
    Ready,
    /// `DownloadRange`: ask from byte `from` with `If-Range: validator`;
    /// 0 asks for the whole body, unconditionally.
    Range {
        from: u64,
        validator: String<512>,
    },
    Downloaded(DownloadOutcome),
    /// `SyncChunk`: bytes consumed; send the rest again.
    Consumed(usize),
    /// `DownloadStart`, `DownloadChunk`, `SyncEnd`, `IndexShows`,
    /// `PurgeStep` or `EraseStep` made one bounded step (a commit, a reclaim
    /// scan, a tombstone sweep, show index, purge or erase step): send the
    /// same command again.
    Pending,
    /// `PlayStart`: the leased episode, its show, its length and saved
    /// position (0 when none).
    Playing {
        id: EpisodeId,
        show: SubscriptionId,
        len: u64,
        position: u64,
    },
    /// `PlayStart(None)`: no downloaded episode found.
    NothingToPlay,
    /// `ReadAudio`: the bytes read.
    Audio(AudioChunk),
    /// `Shows`: one page of shows.
    Shows(ShowPage),
    /// `Periods`: one page of a show's periods.
    Periods(PeriodPage),
    /// `ShowEpisodes`: one page of rows.
    ShowEpisodes(EpisodePage),
    /// `NextCover`: the next job, if any, and where to resume.
    Cover(CoverScan),
    /// `ReadCover`: the chunk, `None` when the show has no cover. Out of
    /// line like `Audio`: an inline 4 KiB here grew every task frame that
    /// passes a `Reply` by 15 KB (t-265).
    CoverChunk(Option<AudioChunk>),
    /// `PurgeStep` or `EraseStep`: the next episode is in use; nothing was
    /// committed.
    Busy,
    /// `LinedUp`: the window first, newest first, then the others.
    LinedUp(Vec<EpisodeId, LINED_UP>),
    /// `EpisodeState`: `None` when unknown.
    EpisodeState(Option<Heading>),
}
impl Command {
    /// The variant name, for logs.
    pub fn name(&self) -> &'static str {
        self.into()
    }
}
impl Reply {
    /// The variant name, for logs.
    pub fn name(&self) -> &'static str {
        self.into()
    }
}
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
            Command::SyncStart(id, url) => {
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
                        .restart(*id, url, prior)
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
fn next_job(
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
