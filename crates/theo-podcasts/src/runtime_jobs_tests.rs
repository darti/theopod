//! `NextJob` walks each show's window of unread episodes (t-463).
use super::*;
use crate::{
    media_test_support::{HostMedia, root_for},
    test_support::Image,
};
use futures::executor::block_on;
use std::{format, vec::Vec};

pub(super) type Owner = Runtime<HostMedia>;

/// A show's download window, [`AUTO_DOWNLOADS`] episodes.
pub(super) const W: usize = AUTO_DOWNLOADS as usize;

fn feed(n: u64) -> std::string::String {
    format!("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-{n:012}")
}

/// A catalogue following `shows.len()` shows, show `s` holding `shows[s]`
/// unread queued episodes dated 1.. in import order.
pub(super) struct Setup {
    pub(super) image: Image,
    pub(super) shows: Vec<SubscriptionId>,
    /// Each show's episodes, oldest first.
    pub(super) episodes: Vec<Vec<EpisodeId>>,
}

pub(super) fn setup(counts: &[u64]) -> (Setup, Owner) {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut shows = Vec::new();
    let mut episodes = Vec::new();
    let mut n = 0;
    for (s, &count) in counts.iter().enumerate() {
        let show = cat.follow(&feed(s as u64 + 1)).unwrap();
        shows.push(show);
        let mut ids = Vec::new();
        for _ in 0..count {
            ids.push(add(&mut cat, show, n, Some(1_000 + n as i64), &mut scratch));
            n += 1;
        }
        episodes.push(ids);
    }
    assert!(cat.index_shows(&mut scratch).unwrap());
    let owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
    (
        Setup {
            image,
            shows,
            episodes,
        },
        owner,
    )
}

pub(super) fn add(
    cat: &mut Catalogue,
    show: SubscriptionId,
    n: u64,
    published: Option<i64>,
    scratch: &mut [u8],
) -> EpisodeId {
    let guid = format!("g{n}");
    cat.upsert(
        show,
        EpisodeMetadata {
            guid: Some(&guid),
            title: "t",
            enclosure: "https://media.radiofrance-podcast.net/audio.mp3",
            description: None,
            published,
            enclosure_bytes: None,
            duration_seconds: None,
        },
        scratch,
    )
    .unwrap()
    .id
}

/// One `NextJob` call.
pub(super) async fn next(
    owner: &mut Owner,
    after: Option<JobCursor>,
) -> (Option<EpisodeId>, Option<JobCursor>, bool) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let Reply::Job { job, after, done } = owner
        .handle(Command::NextJob(after), &mut scratch)
        .await
        .unwrap()
    else {
        panic!("expected a job reply")
    };
    (job.map(|job| job.id), after, done)
}

/// A whole pass: every offered episode, in order, nothing downloaded.
pub(super) async fn pass(owner: &mut Owner) -> Vec<EpisodeId> {
    let mut after = None;
    let mut offered = Vec::new();
    for _ in 0..1_000 {
        let (job, next_after, done) = next(owner, after).await;
        offered.extend(job);
        if done {
            return offered;
        }
        assert!(next_after != after || job.is_some(), "the cursor moves");
        after = next_after;
    }
    panic!("the pass ends")
}

pub(super) async fn mark_read(owner: &mut Owner, id: EpisodeId) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    owner
        .handle(Command::MarkRead(id), &mut scratch)
        .await
        .unwrap();
}

pub(super) fn newest(ids: &[EpisodeId], n: usize) -> Vec<EpisodeId> {
    ids.iter().rev().take(n).copied().collect()
}

// Regression (t-463): a show's whole feed was downloaded.
#[test]
fn next_job_offers_only_window_newest_unread_per_show() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        assert_eq!(pass(&mut owner).await, newest(&s.episodes[0], W));
    });
}

#[test]
fn next_job_refills_window_after_mark_read() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        pass(&mut owner).await;
        mark_read(&mut owner, ids[W + 2]).await;
        assert_eq!(pass(&mut owner).await, newest(&ids[..W + 2], W));
    });
}

