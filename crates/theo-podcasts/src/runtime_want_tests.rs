//! `Want` puts an episode the listener asked for next in line (t-463).
use super::jobs_tests::{Owner, W, mark_read, newest, next, pass, setup};
use super::*;
use futures::executor::block_on;
use std::vec::Vec;

pub(super) async fn want(owner: &mut Owner, id: EpisodeId) -> Reply {
    let mut scratch = [0; MAX_RECORD_BYTES];
    owner.handle(Command::Want(id), &mut scratch).await.unwrap()
}

fn state(owner: &mut Owner, id: EpisodeId) -> EpisodeState {
    let mut scratch = [0; MAX_RECORD_BYTES];
    owner
        .catalogue
        .get(id, &mut scratch)
        .unwrap()
        .unwrap()
        .state
}

/// Repeat `command` while the owner answers `Pending`.
async fn settle(owner: &mut Owner, command: impl Fn() -> Command) -> Reply {
    let mut scratch = [0; MAX_RECORD_BYTES];
    loop {
        match owner.handle(command(), &mut scratch).await.unwrap() {
            Reply::Pending => (),
            reply => return reply,
        }
    }
}

/// Start `id`'s download, write 4 of its 8 bytes, then fail: a kept partial.
pub(super) async fn keep_partial(owner: &mut Owner, id: EpisodeId) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let episode = owner.catalogue.get(id, &mut scratch).unwrap().unwrap();
    let job = crate::download::DownloadJob::from_episode(episode).unwrap();
    let start = settle(owner, || Command::DownloadStart(job.clone())).await;
    assert!(matches!(start, Reply::Ready), "{}", start.name());
    let range = owner
        .handle(Command::DownloadRange, &mut scratch)
        .await
        .unwrap();
    assert!(
        matches!(range, Reply::Range { from: 0, .. }),
        "{}",
        range.name()
    );
    owner
        .handle(
            Command::DownloadHeaders {
                status: 200,
                length: Some(8),
                range: None,
                etag: "\"v1\"".try_into().unwrap(),
                modified: Default::default(),
            },
            &mut scratch,
        )
        .await
        .unwrap();
    settle(owner, || {
        Command::DownloadChunk(crate::test_support::audio_chunk(b"1234"))
    })
    .await;
    owner.handle(Command::Abort, &mut scratch).await.unwrap();
}

// Regression (t-463): an old episode could not be downloaded.
#[test]
fn want_moves_an_old_episode_ahead_of_the_window() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        assert!(matches!(want(&mut owner, ids[0]).await, Reply::Done));
        let mut offered = Vec::from([ids[0]]);
        offered.extend(newest(ids, W));
        assert_eq!(pass(&mut owner).await, offered);
    });
}

#[test]
fn want_of_missing_queues_it() {
    block_on(async {
        let (s, mut owner) = setup(&[2]);
        let id = s.episodes[0][0];
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .catalogue
            .transition_audio(id, AudioState::Missing, &mut scratch)
            .unwrap();
        assert!(matches!(want(&mut owner, id).await, Reply::Done));
        assert_eq!(state(&mut owner, id).audio, AudioState::Queued);
        assert_eq!(next(&mut owner, None).await.0, Some(id));
    });
}

#[derive(Debug, Clone, Copy)]
enum Case {
    Available,
    Read,
    Unknown,
    RemovedShow,
    ErasingShow,
    Reclaimed,
}

#[test]
fn want_rejected_cases_change_nothing() {
    for case in [
        Case::Available,
        Case::Read,
        Case::Unknown,
        Case::RemovedShow,
        Case::ErasingShow,
        Case::Reclaimed,
    ] {
        rejected(case);
    }
}

fn rejected(case: Case) {
    block_on(async {
        let (s, mut owner) = setup(&[3, 2]);
        let mut scratch = [0; MAX_RECORD_BYTES];
        let id = s.episodes[0][0];
        let cat = &mut owner.catalogue;
        let target = match case {
            Case::Available => {
                cat.transition_audio(id, AudioState::Downloading, &mut scratch)
                    .unwrap();
                cat.transition_audio(id, AudioState::Available, &mut scratch)
                    .unwrap();
                id
            }
            Case::Read => {
                cat.mark_read(id, &mut scratch).unwrap();
                id
            }
            Case::Unknown => EpisodeId(999),
            Case::RemovedShow => {
                cat.unfollow(s.shows[0]).unwrap();
                id
            }
            Case::ErasingShow => {
                cat.erase_all().unwrap();
                id
            }
            Case::Reclaimed => {
                for state in [AudioState::Downloading, AudioState::Available] {
                    cat.transition_audio(id, state, &mut scratch).unwrap();
                }
                cat.mark_read(id, &mut scratch).unwrap();
                for state in [AudioState::Deleting, AudioState::Reclaimed] {
                    cat.transition_audio(id, state, &mut scratch).unwrap();
                }
                id
            }
        };
        let before = owner
            .catalogue
            .get(target, &mut scratch)
            .unwrap()
            .map(|e| e.state);
        let first = next(&mut owner, None).await;
        assert!(
            matches!(want(&mut owner, target).await, Reply::Rejected),
            "{case:?}"
        );
        let after = owner
            .catalogue
            .get(target, &mut scratch)
            .unwrap()
            .map(|e| e.state);
        assert_eq!(before, after, "{case:?}");
        // Nothing wanted: the next job is the window's, as before.
        assert_eq!(next(&mut owner, None).await, first, "{case:?}");
    });
}

