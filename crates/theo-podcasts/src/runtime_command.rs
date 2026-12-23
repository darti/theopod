//! The requests and replies of the domain protocol, and their bounds.
use super::*;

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
    SyncStart(SubscriptionId, String<256>, crate::sync::Depth),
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