#[test]
fn next_job_mark_read_mid_pass_skips_nothing() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let (first, after, _) = next(&mut owner, None).await;
        let (second, mut after2, _) = next(&mut owner, after).await;
        mark_read(&mut owner, first.unwrap()).await;
        let mut offered = Vec::from([first.unwrap(), second.unwrap()]);
        loop {
            let (job, a, done) = next(&mut owner, after2).await;
            offered.extend(job);
            if done {
                break;
            }
            after2 = a;
        }
        assert_eq!(offered, newest(&s.episodes[0], W));
    });
}

#[test]
fn next_job_new_episode_mid_pass_repeats_nothing() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let (first, mut after, _) = next(&mut owner, None).await;
        let mut scratch = [0; MAX_RECORD_BYTES];
        add(
            &mut owner.catalogue,
            s.shows[0],
            99,
            Some(9_999),
            &mut scratch,
        );
        let mut offered = Vec::from([first.unwrap()]);
        loop {
            let (job, a, done) = next(&mut owner, after).await;
            offered.extend(job);
            if done {
                break;
            }
            after = a;
        }
        let mut unique = offered.clone();
        unique.sort_by_key(|id| id.0);
        unique.dedup();
        assert_eq!(unique.len(), offered.len(), "{offered:?}");
        assert_eq!(offered, newest(&s.episodes[0], W));
    });
}

#[test]
fn next_job_walks_every_show() {
    block_on(async {
        let (s, mut owner) = setup(&[2, W as u64 + 1]);
        let mut want = newest(&s.episodes[0], W);
        want.extend(newest(&s.episodes[1], W));
        assert_eq!(pass(&mut owner).await, want);
    });
}

#[test]
fn next_job_counts_downloaded_in_window() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        let mut scratch = [0; MAX_RECORD_BYTES];
        for state in [AudioState::Downloading, AudioState::Available] {
            owner
                .catalogue
                .transition_audio(ids[W + 2], state, &mut scratch)
                .unwrap();
        }
        assert_eq!(pass(&mut owner).await, newest(&ids[..W + 2], W - 1));
    });
}

#[test]
fn next_job_failed_episode_does_not_block() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 1, 1]);
        // Nothing is downloaded: every offered episode "fails" and stays
        // queued, yet the pass goes on and the next pass offers it again.
        let mut want = newest(&s.episodes[0], W);
        want.extend(newest(&s.episodes[1], W));
        assert_eq!(pass(&mut owner).await, want);
        assert_eq!(pass(&mut owner).await, want);
    });
}

#[test]
fn next_job_whole_window_fails_moves_to_next_show() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 2, 3]);
        let offered = pass(&mut owner).await;
        assert_eq!(&offered[..W], newest(&s.episodes[0], W));
        assert_eq!(&offered[W..], newest(&s.episodes[1], W));
    });
}

#[test]
fn next_job_continues_past_visited_bound() {
    block_on(async {
        let visited = crate::catalogue::MAX_SCAN_RECORDS * 2;
        let (s, mut owner) = setup(&[visited as u64 + 2]);
        let ids = &s.episodes[0];
        for &id in &ids[2..] {
            mark_read(&mut owner, id).await;
        }
        let (job, after, done) = next(&mut owner, None).await;
        assert_eq!((job, done), (None, false));
        assert!(after.is_some());
        assert_eq!(pass(&mut owner).await, [ids[1], ids[0]]);
    });
}

#[test]
fn next_job_cursor_of_unfollowed_show_moves_on() {
    block_on(async {
        let (s, mut owner) = setup(&[3, 2]);
        let (_, after, _) = next(&mut owner, None).await;
        assert_eq!(after.unwrap().show, s.shows[0]);
        owner.catalogue.unfollow(s.shows[0]).unwrap();
        let (job, _, _) = next(&mut owner, after).await;
        assert_eq!(job, Some(s.episodes[1][1]));
    });
}

#[test]
fn next_job_without_subscriptions_is_done() {
    block_on(async {
        let (_, mut owner) = setup(&[]);
        assert_eq!(next(&mut owner, None).await, (None, None, true));
    });
}

#[test]
fn next_job_before_show_backfill_is_done() {
    block_on(async {
        let (s, owner) = setup(&[3]);
        owner.catalogue.drop_show_index();
        drop(owner);
        let cat = s.image.reopen();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&s.image)));
        assert_eq!(next(&mut owner, None).await, (None, None, true));
    });
}
