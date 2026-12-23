use super::*;
use crate::sync::Depth;
use crate::{
    media_test_support::{HostMedia, root_for},
    test_support::Image,
};
use futures::executor::block_on;
const FEED: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001";
#[test]
fn owner_imports_downloads_and_marks_read_through_bounded_commands() {
    // Regression (t-110): the real owner connects persisted follows, feed parsing, audio publication and read state.
    block_on(async {
        let image = Image::new();
        let cat = image.create();
        let media = HostMedia::new(root_for(&image));
        let mut owner = Runtime::new(cat, media);
        let mut scratch = [0; MAX_RECORD_BYTES];
        let Reply::Followed(id) = owner
            .handle(Command::Follow(FEED.try_into().unwrap()), &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(id, SubscriptionId(1));
        owner
            .handle(
                Command::SyncStart(id, FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        owner
            .handle(
                Command::SyncHeaders {
                    status: 200,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        let xml = b"<rss><channel><item><guid>one</guid><title>Episode</title><enclosure url=\"https://media.radiofrance-podcast.net/audio.mp3\" length=\"4\"/></item></channel></rss>";
        sync_all(&mut owner, xml, &mut scratch).await;
        assert!(matches!(
            end_sync(&mut owner, &mut scratch).await,
            Reply::Synced(_)
        ));
        // Regression (t-268, t-289): the UI lists the show and its imported
        // episode through the show index.
        assert!(matches!(
            owner.handle(Command::IndexShows, &mut scratch).await,
            Ok(Reply::Done)
        ));
        let Reply::Shows(shows) = owner
            .handle(Command::Shows(None), &mut scratch)
            .await
            .unwrap()
        else {
            panic!("expected show rows")
        };
        assert_eq!(shows.rows.len(), 1);
        assert_eq!((shows.rows[0].id, shows.rows[0].unplayed), (id, 1));
        assert!(!shows.has_more);
        let Reply::ShowEpisodes(page) = owner
            .handle(
                Command::ShowEpisodes {
                    show: id,
                    period: None,
                    before: None,
                },
                &mut scratch,
            )
            .await
            .unwrap()
        else {
            panic!("expected episode rows")
        };
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].title, "Episode");
        assert_eq!(page.rows[0].subscription, id);
        assert_eq!(page.resume, None);
        let Reply::Job { job: Some(job), .. } = owner
            .handle(Command::NextJob(None), &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        let episode = job.id;
        assert!(matches!(
            owner
                .handle(Command::DownloadStart(job), &mut scratch)
                .await
                .unwrap(),
            Reply::Ready
        ));
        owner
            .handle(
                Command::DownloadHeaders {
                    status: 200,
                    length: Some(4),
                    range: None,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        owner
            .handle(
                Command::DownloadChunk(crate::test_support::audio_chunk(b"1234")),
                &mut scratch,
            )
            .await
            .unwrap();
        assert!(matches!(
            owner
                .handle(Command::DownloadEnd(true), &mut scratch)
                .await
                .unwrap(),
            Reply::Downloaded(DownloadOutcome::Complete)
        ));
        owner
            .handle(Command::MarkRead(episode), &mut scratch)
            .await
            .unwrap();
        let e = owner.catalogue.get(episode, &mut scratch).unwrap().unwrap();
        assert!(e.state.read);
        assert_eq!(e.state.audio, AudioState::Available);
        drop(owner);
        assert!(
            image
                .reopen()
                .get(episode, &mut scratch)
                .unwrap()
                .unwrap()
                .state
                .read
        );
    });
}
#[test]
fn malformed_feed_does_not_disable_owner_but_storage_failure_does() {
    // Regression (t-110): transport/parser rejection leaves logs usable; media errors invalidate queued domain work.
    block_on(async {
        let image = Image::new();
        let mut owner = Runtime::new(image.create(), HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(
                Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        assert_eq!(
            owner
                .handle(
                    Command::SyncHeaders {
                        status: 500,
                        etag: Default::default(),
                        modified: Default::default()
                    },
                    &mut scratch
                )
                .await
                .err(),
            Some(Error::Invalid)
        );
        owner
            .handle(Command::Follow(FEED.try_into().unwrap()), &mut scratch)
            .await
            .unwrap();
        owner.media.fail_at = Some(owner.media.steps);
        // t-149: recovery lists media first, so the first call hits the
        // injected failure (it used to scan the catalogue and touch none).
        assert_eq!(
            owner.handle(Command::Recover, &mut scratch).await.err(),
            Some(Error::Storage(Fault::Media(MediaFault::Other)))
        );
        assert_eq!(
            owner.handle(Command::Recover, &mut scratch).await.err(),
            Some(Error::Storage(Fault::Disabled))
        );
        assert_eq!(
            owner
                .handle(Command::Follow(FEED.try_into().unwrap()), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Disabled))
        );
    });
}
#[test]
fn job_continuations_visit_each_window() {
    // Regression (t-110): returning the scan page's last ID must not skip queued jobs.
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let show = cat.follow(FEED).unwrap();
        for guid in ["one", "two", "three"] {
            cat.upsert(
                show,
                EpisodeMetadata {
                    guid: Some(guid),
                    title: guid,
                    enclosure: "https://media.radiofrance-podcast.net/audio.mp3",
                    description: None,
                    published: None,
                    enclosure_bytes: None,
                    duration_seconds: None,
                },
                &mut scratch,
            )
            .unwrap();
        }
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        let mut after = None;
        let mut visited = std::vec::Vec::new();
        loop {
            let Reply::Job {
                job,
                after: next,
                done,
            } = owner
                .handle(Command::NextJob(after), &mut scratch)
                .await
                .unwrap()
            else {
                panic!("expected job page")
            };
            if let Some(job) = job {
                visited.push(job.id.0);
            }
            if done {
                break;
            }
            assert_ne!(next, after);
            after = next;
        }
        // Undated, newest import first.
        assert_eq!(visited, [3, 2, 1]);
    });
}
#[test]
fn a_second_sync_start_cannot_replace_an_unfinished_import() {
    // Regression (t-110): concurrent sync triggers must preserve the active parser/session.
    block_on(async {
        let image = Image::new();
        let mut owner = Runtime::new(image.create(), HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(
                Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        owner
            .handle(
                Command::SyncHeaders {
                    status: 200,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        let xml = b"<rss><channel><item><guid>one</guid><title>Episode</title><enclosure url=\"https://media.radiofrance-podcast.net/audio.mp3\"/></item></channel></rss>";
        sync_all(&mut owner, xml, &mut scratch).await;
        assert_eq!(
            owner
                .handle(
                    Command::SyncStart(SubscriptionId(2), FEED.try_into().unwrap(), Depth::Full),
                    &mut scratch
                )
                .await
                .err(),
            Some(Error::Invalid)
        );
        assert!(matches!(
            end_sync(&mut owner, &mut scratch).await,
            Reply::Synced(_)
        ));
    });
}

#[test]
fn owner_exposes_committed_validators_and_accepts_not_modified() {
    // Regression (t-110): the transport must use a completed single-page checkpoint for HTTP304.
    block_on(async {
        let image = Image::new();
        let mut owner = Runtime::new(image.create(), HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(
                Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        owner
            .handle(
                Command::SyncHeaders {
                    status: 200,
                    etag: "v1".try_into().unwrap(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        let xml = b"<rss><channel><title>Show</title></channel></rss>";
        sync_all(&mut owner, xml, &mut scratch).await;
        assert!(matches!(
            end_sync(&mut owner, &mut scratch).await,
            Reply::Synced(_)
        ));
        owner
            .handle(
                Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        let Reply::Conditionals { etag, modified } = owner
            .handle(Command::SyncConditionals, &mut scratch)
            .await
            .unwrap()
        else {
            panic!("expected validators")
        };
        assert_eq!(etag, "v1");
        assert!(modified.is_empty());
        owner
            .handle(
                Command::SyncHeaders {
                    status: 304,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        assert!(matches!(
            owner.handle(Command::SyncEnd, &mut scratch).await.unwrap(),
            Reply::Synced(_)
        ));
    });
}
#[test]
fn cancelled_audio_append_stays_unpublished_and_recovery_requeues_after_reopen() {
    // Regression (t-110): a sleep during file I/O rejects queued writes; only a fresh boot may recover it.
    use crate::recovery::recover_one;
    use futures::FutureExt;
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let id = cat
            .upsert(
                SubscriptionId(1),
                EpisodeMetadata {
                    guid: Some("cancelled"),
                    title: "Cancelled",
                    enclosure: "https://media.radiofrance-podcast.net/audio.mp3",
                    description: None,
                    published: None,
                    enclosure_bytes: None,
                    duration_seconds: None,
                },
                &mut scratch,
            )
            .unwrap()
            .id;
        let job = DownloadJob::from_episode(cat.get(id, &mut scratch).unwrap().unwrap()).unwrap();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        owner
            .handle(Command::DownloadStart(job), &mut scratch)
            .await
            .unwrap();
        owner
            .handle(
                Command::DownloadHeaders {
                    status: 200,
                    length: None,
                    range: None,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        owner.media.hang_append = true;
        assert!(
            owner
                .handle(
                    Command::DownloadChunk(crate::test_support::audio_chunk(b"partial")),
                    &mut scratch
                )
                .now_or_never()
                .is_none()
        );
        assert_eq!(
            owner
                .handle(Command::MarkRead(id), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Disabled))
        );
        assert!(!owner.media.path(id, false).exists());
        let Runtime {
            catalogue,
            mut media,
            ..
        } = owner;
        drop(catalogue);
        media.reopen();
        let mut cat = image.reopen();
        recover_one(&mut cat, &mut media, id, &mut scratch)
            .await
            .unwrap();
        assert_eq!(
            cat.get(id, &mut scratch).unwrap().unwrap().state.audio,
            AudioState::Queued
        );
    });
}

/// HostMedia whose `space()` can fail with a fatal or a non-fatal error.
struct Classified {
    inner: HostMedia,
    fail: Option<bool>,
    /// `reset_temp` refuses (non-fatal) and changes nothing.
    refuse_reset: bool,
}
#[derive(Debug)]
enum ClassifiedError {
    Io,
    Refused,
}
impl MediaStore for Classified {
    type Error = ClassifiedError;
    fn is_fatal(error: &ClassifiedError) -> bool {
        matches!(error, ClassifiedError::Io)
    }
    fn active(&self, id: EpisodeId) -> bool {
        MediaStore::active(&self.inner, id)
    }
    fn lease(&mut self, id: Option<EpisodeId>) {
        MediaStore::lease(&mut self.inner, id)
    }
    async fn read_audio(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
        offset: u64,
        out: &mut [u8],
    ) -> Result<usize, ClassifiedError> {
        let r = self.inner.read_audio(cat, id, offset, out).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    fn temp_len(&self, id: EpisodeId) -> Option<u64> {
        self.inner.temp_len(id)
    }
    async fn space(&mut self, cat: &mut Catalogue) -> Result<Space, ClassifiedError> {
        match self.fail {
            Some(true) => Err(ClassifiedError::Io),
            Some(false) => Err(ClassifiedError::Refused),
            None => self.inner.space(cat).await.map_err(|_| ClassifiedError::Io),
        }
    }
    async fn reset_temp(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
        expected: Option<u64>,
    ) -> Result<(), ClassifiedError> {
        if self.refuse_reset {
            return Err(ClassifiedError::Refused);
        }
        let r = self.inner.reset_temp(cat, id, expected).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn append_temp(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
        bytes: &[u8],
    ) -> Result<(), ClassifiedError> {
        let r = self.inner.append_temp(cat, id, bytes).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn sync_temp(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
    ) -> Result<u64, ClassifiedError> {
        let r = self.inner.sync_temp(cat, id).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn publish_temp(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
    ) -> Result<(), ClassifiedError> {
        let r = self.inner.publish_temp(cat, id).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn unlink_temp(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
    ) -> Result<(), ClassifiedError> {
        let r = self.inner.unlink_temp(cat, id).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn unlink_audio(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
    ) -> Result<(), ClassifiedError> {
        let r = self.inner.unlink_audio(cat, id).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn audio_len(
        &mut self,
        cat: &mut Catalogue,
        id: EpisodeId,
    ) -> Result<Option<u64>, ClassifiedError> {
        let r = self.inner.audio_len(cat, id).await;
        r.map_err(|_| ClassifiedError::Io)
    }
    async fn list_ids(
        &mut self,
        cat: &mut Catalogue,
        after: Option<EpisodeId>,
        out: &mut [EpisodeId; FILE_PAGE],
    ) -> Result<usize, ClassifiedError> {
        let r = self.inner.list_ids(cat, after, out).await;
        r.map_err(|_| ClassifiedError::Io)
    }
}

// Regression (t-121): a non-fatal store error rejects only the request and
// the runtime keeps answering; a fatal one still disables it.
#[test]
fn non_fatal_media_error_is_rejected_not_disabling() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let id = cat
            .upsert(
                SubscriptionId(1),
                EpisodeMetadata {
                    guid: Some("one"),
                    title: "one",
                    enclosure: "https://cdn.example/audio",
                    description: None,
                    published: Some(1),
                    enclosure_bytes: Some(4),
                    duration_seconds: None,
                },
                &mut scratch,
            )
            .unwrap()
            .id;
        let job = DownloadJob::from_episode(cat.get(id, &mut scratch).unwrap().unwrap()).unwrap();
        let media = Classified {
            inner: HostMedia::new(root_for(&image)),
            fail: Some(false),
            refuse_reset: false,
        };
        let mut owner = Runtime::new(cat, media);
        assert_eq!(
            owner
                .handle(Command::DownloadStart(job.clone()), &mut scratch)
                .await
                .err(),
            Some(Error::Invalid)
        );
        assert!(
            owner
                .handle(Command::NextJob(None), &mut scratch)
                .await
                .is_ok()
        );
        owner.media.fail = Some(true);
        assert_eq!(
            owner
                .handle(Command::DownloadStart(job), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Media(MediaFault::Other)))
        );
        owner.media.fail = None;
        assert_eq!(
            owner
                .handle(Command::NextJob(None), &mut scratch)
                .await
                .err(),
            Some(Error::Storage(Fault::Disabled))
        );
    });
}

/// Send a feed body, resending what each `SyncChunk` did not consume.
async fn sync_all<M: MediaStore>(owner: &mut Runtime<M>, mut xml: &[u8], scratch: &mut [u8]) {
    while !xml.is_empty() {
        let Reply::Consumed(used) = owner
            .handle(
                Command::SyncChunk(heapless::Vec::from_slice(xml).unwrap()),
                scratch,
            )
            .await
            .unwrap()
        else {
            panic!("not consumed")
        };
        assert!(used > 0 && used <= xml.len());
        xml = &xml[used..];
    }
}

/// Send `command` again while the owner answers `Pending`.
async fn settle<M: MediaStore>(
    owner: &mut Runtime<M>,
    command: Command,
    scratch: &mut [u8],
) -> Reply {
    loop {
        let reply = match &command {
            Command::DownloadStart(job) => Command::DownloadStart(job.clone()),
            Command::DownloadChunk(bytes) => Command::DownloadChunk(bytes.clone()),
            _ => unreachable!(),
        };
        match owner.handle(reply, scratch).await.unwrap() {
            Reply::Pending => (),
            reply => return reply,
        }
    }
}

#[test]
fn next_job_and_start_offer_the_kept_partial_with_its_range() {
    // Regression (t-156): after a network failure the owner prefers the kept job and asks for its tail.
    use crate::{media_test_support::queued, network_policy::ContentRange};
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let job = queued(&mut cat, "a", Some(8), &mut scratch);
        let later = queued(&mut cat, "b", Some(8), &mut scratch);
        let mut media = HostMedia::new(root_for(&image));
        media.physical_sync = false;
        let mut owner = Runtime::new(cat, media);
        let headers = |status, length, range| Command::DownloadHeaders {
            status,
            length,
            range,
            etag: "\"v1\"".try_into().unwrap(),
            modified: Default::default(),
        };
        assert!(matches!(
            settle(
                &mut owner,
                Command::DownloadStart(job.clone()),
                &mut scratch
            )
            .await,
            Reply::Ready
        ));
        let Reply::Range { from: 0, .. } = owner
            .handle(Command::DownloadRange, &mut scratch)
            .await
            .unwrap()
        else {
            panic!("a fresh download asks for the whole body")
        };
        owner
            .handle(headers(200, Some(8), None), &mut scratch)
            .await
            .unwrap();
        settle(
            &mut owner,
            Command::DownloadChunk(crate::test_support::audio_chunk(b"1234")),
            &mut scratch,
        )
        .await;
        owner.handle(Command::Abort, &mut scratch).await.unwrap();
        // The worker's cursor is past the failed job; the kept one still comes first.
        let past = JobCursor {
            show: SubscriptionId(1),
            below: Some(ShowKey {
                dated: 1,
                date: 1,
                id: job.id,
            }),
            taken: 2,
        };
        let Reply::Job {
            job: Some(offered),
            done: false,
            ..
        } = owner
            .handle(Command::NextJob(Some(past)), &mut scratch)
            .await
            .unwrap()
        else {
            panic!("kept job not offered")
        };
        assert_eq!(offered.id, job.id);
        assert!(matches!(
            settle(&mut owner, Command::DownloadStart(offered), &mut scratch).await,
            Reply::Ready
        ));
        let Reply::Range { from, validator } = owner
            .handle(Command::DownloadRange, &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!((from, validator.as_str()), (4, "\"v1\""));
        owner
            .handle(
                headers(
                    206,
                    Some(4),
                    Some(ContentRange {
                        first: 4,
                        last: 7,
                        total: 8,
                    }),
                ),
                &mut scratch,
            )
            .await
            .unwrap();
        settle(
            &mut owner,
            Command::DownloadChunk(crate::test_support::audio_chunk(b"5678")),
            &mut scratch,
        )
        .await;
        assert!(matches!(
            owner
                .handle(Command::DownloadEnd(true), &mut scratch)
                .await
                .unwrap(),
            Reply::Downloaded(DownloadOutcome::Complete)
        ));
        assert_eq!(
            std::fs::read(owner.media.path(job.id, false)).unwrap(),
            b"12345678"
        );
        // Nothing kept any more: a new pass offers the queued one.
        let Reply::Job {
            job: Some(next), ..
        } = owner
            .handle(Command::NextJob(None), &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(next.id, later.id);
    });
}

#[test]
fn refused_reset_on_a_restart_recovers_the_episode() {
    // Regression (t-156): a non-fatal refusal of the restart's reset poisoned the session and stranded the episode in Downloading.
    use crate::{
        download::{DownloadOutcome, Start},
        media_test_support::{queued, start_with},
        resume::Resume,
    };
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut media = Classified {
            inner: HostMedia::new(root_for(&image)),
            fail: None,
            refuse_reset: false,
        };
        let mut scratch = [0; MAX_RECORD_BYTES];
        let mut resume = Resume::new();
        let job = queued(&mut cat, "r", Some(8), &mut scratch);
        let id = job.id;
        let mut reclaim = crate::reclaim::Reclaim::new();
        let Start::Ready(mut s) =
            start_with(&mut cat, &mut media, &mut resume, job.clone(), &mut scratch)
                .await
                .unwrap()
        else {
            panic!()
        };
        s.response(200, Some(8), None, Some("\"v1\""), &mut resume)
            .unwrap();
        s.push(&mut cat, &mut media, &mut reclaim, b"1234", &mut scratch)
            .await
            .unwrap();
        s.abort(&mut cat, &mut media, &mut resume, &mut scratch)
            .await
            .unwrap();
        assert_eq!(resume.kept(), Some(id));
        let Start::Ready(mut s) = start_with(&mut cat, &mut media, &mut resume, job, &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(s.from(), 4);
        s.response(200, Some(8), None, Some("\"v2\""), &mut resume)
            .unwrap();
        media.refuse_reset = true;
        assert!(s.restart(&mut cat, &mut media).await.is_err());
        assert_eq!(
            s.abort(&mut cat, &mut media, &mut resume, &mut scratch)
                .await
                .unwrap(),
            DownloadOutcome::RetryLater
        );
        assert!(resume.kept().is_none());
        assert_eq!(
            cat.get(id, &mut scratch).unwrap().unwrap().state.audio,
            AudioState::Queued
        );
    });
}

/// Send `SyncEnd` until it is no longer `Pending` (sweep steps, ADR-0031).
async fn end_sync<M: MediaStore>(owner: &mut Runtime<M>, scratch: &mut [u8]) -> Reply {
    loop {
        match owner.handle(Command::SyncEnd, scratch).await.unwrap() {
            Reply::Pending => {}
            reply => return reply,
        }
    }
}

/// Start a sync of subscription 1 and feed it `xml` as one 200 page.
async fn walk_feed<M: MediaStore>(owner: &mut Runtime<M>, xml: &[u8], scratch: &mut [u8]) {
    owner
        .handle(
            Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
            scratch,
        )
        .await
        .unwrap();
    owner
        .handle(
            Command::SyncHeaders {
                status: 200,
                etag: Default::default(),
                modified: Default::default(),
            },
            scratch,
        )
        .await
        .unwrap();
    sync_all(owner, xml, scratch).await;
}

#[test]
fn sync_end_sweeps_in_pending_steps_before_its_checkpoint() {
    // Regression (t-188): `SyncEnd` answers `Pending` while it sweeps, one
    // commit at most per request, keeps the session, and a later sync
    // re-imports the tombstones the sweep forgot.
    block_on(async {
        let image = Image::new();
        let mut owner = Runtime::new(image.create(), HostMedia::new(root_for(&image)));
        owner.catalogue.set_limit(1);
        let mut scratch = [0; MAX_RECORD_BYTES];
        let item = |g: &str| {
            std::format!(
                "<item><guid>{g}</guid><title>t</title><enclosure url=\"https://media.radiofrance-podcast.net/{g}.mp3\"/></item>"
            )
        };
        let all = std::format!(
            "<rss><channel>{}{}{}</channel></rss>",
            item("a"),
            item("b"),
            item("c")
        );
        let last = std::format!("<rss><channel>{}</channel></rss>", item("c"));
        walk_feed(&mut owner, all.as_bytes(), &mut scratch).await;
        assert!(matches!(
            owner.handle(Command::SyncEnd, &mut scratch).await,
            Ok(Reply::Pending)
        ));
        assert_eq!(
            owner
                .handle(
                    Command::SyncStart(SubscriptionId(1), FEED.try_into().unwrap(), Depth::Full),
                    &mut scratch
                )
                .await
                .err(),
            Some(Error::Invalid),
            "a sweeping session stays active"
        );
        assert!(matches!(
            end_sync(&mut owner, &mut scratch).await,
            Reply::Synced(_)
        ));
        // a and b are tombstones; the feed now lists only c.
        walk_feed(&mut owner, last.as_bytes(), &mut scratch).await;
        loop {
            let commits = owner.catalogue.commits();
            let reply = owner.handle(Command::SyncEnd, &mut scratch).await.unwrap();
            assert!(owner.catalogue.commits() - commits <= 1);
            match reply {
                Reply::Pending => (),
                Reply::Synced(_) => break,
                _ => panic!("unexpected reply"),
            }
        }
        walk_feed(&mut owner, all.as_bytes(), &mut scratch).await;
        let Reply::Synced(progress) = end_sync(&mut owner, &mut scratch).await else {
            panic!("not synced")
        };
        assert_eq!(progress.created, 2, "a and b were forgotten");
    });
}

#[test]
fn command_name_each_variant_returns_its_variant_name() {
    let commands = [
        (Command::Recover, "Recover"),
        (Command::Follow(String::new()), "Follow"),
        (Command::MarkRead(EpisodeId(1)), "MarkRead"),
        (Command::Subscription(None), "Subscription"),
        (
            Command::SyncStart(SubscriptionId(1), String::new(), Depth::Full),
            "SyncStart",
        ),
        (Command::SyncConditionals, "SyncConditionals"),
        (
            Command::SyncHeaders {
                status: 200,
                etag: String::new(),
                modified: String::new(),
            },
            "SyncHeaders",
        ),
        (
            Command::SyncChunk(FeedChunk::from_slice(b"x").unwrap()),
            "SyncChunk",
        ),
        (Command::SyncEnd, "SyncEnd"),
        (Command::IndexShows, "IndexShows"),
        (Command::Unfollow(SubscriptionId(1)), "Unfollow"),
        (Command::PurgeStep, "PurgeStep"),
        (Command::EraseAll, "EraseAll"),
        (Command::EraseStep, "EraseStep"),
        (Command::Shows(None), "Shows"),
        (
            Command::Periods {
                show: SubscriptionId(1),
                before: None,
            },
            "Periods",
        ),
        (
            Command::ShowEpisodes {
                show: SubscriptionId(1),
                period: None,
                before: None,
            },
            "ShowEpisodes",
        ),
        (Command::NextJob(None), "NextJob"),
        (Command::Want(EpisodeId(1)), "Want"),
        (
            Command::DownloadStart(DownloadJob {
                id: EpisodeId(1),
                enclosure: String::new(),
                expected_bytes: None,
            }),
            "DownloadStart",
        ),
        (Command::DownloadRange, "DownloadRange"),
        (
            Command::DownloadHeaders {
                status: 200,
                length: None,
                range: None,
                etag: String::new(),
                modified: String::new(),
            },
            "DownloadHeaders",
        ),
        (
            Command::DownloadChunk(audio_chunk(b"x", &allocator_api2::alloc::Global).unwrap()),
            "DownloadChunk",
        ),
        (Command::DownloadEnd(true), "DownloadEnd"),
        (Command::Abort, "Abort"),
        (Command::PlayStart(None), "PlayStart"),
        (
            Command::ReadAudio {
                id: EpisodeId(1),
                offset: 0,
                max: 1,
            },
            "ReadAudio",
        ),
        (
            Command::PlayStop {
                id: EpisodeId(1),
                position: 0,
                finished: false,
            },
            "PlayStop",
        ),
    ];
    for (command, name) in commands {
        assert_eq!(command.name(), name);
    }
}

#[test]
fn reply_name_each_variant_returns_its_variant_name() {
    let replies = [
        (Reply::Offline, "Offline"),
        (Reply::Rejected, "Rejected"),
        (Reply::Done, "Done"),
        (Reply::Recovered(true), "Recovered"),
        (Reply::Followed(SubscriptionId(1)), "Followed"),
        (Reply::Subscription(None), "Subscription"),
        (Reply::Url(String::new()), "Url"),
        (Reply::Synced(Progress::default()), "Synced"),
        (
            Reply::Conditionals {
                etag: String::new(),
                modified: String::new(),
            },
            "Conditionals",
        ),
        (
            Reply::Job {
                job: None,
                after: None,
                done: true,
            },
            "Job",
        ),
        (Reply::Ready, "Ready"),
        (
            Reply::Range {
                from: 0,
                validator: String::new(),
            },
            "Range",
        ),
        (Reply::Downloaded(DownloadOutcome::Complete), "Downloaded"),
        (Reply::Consumed(1), "Consumed"),
        (Reply::Pending, "Pending"),
        (
            Reply::Playing {
                id: EpisodeId(1),
                show: SubscriptionId(1),
                len: 1,
                position: 0,
            },
            "Playing",
        ),
        (Reply::NothingToPlay, "NothingToPlay"),
        (Reply::Audio(crate::test_support::audio_chunk(b"")), "Audio"),
        (Reply::Shows(Default::default()), "Shows"),
        (Reply::Periods(Default::default()), "Periods"),
        (Reply::ShowEpisodes(Default::default()), "ShowEpisodes"),
        (Reply::Busy, "Busy"),
    ];
    for (reply, name) in replies {
        assert_eq!(reply.name(), name);
    }
}

// Playback (t-199).
use crate::media_test_support::available;

fn bytes_of(len: usize) -> std::vec::Vec<u8> {
    (0..len).map(|i| (i * 7 + i / 251) as u8).collect()
}

async fn read(
    owner: &mut Runtime<HostMedia>,
    id: u64,
    offset: u64,
    max: u32,
) -> Option<std::vec::Vec<u8>> {
    let mut scratch = [0; MAX_RECORD_BYTES];
    match owner
        .handle(
            Command::ReadAudio {
                id: EpisodeId(id),
                offset,
                max,
            },
            &mut scratch,
        )
        .await
    {
        Ok(Reply::Audio(chunk)) => Some(chunk.to_vec()),
        Err(Error::Invalid) => None,
        _ => panic!("unexpected reply"),
    }
}

fn playback_owner(
    image: &Image,
    files: &[(&str, bool, std::vec::Vec<u8>)],
) -> (Runtime<HostMedia>, std::vec::Vec<EpisodeId>) {
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let ids = files
        .iter()
        .map(|(guid, read, bytes)| {
            available(
                &mut cat,
                &mut media,
                guid,
                Some(1),
                *read,
                bytes,
                &mut scratch,
            )
        })
        .collect();
    let mut owner = Runtime::new(cat, media);
    owner.set_chunk_allocator(&allocator_api2::alloc::Global);
    (owner, ids)
}

#[test]
fn play_start_none_picks_the_first_available_episode() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(
            &image,
            &[("a", false, bytes_of(10)), ("b", false, bytes_of(20))],
        );
        let mut scratch = [0; MAX_RECORD_BYTES];
        let Ok(Reply::Playing {
            id, len, position, ..
        }) = owner.handle(Command::PlayStart(None), &mut scratch).await
        else {
            panic!()
        };
        assert_eq!((id, len, position), (ids[0], 10, 0));
    });
}

// Regression (t-378): unfollow missed a playing episode the UI never
// listed; the lease now names its show.
#[test]
fn play_start_names_the_episode_show() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(&image, &[("a", false, bytes_of(10))]);
        let mut scratch = [0; MAX_RECORD_BYTES];
        let Ok(Reply::Playing { id, show, .. }) = owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
        else {
            panic!()
        };
        assert_eq!((id, show), (ids[0], SubscriptionId(1)));
    });
}

#[test]
fn play_start_explicit_id_replaces_the_previous_lease() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(
            &image,
            &[("a", false, bytes_of(10)), ("b", false, bytes_of(20))],
        );
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
            .unwrap();
        let Ok(Reply::Playing { id, len, .. }) = owner
            .handle(Command::PlayStart(Some(ids[1])), &mut scratch)
            .await
        else {
            panic!()
        };
        assert_eq!((id, len), (ids[1], 20));
        assert!(!owner.media.active(ids[0]));
        assert!(owner.media.active(ids[1]));
        assert!(read(&mut owner, ids[0].0, 0, 5).await.is_none());
        assert_eq!(
            read(&mut owner, ids[1].0, 0, 5).await.unwrap(),
            bytes_of(20)[..5]
        );
    });
}

#[test]
fn play_start_not_downloaded_or_unknown_is_rejected_and_none_has_nothing_to_play() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let queued = cat
            .upsert(
                SubscriptionId(1),
                EpisodeMetadata {
                    guid: Some("q"),
                    title: "q",
                    enclosure: "https://cdn.example/audio",
                    description: None,
                    published: Some(1),
                    enclosure_bytes: None,
                    duration_seconds: None,
                },
                &mut scratch,
            )
            .unwrap()
            .id;
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        owner.set_chunk_allocator(&allocator_api2::alloc::Global);
        assert!(matches!(
            owner.handle(Command::PlayStart(None), &mut scratch).await,
            Ok(Reply::NothingToPlay)
        ));
        assert!(matches!(
            owner
                .handle(Command::PlayStart(Some(queued)), &mut scratch)
                .await,
            Err(Error::Invalid)
        ));
        assert!(matches!(
            owner
                .handle(Command::PlayStart(Some(EpisodeId(99))), &mut scratch)
                .await,
            Err(Error::Invalid)
        ));
        assert!(!owner.media.active(queued));
    });
}

#[test]
fn read_audio_requires_the_lease_and_stops_at_the_end() {
    block_on(async {
        let image = Image::new();
        let data = bytes_of(40_000);
        let (mut owner, ids) = playback_owner(&image, &[("a", false, data.clone())]);
        let id = ids[0].0;
        let mut scratch = [0; MAX_RECORD_BYTES];
        assert!(read(&mut owner, id, 0, 10).await.is_none());
        owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
            .unwrap();
        // Chunk cap, odd offset, short at EOF, empty at and after the end.
        assert_eq!(
            read(&mut owner, id, 0, u32::MAX).await.unwrap(),
            data[..AUDIO_CHUNK]
        );
        assert_eq!(
            read(&mut owner, id, 777, 100).await.unwrap(),
            data[777..877]
        );
        assert_eq!(
            read(&mut owner, id, 39_990, 100).await.unwrap(),
            data[39_990..]
        );
        assert!(read(&mut owner, id, 40_000, 100).await.unwrap().is_empty());
        assert!(read(&mut owner, id, 90_000, 100).await.unwrap().is_empty());
        assert!(read(&mut owner, id, 0, 0).await.unwrap().is_empty());
        // Round trip in odd-sized pieces.
        let mut all = std::vec::Vec::new();
        while let Some(piece) = read(&mut owner, id, all.len() as u64, 5003).await {
            if piece.is_empty() {
                break;
            }
            all.extend(piece);
        }
        assert!(all == data);
    });
}

#[test]
fn play_stop_saves_the_position_across_reopen_and_releases_the_lease() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(&image, &[("a", false, bytes_of(10))]);
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
            .unwrap();
        assert!(matches!(
            owner
                .handle(
                    Command::PlayStop {
                        id: ids[0],
                        position: 321,
                        finished: false,
                    },
                    &mut scratch
                )
                .await,
            Ok(Reply::Done)
        ));
        assert!(!owner.media.active(ids[0]));
        assert!(read(&mut owner, ids[0].0, 0, 5).await.is_none());
        let Ok(Reply::Playing { position, .. }) = owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
        else {
            panic!()
        };
        assert_eq!(position, 321);
        drop(owner);
        let mut cat = image.reopen();
        assert_eq!(cat.playback_position(ids[0]).unwrap(), 321);
    });
}

#[test]
fn play_stop_of_a_non_leased_episode_saves_without_touching_the_lease() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(
            &image,
            &[("a", false, bytes_of(10)), ("b", false, bytes_of(10))],
        );
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
            .unwrap();
        owner
            .handle(
                Command::PlayStop {
                    id: ids[1],
                    position: 8,
                    finished: false,
                },
                &mut scratch,
            )
            .await
            .unwrap();
        assert!(owner.media.active(ids[0]));
        assert!(matches!(
            owner
                .handle(
                    Command::PlayStop {
                        id: EpisodeId(99),
                        position: 8,
                        finished: false,
                    },
                    &mut scratch
                )
                .await,
            Err(Error::Invalid)
        ));
        assert!(owner.media.active(ids[0]));
    });
}

