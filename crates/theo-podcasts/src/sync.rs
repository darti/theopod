//! Replayable bounded history reconciliation and durable all-pages checkpoints.
use crate::{
    catalogue::{Catalogue, Error, IdentityKey, MAX_URL_BYTES, SubscriptionId, identity_key},
    cover::COVER_URL_BYTES,
    radio_france::{FeedError, RadioFranceFeed},
};
use heapless::String;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub feed: String<256>,
    pub etag: String<512>,
    pub last_modified: String<128>,
    pub pages: u32,
    pub generation: u64,
    /// The show name from the first page (t-267); may be empty.
    pub title: String<SHOW_TITLE_BYTES>,
    /// The channel cover URL from the first page (t-265); empty when the
    /// feed has none.
    pub cover: String<COVER_URL_BYTES>,
    /// False for a checkpoint saved before covers (v1, v2): its next sync is
    /// unconditional, once, so the title and cover arrive (t-267, t-265,
    /// ADR-0040).
    pub current: bool,
}
/// Longest show title kept, in bytes; longer ones are cut on a char boundary.
pub const SHOW_TITLE_BYTES: usize = 128;
#[derive(Clone, Copy, Default)]
pub struct Validators<'a> {
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
}
#[derive(Debug)]
pub enum SyncError {
    Feed(FeedError),
    Catalogue(Error),
    Protocol,
    Incomplete,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub entries: u64,
    pub created: u64,
    pub queued: u64,
}
use crate::radio_france::FeedUrl;

