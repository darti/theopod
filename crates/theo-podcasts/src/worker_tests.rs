use super::*;
use crate::{
    catalogue::{AudioState, EpisodeId, EpisodeMetadata, MAX_RECORD_BYTES, SubscriptionId},
    media_test_support::{HostMedia, root_for},
    runtime::Runtime,
    test_support::Image,
};
use futures::executor::block_on;
use std::collections::VecDeque;
#[test]
fn connection_loss_during_handshake_retries_but_invalid_trust_stops() {
    // Regression (t-110): a transient socket failure must not require manual trust setup.
    assert_eq!(
        handshake_error(embedded_tls::TlsError::IoError),
        Error::Network
    );
    assert_eq!(
        handshake_error(embedded_tls::TlsError::ConnectionClosed),
        Error::Network
    );
    assert_eq!(
        handshake_error(embedded_tls::TlsError::InvalidCertificate),
        Error::Trust
    );
    assert_eq!(
        handshake_error(embedded_tls::TlsError::InvalidSignature),
        Error::Trust
    );
}
// Regression (t-278): a garbled record (`TLS InvalidRecord` at rssi -60)
// parked podcasts on Trust until the next time seed; framing and decoding
// faults are transport faults, retried with the network backoff.
#[test]
fn handshake_error_framing_faults_are_network() {
    for error in [
        embedded_tls::TlsError::InvalidRecord,
        embedded_tls::TlsError::UnknownContentType,
        embedded_tls::TlsError::DecodeError,
        embedded_tls::TlsError::CryptoError,
        embedded_tls::TlsError::InvalidHandshake,
        embedded_tls::TlsError::InvalidApplicationData,
        embedded_tls::TlsError::Io(embedded_io_async::ErrorKind::TimedOut),
        embedded_tls::TlsError::ConnectionClosed,
    ] {
        assert_eq!(handshake_error(error), Error::Network, "{error:?}");
    }
}

#[test]
fn handshake_error_certificate_faults_are_trust() {
    for error in [
        embedded_tls::TlsError::InvalidCertificate,
        embedded_tls::TlsError::InvalidCertificateEntry,
        embedded_tls::TlsError::InvalidCertificateRequest,
        embedded_tls::TlsError::InvalidSignature,
        embedded_tls::TlsError::InvalidSignatureScheme,
    ] {
        assert_eq!(handshake_error(error), Error::Trust, "{error:?}");
    }
}

/// A server alert, a bad certificate one included, is retried: only the
/// local verifier's refusal parks podcasts (ADR-0065).
#[test]
fn handshake_error_server_alerts_are_network() {
    use embedded_tls::alert::{AlertDescription, AlertLevel};
    for description in [
        AlertDescription::BadCertificate,
        AlertDescription::UnknownCa,
    ] {
        for error in [
            embedded_tls::TlsError::HandshakeAborted(AlertLevel::Fatal, description),
            embedded_tls::TlsError::AbortHandshake(AlertLevel::Fatal, description),
        ] {
            assert_eq!(handshake_error(error), Error::Network, "{error:?}");
        }
    }
}