// Regression (t-199): a read, leased episode is skipped by reclaim.
#[test]
fn leased_episode_is_not_reclaimed_while_playing() {
    block_on(async {
        let image = Image::new();
        let (mut owner, ids) = playback_owner(
            &image,
            &[("a", true, bytes_of(10)), ("b", true, bytes_of(10))],
        );
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(Command::PlayStart(Some(ids[0])), &mut scratch)
            .await
            .unwrap();
        let victim = owner
            .catalogue
            .first_evictable(|id| owner.media.active(id))
            .unwrap();
        assert_eq!(victim, Some(ids[1]));
        owner
            .handle(
                Command::PlayStop {
                    id: ids[0],
                    position: 0,
                    finished: false,
                },
                &mut scratch,
            )
            .await
            .unwrap();
        let victim = owner
            .catalogue
            .first_evictable(|id| owner.media.active(id))
            .unwrap();
        assert_eq!(victim, Some(ids[0]));
    });
}

// Regression (t-199): a failed position save returned before the lease was
// released, so reclaim skipped the episode until reboot.
#[test]
fn play_stop_whose_save_fails_still_releases_the_lease() {
    block_on(async {
        let image = Image::new();
        let (mut owner, _) = playback_owner(&image, &[("a", false, bytes_of(10))]);
        let mut scratch = [0; MAX_RECORD_BYTES];
        // An episode the catalogue no longer knows, as after a delete.
        let gone = EpisodeId(99);
        owner.playing = Some((gone, 10));
        owner.media.lease(Some(gone));

        let reply = owner
            .handle(
                Command::PlayStop {
                    id: gone,
                    position: 5,
                    finished: false,
                },
                &mut scratch,
            )
            .await;

        assert!(matches!(reply, Err(Error::Invalid)));
        assert!(!owner.media.active(gone));
        assert!(owner.playing.is_none());
    });
}

#[test]
fn new_in_builds_a_working_runtime_in_the_allocation() {
    // Regression (t-205): the runtime built in place behaves like `Runtime::new`.
    block_on(async {
        let image = Image::new();
        let media = HostMedia::new(root_for(&image));
        let mut owner =
            Runtime::new_in(image.create(), media, allocator_api2::alloc::Global).unwrap();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let Reply::Followed(id) = owner
            .handle(Command::Follow(FEED.try_into().unwrap()), &mut scratch)
            .await
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(id, SubscriptionId(1));
        owner
            .handle(
                Command::SyncStart(id, FEED.try_into().unwrap(), Depth::Full),
                &mut scratch,
            )
            .await
            .unwrap();
        owner
            .handle(
                Command::SyncHeaders {
                    status: 200,
                    etag: Default::default(),
                    modified: Default::default(),
                },
                &mut scratch,
            )
            .await
            .unwrap();
        sync_all(&mut owner, b"<rss><channel></channel></rss>", &mut scratch).await;
        assert!(matches!(
            end_sync(&mut owner, &mut scratch).await,
            Reply::Synced(_)
        ));
    });
}