/// How far a sync trusts an unchanged first page (t-487, ADR-0071).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// A paginated history is fetched unconditionally: an unchanged first
    /// page does not certify its older pages (ADR-0017).
    Full,
    /// Every history asks for its first page conditionally; a 304 ends the
    /// show without walking its older pages.
    FirstPage,
}
/// Each call processes at most one transport buffer, each upsert at most one
/// bounded record.
pub const MAX_CHUNK_BYTES: usize = 4096;
/// Most episodes one [`SyncSession::push`] upserts. Only the last may commit;
/// the others are known and unchanged, so they only read (ADR-0022).
pub const MAX_CHUNK_ITEMS: usize = 4;
pub const MAX_HISTORY_PAGES: u32 = 4096;
#[derive(PartialEq, Eq)]
enum Phase {
    Response,
    Body,
    NotModified,
    Ready,
    /// Full walk done, checkpoint not yet saved: collecting tombstones
    /// (ADR-0031). Back to `Ready` once done.
    Sweep,
    Failed,
}
pub struct SyncSession {
    id: SubscriptionId,
    url: String<MAX_URL_BYTES>,
    checkpoint: Checkpoint,
    prior: Option<Checkpoint>,
    parser: RadioFranceFeed,
    phase: Phase,
    page: u32,
    progress: Progress,
    unchanged: bool,
    depth: Depth,
    /// The identities this sync met.
    seen: Seen,
    /// The sweep's next step starts after this identity.
    cursor: Option<IdentityKey>,
}
impl SyncSession {
    pub fn new(
        id: SubscriptionId,
        url: &str,
        prior: Option<Checkpoint>,
    ) -> Result<Self, FeedError> {
        let mut session = Self::idle();
        session.restart(id, url, prior, Depth::Full)?;
        Ok(session)
    }
    /// A session holding no sync; [`Self::restart`] starts one.
    pub fn idle() -> Self {
        Self {
            id: SubscriptionId(0),
            url: String::new(),
            checkpoint: Checkpoint {
                feed: String::new(),
                etag: String::new(),
                last_modified: String::new(),
                pages: 0,
                generation: 0,
                title: String::new(),
                cover: String::new(),
                current: false,
            },
            prior: None,
            parser: RadioFranceFeed::new(),
            phase: Phase::Failed,
            page: 0,
            progress: Progress::default(),
            unchanged: false,
            depth: Depth::Full,
            seen: Seen::new(),
            cursor: None,
        }
    }
    /// Build [`Self::idle`] in `out` without the 28 KB stack temporary
    /// (t-205).
    pub(crate) fn init_idle(out: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        use core::ptr::addr_of_mut;
        let this = out.as_mut_ptr();
        // SAFETY: `this` is valid, aligned and writable; each field is
        // written exactly once before the reference is formed. The large
        // members are initialised in place by their own constructors.
        unsafe {
            addr_of_mut!((*this).id).write(SubscriptionId(0));
            addr_of_mut!((*this).url).write(String::new());
            let checkpoint = addr_of_mut!((*this).checkpoint);
            addr_of_mut!((*checkpoint).feed).write(String::new());
            addr_of_mut!((*checkpoint).etag).write(String::new());
            addr_of_mut!((*checkpoint).last_modified).write(String::new());
            addr_of_mut!((*checkpoint).pages).write(0);
            addr_of_mut!((*checkpoint).generation).write(0);
            addr_of_mut!((*checkpoint).title).write(String::new());
            addr_of_mut!((*checkpoint).cover).write(String::new());
            addr_of_mut!((*checkpoint).current).write(false);
            addr_of_mut!((*this).prior).write(None);
            RadioFranceFeed::init_in_place(&mut *addr_of_mut!((*this).parser).cast());
            addr_of_mut!((*this).phase).write(Phase::Failed);
            addr_of_mut!((*this).page).write(0);
            addr_of_mut!((*this).progress).write(Progress::default());
            addr_of_mut!((*this).unchanged).write(false);
            addr_of_mut!((*this).depth).write(Depth::Full);
            Seen::init_in_place(&mut *addr_of_mut!((*this).seen).cast());
            addr_of_mut!((*this).cursor).write(None);
            &mut *this
        }
    }
    /// Starts a sync in place, as [`Self::new`] would; on error `self` is
    /// unchanged. Building a new session is a 28 KB stack temporary, which
    /// core1's SD owner cannot afford (t-133).
    pub fn restart(
        &mut self,
        id: SubscriptionId,
        url: &str,
        prior: Option<Checkpoint>,
        depth: Depth,
    ) -> Result<(), FeedError> {
        if id.0 == 0
            || FeedUrl::parse(url)?.page != 0
            || prior
                .as_ref()
                .is_some_and(|p| p.feed != url || p.pages == 0 || p.generation == 0)
        {
            return Err(FeedError::Source);
        }
        let feed = String::try_from(url).map_err(|_| FeedError::Limit)?;
        let url = String::try_from(url).map_err(|_| FeedError::Limit)?;
        let generation = prior
            .as_ref()
            .map_or(Some(1), |p| p.generation.checked_add(1))
            .ok_or(FeedError::Limit)?;
        let Self {
            id: session_id,
            url: session_url,
            checkpoint,
            prior: session_prior,
            parser,
            phase,
            page,
            progress,
            unchanged,
            depth: session_depth,
            seen,
            cursor,
        } = self;
        *session_id = id;
        *session_url = url;
        let Checkpoint {
            feed: checkpoint_feed,
            etag,
            last_modified,
            pages,
            generation: checkpoint_generation,
            title,
            cover,
            current,
        } = checkpoint;
        *checkpoint_feed = feed;
        etag.clear();
        last_modified.clear();
        *pages = 0;
        *checkpoint_generation = generation;
        title.clear();
        cover.clear();
        *current = false;
        *session_prior = prior;
        parser.reset();
        *phase = Phase::Response;
        *page = 0;
        *progress = Progress::default();
        *unchanged = false;
        *session_depth = depth;
        seen.reset(generation);
        *cursor = None;
        Ok(())
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn conditional(&self) -> Validators<'_> {
        if self.page == 0
            && self.phase == Phase::Response
            && let Some(prior) = &self.prior
            && (prior.pages == 1 || self.depth == Depth::FirstPage)
            && prior.current
        {
            return Validators {
                etag: (!prior.etag.is_empty()).then_some(prior.etag.as_str()),
                last_modified: (!prior.last_modified.is_empty())
                    .then_some(prior.last_modified.as_str()),
            };
        }
        Validators::default()
    }
    pub fn response(&mut self, status: u16, validators: Validators<'_>) -> Result<(), SyncError> {
        let valid = self.phase == Phase::Response;
        let conditional = self.conditional();
        let can_304 = conditional.etag.is_some() || conditional.last_modified.is_some();
        self.phase = Phase::Failed;
        if !valid {
            return Err(SyncError::Protocol);
        }
        if status == 304 && can_304 {
            self.unchanged = true;
            self.phase = Phase::NotModified;
            return Ok(());
        }
        if status != 200 {
            return Err(SyncError::Protocol);
        }
        // Validate every page's headers, but publish only first-page validators.
        let etag = header::<512>(validators.etag).map_err(SyncError::Feed)?;
        let last_modified = header::<128>(validators.last_modified).map_err(SyncError::Feed)?;
        if self.page == 0 {
            self.checkpoint.etag = etag;
            self.checkpoint.last_modified = last_modified;
        }
        self.phase = Phase::Body;
        Ok(())
    }
    /// Feed body bytes; returns how many were consumed. The caller sends
    /// the rest again (a non-empty input always consumes at least one byte).
    ///
    /// Each upsert commits on its own (episode, identity and counter
    /// together), and one call makes at most one commit, so a request stays
    /// within its IO budget: it stops after the first episode whose upsert
    /// committed, or after [`MAX_CHUNK_ITEMS`] episodes. A failure mid-page
    /// keeps the earlier episodes; the checkpoint is only saved by
    /// [`Self::complete`], so a resync re-upserts the page and the identity
    /// table makes that idempotent (ADR-0022).
    pub fn push(
        &mut self,
        cat: &mut Catalogue,
        bytes: &[u8],
        scratch: &mut [u8],
    ) -> Result<usize, SyncError> {
        let valid = self.phase == Phase::Body;
        self.phase = Phase::Failed;
        if !valid || bytes.len() > MAX_CHUNK_BYTES {
            return Err(SyncError::Protocol);
        }
        let mut items = 0;
        for (at, &byte) in bytes.iter().enumerate() {
            if let Some(item) = self.parser.push(byte).map_err(SyncError::Feed)? {
                let commits = cat.commits();
                let outcome = cat
                    .upsert(self.id, item.metadata(), scratch)
                    .map_err(SyncError::Catalogue)?;
                self.seen
                    .insert(&identity_key(item.metadata()).map_err(SyncError::Catalogue)?);
                self.progress.entries += 1;
                self.progress.created += u64::from(outcome.created);
                self.progress.queued += u64::from(outcome.queued);
                items += 1;
                if cat.commits() != commits || items == MAX_CHUNK_ITEMS {
                    self.phase = Phase::Body;
                    return Ok(at + 1);
                }
            }
        }
        self.phase = Phase::Body;
        Ok(bytes.len())
    }
    /// Returns true when `url()` names the next required page. False means the
    /// session can commit. End-of-document alone never publishes a checkpoint.
    pub fn end_page(&mut self) -> Result<bool, SyncError> {
        let old = core::mem::replace(&mut self.phase, Phase::Failed);
        if old == Phase::NotModified {
            self.phase = Phase::Ready;
            return Ok(false);
        }
        if old != Phase::Body {
            return Err(SyncError::Protocol);
        }
        let next = self.parser.finish().map_err(SyncError::Feed)?;
        if self.page == 0 {
            self.checkpoint.title = show_title(self.parser.title());
            self.checkpoint.cover = crate::listing::truncated(self.parser.cover());
            self.checkpoint.current = true;
        }
        match next {
            Some(next) => {
                if self.page + 1 >= MAX_HISTORY_PAGES {
                    return Err(SyncError::Feed(FeedError::Limit));
                }
                FeedUrl::parse(&self.url)
                    .and_then(|url| url.next(next))
                    .map_err(SyncError::Feed)?;
                self.url = String::try_from(next).map_err(|_| SyncError::Feed(FeedError::Limit))?;
                self.page += 1;
                self.parser.reset();
                self.phase = Phase::Response;
                Ok(true)
            }
            None => {
                self.checkpoint.pages = self.page + 1;
                self.phase = Phase::Ready;
                Ok(false)
            }
        }
    }
    /// Saves the checkpoint once: the session is then spent until `restart`.
    /// Sweep first ([`Self::begin_sweep`]): an interrupted sweep then leaves
    /// the old checkpoint, so the next sync walks and sweeps again.
    pub fn complete(
        &mut self,
        cat: &mut Catalogue,
        scratch: &mut [u8],
    ) -> Result<Progress, SyncError> {
        if self.phase != Phase::Ready {
            return Err(SyncError::Incomplete);
        }
        self.phase = Phase::Failed;
        if !self.unchanged {
            cat.save_sync_checkpoint(self.id, &self.checkpoint, scratch)
                .map_err(SyncError::Catalogue)?;
        }
        Ok(self.progress)
    }
    /// After the last page, start the tombstone sweep if this walk can
    /// vouch for the feed: it was not a 304, met at least one item, and the
    /// seen set is within its rated load. Returns whether it started.
    pub fn begin_sweep(&mut self) -> bool {
        let inserted = self.seen.inserted();
        let trusted = !self.unchanged && inserted > 0 && inserted <= SEEN_CAPACITY;
        if self.phase != Phase::Ready || !trusted {
            return false;
        }
        self.phase = Phase::Sweep;
        self.cursor = None;
        true
    }
    /// Whether [`Self::sweep`] has steps left.
    pub fn sweeping(&self) -> bool {
        self.phase == Phase::Sweep
    }
    /// Whether the last page is done and [`Self::complete`] may run.
    pub fn ready(&self) -> bool {
        self.phase == Phase::Ready
    }
    /// What the sync imported.
    pub fn progress(&self) -> Progress {
        self.progress
    }
    /// One bounded step (at most one commit) of the tombstone sweep: forget
    /// pruned episodes this full walk no longer listed (ADR-0031). Returns
    /// true once the sweep is done; [`Self::complete`] is then due. An error
    /// spends the session.
    pub fn sweep(&mut self, cat: &mut Catalogue) -> Result<bool, SyncError> {
        if self.phase != Phase::Sweep {
            return Err(SyncError::Protocol);
        }
        self.phase = Phase::Failed;
        let seen = &self.seen;
        match cat
            .sweep_tombstones(self.id, self.cursor, |key| seen.contains(key))
            .map_err(SyncError::Catalogue)?
        {
            Some(cursor) => {
                self.cursor = Some(cursor);
                self.phase = Phase::Sweep;
                Ok(false)
            }
            None => {
                self.phase = Phase::Ready;
                Ok(true)
            }
        }
    }
}
fn header<const N: usize>(s: Option<&str>) -> Result<String<N>, FeedError> {
    let s = s.unwrap_or("");
    if s.bytes().any(|b| b < 32 || b == 127) {
        return Err(FeedError::Metadata);
    }
    String::try_from(s).map_err(|_| FeedError::Limit)
}
/// Checkpoint record layouts: without the show title, with it, then with the
/// cover URL as well. Only the last is written.
const VERSION_UNTITLED: u8 = 1;
const VERSION_TITLED: u8 = 2;
const VERSION_COVERED: u8 = 3;
/// Version, pages, generation, then one `u16` length per string field.
fn header_len(version: u8) -> usize {
    let strings = match version {
        VERSION_COVERED => 5,
        VERSION_TITLED => 4,
        _ => 3,
    };
    13 + 2 * strings
}
/// `title` cut to [`SHOW_TITLE_BYTES`] on a char boundary.
fn show_title(title: &str) -> String<SHOW_TITLE_BYTES> {
    crate::listing::truncated(title)
}
impl Checkpoint {
    pub(crate) fn encode(&self, buf: &mut [u8]) -> Option<usize> {
        if self.pages == 0
            || self.pages > MAX_HISTORY_PAGES
            || self.generation == 0
            || FeedUrl::parse(&self.feed).ok()?.page != 0
        {
            return None;
        }
        let fields = [
            self.feed.as_str(),
            self.etag.as_str(),
            self.last_modified.as_str(),
            self.title.as_str(),
            self.cover.as_str(),
        ];
        let head = header_len(VERSION_COVERED);
        let n = head + fields.iter().map(|f| f.len()).sum::<usize>();
        let buf = buf.get_mut(..n)?;
        buf[0] = VERSION_COVERED;
        buf[1..5].copy_from_slice(&self.pages.to_le_bytes());
        buf[5..13].copy_from_slice(&self.generation.to_le_bytes());
        let mut at = head;
        for (i, value) in fields.iter().enumerate() {
            let len = u16::try_from(value.len()).ok()?;
            buf[13 + i * 2..15 + i * 2].copy_from_slice(&len.to_le_bytes());
            buf[at..at + value.len()].copy_from_slice(value.as_bytes());
            at += value.len();
        }
        Some(n)
    }
    pub(crate) fn decode(buf: &[u8]) -> Option<Self> {
        let version = *buf.first()?;
        if !matches!(version, VERSION_UNTITLED | VERSION_TITLED | VERSION_COVERED) {
            return None;
        }
        let head = header_len(version);
        if buf.len() < head {
            return None;
        }
        let mut at = head;
        let mut field = |i: usize| {
            let n = u16::from_le_bytes(buf.get(13 + i * 2..15 + i * 2)?.try_into().ok()?) as usize;
            let s = core::str::from_utf8(buf.get(at..at + n)?).ok()?;
            at += n;
            Some(s)
        };
        let feed = String::try_from(field(0)?).ok()?;
        let etag = header(Some(field(1)?)).ok()?;
        let last_modified = header(Some(field(2)?)).ok()?;
        let title = if version >= VERSION_TITLED {
            String::try_from(field(3)?).ok()?
        } else {
            String::new()
        };
        let cover = if version >= VERSION_COVERED {
            String::try_from(field(4)?).ok()?
        } else {
            String::new()
        };
        if at != buf.len() {
            return None;
        }
        let out = Self {
            feed,
            etag,
            last_modified,
            pages: u32::from_le_bytes(buf[1..5].try_into().ok()?),
            generation: u64::from_le_bytes(buf[5..13].try_into().ok()?),
            title,
            cover,
            current: version == VERSION_COVERED,
        };
        if out.pages == 0
            || out.pages > MAX_HISTORY_PAGES
            || out.generation == 0
            || FeedUrl::parse(&out.feed).ok()?.page != 0
        {
            return None;
        }
        Some(out)
    }
}
#[path = "sync_seen.rs"]
mod seen;
use seen::{SEEN_CAPACITY, Seen};
#[cfg(test)]
#[path = "sync_sweep_tests.rs"]
mod sweep_tests;
#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