enum Transfer {
    Disconnect,
    Short,
    Complete,
}
struct Io {
    owner: Runtime<HostMedia>,
    responses: VecDeque<Transfer>,
    attempts: std::vec::Vec<u64>,
    refused: std::vec::Vec<(u64, std::string::String)>,
    scratch: [u8; MAX_RECORD_BYTES],
}
impl DownloadIo for Io {
    async fn command(&mut self, command: Command) -> Result<Reply, Error> {
        if let Command::DownloadStart(job) = &command {
            self.attempts.push(job.id.0);
        }
        self.owner
            .handle(command, &mut self.scratch)
            .await
            .map_err(|e| match e {
                crate::runtime::Error::Invalid => Error::Protocol,
                _ => Error::Storage,
            })
    }
    fn refused(&mut self, id: EpisodeId, url: &str, _: crate::network_policy::Error) {
        self.refused.push((id.0, url.into()));
    }
    async fn transfer(&mut self, _: &str) -> Result<(), Error> {
        let bytes: &[u8] = match self.responses.pop_front().unwrap() {
            Transfer::Disconnect => return Err(Error::Network),
            Transfer::Short => b"123",
            Transfer::Complete => b"1234",
        };
        self.command(Command::DownloadHeaders {
            status: 200,
            length: None,
            range: None,
            etag: Default::default(),
            modified: Default::default(),
        })
        .await?;
        self.command(Command::DownloadChunk(crate::test_support::audio_chunk(
            bytes,
        )))
        .await?;
        Ok(())
    }
}
const MEDIA: &str = "https://media.radiofrance-podcast.net/a.mp3";
fn io(image: &Image, responses: &[Transfer]) -> Io {
    io_with(image, [MEDIA, MEDIA], responses)
}
fn io_with(image: &Image, enclosures: [&str; 2], responses: &[Transfer]) -> Io {
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let show = cat
        .follow("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001")
        .unwrap();
    // Episode 1 is the newest: the window offers it first.
    for ((guid, enclosure), published) in ["one", "two"].into_iter().zip(enclosures).zip([2, 1]) {
        cat.upsert(
            show,
            EpisodeMetadata {
                guid: Some(guid),
                title: guid,
                enclosure,
                description: None,
                published: Some(published),
                enclosure_bytes: Some(4),
                duration_seconds: None,
            },
            &mut scratch,
        )
        .unwrap();
    }
    Io {
        owner: Runtime::new(cat, HostMedia::new(root_for(image))),
        responses: responses
            .iter()
            .map(|r| match r {
                Transfer::Disconnect => Transfer::Disconnect,
                Transfer::Short => Transfer::Short,
                Transfer::Complete => Transfer::Complete,
            })
            .collect(),
        attempts: std::vec::Vec::new(),
        refused: std::vec::Vec::new(),
        scratch,
    }
}
#[test]
fn failed_first_episode_does_not_block_later_queued_audio() {
    // Regression (t-110): production traversal advances after failure; recovery retains the failed job.
    block_on(async {
        let image = Image::new();
        let mut io = io(&image, &[Transfer::Disconnect, Transfer::Complete]);
        let mut after = None;
        assert_eq!(download_one(&mut io, &mut after).await, Err(Error::Network));
        io.command(Command::Abort).await.unwrap();
        assert_eq!(download_one(&mut io, &mut after).await, Ok(true));
        assert_eq!(io.attempts, [1, 2]);
        assert_eq!(download_one(&mut io, &mut after).await, Ok(false));
        assert_eq!(after, None);
        drop(io);
        let mut cat = image.reopen();
        let mut scratch = [0; MAX_RECORD_BYTES];
        assert_eq!(
            cat.get(EpisodeId(1), &mut scratch)
                .unwrap()
                .unwrap()
                .state
                .audio,
            AudioState::Queued
        );
        assert_eq!(
            cat.get(EpisodeId(2), &mut scratch)
                .unwrap()
                .unwrap()
                .state
                .audio,
            AudioState::Available
        );
    });
}
#[test]
fn download_one_policy_refused_enclosure_skips_to_next_episode() {
    // Regression (t-222): an enclosure the policy refuses was started, failed
    // as Protocol and raised the backoff that delays healthy episodes.
    block_on(async {
        let image = Image::new();
        let refused = "https://unknown.example/a.mp3";
        let mut io = io_with(&image, [refused, MEDIA], &[Transfer::Complete]);
        let mut after = None;
        assert_eq!(download_one(&mut io, &mut after).await, Ok(true));
        assert_eq!(io.attempts, [2]);
        assert_eq!(io.refused, [(1, refused.into())]);
        assert_eq!(download_one(&mut io, &mut after).await, Ok(false));
        assert_eq!(io.refused.len(), 1);
        drop(io);
        let mut cat = image.reopen();
        assert_eq!(
            cat.get(EpisodeId(1), &mut [0; MAX_RECORD_BYTES])
                .unwrap()
                .unwrap()
                .state
                .audio,
            AudioState::Queued
        );
    });
}
#[test]
fn short_framed_body_is_not_reported_as_success() {
    // Regression (t-110): RetryLater must reach the worker's backoff path, not its success loop.
    block_on(async {
        let image = Image::new();
        let mut io = io(&image, &[Transfer::Short]);
        assert_eq!(download_one(&mut io, &mut None).await, Err(Error::Network));
        drop(io);
        let mut cat = image.reopen();
        assert_eq!(
            cat.get(EpisodeId(1), &mut [0; MAX_RECORD_BYTES])
                .unwrap()
                .unwrap()
                .state
                .audio,
            AudioState::Queued
        );
    });
}
#[test]
fn stop_drops_the_pending_operation_in_the_production_cancellation_seam() {
    // Regression (t-110): stop must release a pending operation rather than leave it running.
    use std::cell::Cell;
    struct Guard<'a>(&'a Cell<bool>);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let dropped = Cell::new(false);
    let operation = async {
        let _guard = Guard(&dropped);
        futures::future::pending::<Result<(), Error>>().await
    };
    assert_eq!(
        block_on(cancellable(operation, futures::future::ready(()))),
        Err(Error::Stopped)
    );
    assert!(dropped.get());
}
#[test]
fn one_shutdown_deadline_spans_network_stop_and_pending_final_flush() {
    // Regression (t-110): finishing stop does not grant flush a second time budget or acknowledge pending writes.
    use futures::{channel::oneshot, future::join};
    use std::cell::Cell;
    let flush_started = Cell::new(false);
    let flush_dropped = Cell::new(false);
    struct Guard<'a>(&'a Cell<bool>);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }
    let (stopped, stop_ack) = oneshot::channel::<()>();
    let (expired, deadline) = oneshot::channel::<()>();
    let flush = async {
        flush_started.set(true);
        let _guard = Guard(&flush_dropped);
        futures::future::pending::<()>().await;
    };
    let result = block_on(join(
        shutdown(
            async {
                let _ = stop_ack.await;
            },
            flush,
            async {
                let _ = deadline.await;
            },
        ),
        async {
            let _ = stopped.send(());
            embassy_futures::yield_now().await;
            let _ = expired.send(());
        },
    ))
    .0;
    assert!(!result);
    assert!(flush_started.get());
    assert!(flush_dropped.get());
}
#[test]
fn shutdown_reports_success_only_after_both_acknowledgments() {
    // Regression (t-110): the final-flush acknowledgment is required, not just network termination.
    use std::cell::Cell;
    let flushed = Cell::new(false);
    assert!(block_on(shutdown(
        async {},
        async {
            flushed.set(true);
        },
        futures::future::pending()
    )));
    assert!(flushed.get());
}