#[test]
fn want_of_downloading_is_done_without_change() {
    block_on(async {
        let (s, mut owner) = setup(&[3]);
        let id = s.episodes[0][0];
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .catalogue
            .transition_audio(id, AudioState::Downloading, &mut scratch)
            .unwrap();
        assert!(matches!(want(&mut owner, id).await, Reply::Done));
        assert_eq!(state(&mut owner, id).audio, AudioState::Downloading);
        assert_eq!(next(&mut owner, None).await.0, Some(s.episodes[0][2]));
    });
}

#[test]
fn want_is_offered_once() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let ids = &s.episodes[0];
        want(&mut owner, ids[0]).await;
        // Offered, then its download fails: it stays queued.
        assert_eq!(next(&mut owner, None).await.0, Some(ids[0]));
        assert_eq!(next(&mut owner, None).await.0, Some(ids[7]));
    });
}

#[test]
fn want_skipped_by_admission_is_not_reoffered() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let ids = &s.episodes[0];
        want(&mut owner, ids[0]).await;
        // An erase begins: admission will skip the wanted episode.
        owner.catalogue.erase_all().unwrap();
        let (job, _, _) = next(&mut owner, None).await;
        assert_eq!(job, Some(ids[0]));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let episode = owner.catalogue.get(ids[0], &mut scratch).unwrap().unwrap();
        let job = crate::download::DownloadJob::from_episode(episode).unwrap();
        let start = settle(&mut owner, || Command::DownloadStart(job.clone())).await;
        assert!(
            matches!(start, Reply::Downloaded(DownloadOutcome::RetryLater)),
            "{}",
            start.name()
        );
        assert_ne!(next(&mut owner, None).await.0, Some(ids[0]));
    });
}

// Regression (t-463): a second tap during a long download dropped the
// first one; taps queue in order.
#[test]
fn want_after_want_queues_both() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let ids = &s.episodes[0];
        want(&mut owner, ids[0]).await;
        want(&mut owner, ids[1]).await;
        want(&mut owner, ids[0]).await;
        assert_eq!(next(&mut owner, None).await.0, Some(ids[0]));
        assert_eq!(next(&mut owner, None).await.0, Some(ids[1]));
        assert_eq!(next(&mut owner, None).await.0, Some(ids[7]));
    });
}

#[test]
fn want_beyond_capacity_drops_the_oldest() {
    block_on(async {
        let (s, mut owner) = setup(&[MAX_WANTED as u64 + 6]);
        let ids = &s.episodes[0];
        for &id in &ids[..=MAX_WANTED] {
            want(&mut owner, id).await;
        }
        for &id in &ids[1..=MAX_WANTED] {
            assert_eq!(next(&mut owner, None).await.0, Some(id));
        }
        assert_eq!(next(&mut owner, None).await.0, ids.last().copied());
    });
}

#[test]
fn kept_partial_comes_before_wanted() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let ids = &s.episodes[0];
        keep_partial(&mut owner, ids[7]).await;
        want(&mut owner, ids[0]).await;
        assert_eq!(next(&mut owner, None).await.0, Some(ids[7]));
        // The kept partial is offered until it is resumed; resume it.
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .resume
            .discard(&mut owner.catalogue, &mut owner.media, &mut scratch)
            .await
            .unwrap();
        assert_eq!(next(&mut owner, None).await.0, Some(ids[0]));
    });
}

#[test]
fn want_of_the_kept_partial_resumes_it() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let id = s.episodes[0][0];
        keep_partial(&mut owner, id).await;
        assert!(matches!(want(&mut owner, id).await, Reply::Done));
        assert!(owner.wanted.is_empty());
        assert_eq!(next(&mut owner, None).await.0, Some(id));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let episode = owner.catalogue.get(id, &mut scratch).unwrap().unwrap();
        let job = crate::download::DownloadJob::from_episode(episode).unwrap();
        settle(&mut owner, || Command::DownloadStart(job.clone())).await;
        let Reply::Range { from, .. } = owner
            .handle(Command::DownloadRange, &mut scratch)
            .await
            .unwrap()
        else {
            panic!("a range")
        };
        assert_eq!(from, 4, "the kept bytes are kept");
    });
}

#[test]
fn want_then_mark_read_clears_it() {
    block_on(async {
        let (s, mut owner) = setup(&[8]);
        let ids = &s.episodes[0];
        want(&mut owner, ids[0]).await;
        mark_read(&mut owner, ids[0]).await;
        assert!(owner.wanted.is_empty());
        assert_eq!(next(&mut owner, None).await.0, Some(ids[7]));
    });
}