// Regression (t-133): each podcast request makes at most one commit, so the
// worker repeats `DownloadStart` while the owner answers `Pending`.
#[test]
fn download_start_is_repeated_while_pending() {
    struct Scripted {
        replies: VecDeque<Reply>,
        starts: usize,
    }
    impl DownloadIo for Scripted {
        async fn command(&mut self, command: Command) -> Result<Reply, Error> {
            if let Command::DownloadStart(_) = command {
                self.starts += 1;
            }
            self.replies.pop_front().ok_or(Error::Protocol)
        }
        async fn transfer(&mut self, _: &str) -> Result<(), Error> {
            Ok(())
        }
        fn refused(&mut self, _: EpisodeId, _: &str, _: crate::network_policy::Error) {
            unreachable!("the scripted enclosure is allowed")
        }
    }
    let job = crate::download::DownloadJob {
        id: EpisodeId(7),
        enclosure: MEDIA.try_into().unwrap(),
        expected_bytes: None,
    };
    let mut io = Scripted {
        replies: VecDeque::from([
            Reply::Job {
                job: Some(job),
                after: None,
                done: false,
            },
            Reply::Pending,
            Reply::Pending,
            Reply::Ready,
            Reply::Downloaded(crate::download::DownloadOutcome::Complete),
        ]),
        starts: 0,
    };
    let mut after = None;
    assert_eq!(block_on(download_one(&mut io, &mut after)), Ok(true));
    assert_eq!(io.starts, 3);
    assert!(io.replies.is_empty());
}

/// Answers every start with `Pending`, counting the requests.
struct Stuck {
    starts: u32,
}
impl DownloadIo for Stuck {
    async fn command(&mut self, command: Command) -> Result<Reply, Error> {
        Ok(match command {
            Command::NextJob(_) => Reply::Job {
                job: Some(crate::download::DownloadJob {
                    id: EpisodeId(1),
                    enclosure: MEDIA.try_into().unwrap(),
                    expected_bytes: None,
                }),
                after: None,
                done: false,
            },
            _ => {
                self.starts += 1;
                Reply::Pending
            }
        })
    }
    async fn transfer(&mut self, _: &str) -> Result<(), Error> {
        unreachable!("a stuck start never transfers")
    }
    fn refused(&mut self, _: EpisodeId, _: &str, _: crate::network_policy::Error) {
        unreachable!("the stuck enclosure is allowed")
    }
}

#[test]
fn download_start_that_never_progresses_stops_at_the_step_bound() {
    // Regression (t-150): `Pending` forever must not spin the network task.
    let mut io = Stuck { starts: 0 };
    let result = block_on(download_one(&mut io, &mut None));
    assert_eq!(result, Err(Error::Protocol));
    assert_eq!(io.starts, MAX_PENDING_STEPS + 1);
}

// Regression (t-463): a long run of read episodes ends a reply without a
// job; the worker resumes from its cursor instead of ending the pass.
#[test]
fn download_one_loops_on_a_bounded_reply() {
    use crate::runtime::JobCursor;
    struct Bounded {
        replies: VecDeque<Reply>,
        asked: std::vec::Vec<Option<JobCursor>>,
    }
    impl DownloadIo for Bounded {
        async fn command(&mut self, command: Command) -> Result<Reply, Error> {
            if let Command::NextJob(after) = command {
                self.asked.push(after);
            }
            self.replies.pop_front().ok_or(Error::Protocol)
        }
        async fn transfer(&mut self, _: &str) -> Result<(), Error> {
            Ok(())
        }
        fn refused(&mut self, _: EpisodeId, _: &str, _: crate::network_policy::Error) {
            unreachable!("the enclosure is allowed")
        }
    }
    let cursor = |taken| JobCursor {
        show: SubscriptionId(1),
        below: None,
        taken,
    };
    let job = crate::download::DownloadJob {
        id: EpisodeId(7),
        enclosure: MEDIA.try_into().unwrap(),
        expected_bytes: None,
    };
    let mut io = Bounded {
        replies: VecDeque::from([
            Reply::Job {
                job: None,
                after: Some(cursor(0)),
                done: false,
            },
            Reply::Job {
                job: Some(job),
                after: Some(cursor(1)),
                done: false,
            },
            Reply::Ready,
            Reply::Downloaded(crate::download::DownloadOutcome::Complete),
        ]),
        asked: std::vec::Vec::new(),
    };
    let mut after = None;
    assert_eq!(block_on(download_one(&mut io, &mut after)), Ok(true));
    assert_eq!(io.asked, [None, Some(cursor(0))]);
    assert_eq!(after, Some(cursor(1)));
}
