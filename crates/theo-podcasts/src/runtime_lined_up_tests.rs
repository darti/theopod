//! `LinedUp` names the episodes the download loop will take, `EpisodeState`
//! one episode's state (t-474).
use super::jobs_tests::{Owner, W, mark_read, newest, setup};
use super::want_tests::{keep_partial, want};
use super::*;
use futures::executor::block_on;
use std::vec::Vec;

async fn lined_up(owner: &mut Owner, show: SubscriptionId) -> Vec<EpisodeId> {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let Reply::LinedUp(ids) = owner
        .handle(Command::LinedUp(show), &mut scratch)
        .await
        .unwrap()
    else {
        panic!("LinedUp answers LinedUp");
    };
    ids.into_iter().collect()
}

async fn episode_state(owner: &mut Owner, id: EpisodeId) -> Option<Heading> {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let Reply::EpisodeState(state) = owner
        .handle(Command::EpisodeState(id), &mut scratch)
        .await
        .unwrap()
    else {
        panic!("EpisodeState answers EpisodeState");
    };
    state
}

#[test]
fn lined_up_more_unread_lists_the_window_newest() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        assert_eq!(lined_up(&mut owner, s.shows[0]).await, newest(ids, W));
    });
}

#[test]
fn lined_up_read_episode_moves_the_window_down() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        mark_read(&mut owner, ids[W + 2]).await;
        assert_eq!(
            lined_up(&mut owner, s.shows[0]).await,
            newest(&ids[..W + 2], W)
        );
    });
}

// Regression (t-474): a tapped episode outside the window read as off the
// pod while it was next in line.
#[test]
fn lined_up_wanted_episode_is_listed() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        assert!(matches!(want(&mut owner, ids[0]).await, Reply::Done));
        let listed = lined_up(&mut owner, s.shows[0]).await;
        assert!(listed.contains(&ids[0]), "{listed:?}");
        assert_eq!(listed.len(), W + 1);
    });
}

#[test]
fn lined_up_kept_partial_is_listed() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let ids = &s.episodes[0];
        keep_partial(&mut owner, ids[1]).await;
        assert!(lined_up(&mut owner, s.shows[0]).await.contains(&ids[1]));
    });
}

#[test]
fn lined_up_walks_past_max_visited_read_keys() {
    block_on(async {
        let (s, mut owner) = setup(&[40]);
        let ids = &s.episodes[0];
        for &id in ids.iter().rev().take(MAX_VISITED + 3) {
            mark_read(&mut owner, id).await;
        }
        let unread = &ids[..ids.len() - (MAX_VISITED + 3)];
        assert_eq!(lined_up(&mut owner, s.shows[0]).await, newest(unread, W));
    });
}

#[test]
fn lined_up_other_show_window_is_not_listed() {
    block_on(async {
        let (s, mut owner) = setup(&[2, 3]);
        assert_eq!(
            lined_up(&mut owner, s.shows[0]).await,
            newest(&s.episodes[0], 2)
        );
    });
}

#[test]
fn episode_state_unknown_is_none() {
    block_on(async {
        let (_s, mut owner) = setup(&[1]);
        assert_eq!(episode_state(&mut owner, EpisodeId(9_999)).await, None);
    });
}

#[test]
fn episode_state_reports_read_and_audio() {
    block_on(async {
        let (s, mut owner) = setup(&[2]);
        let ids = &s.episodes[0];
        mark_read(&mut owner, ids[0]).await;
        assert_eq!(
            episode_state(&mut owner, ids[0])
                .await
                .map(|h| h.state.read),
            Some(true)
        );
        assert_eq!(
            episode_state(&mut owner, ids[1]).await,
            Some(Heading {
                state: EpisodeState {
                    read: false,
                    audio: AudioState::Queued,
                },
                lined_up: true,
            })
        );
    });
}

// Regression (t-474): a wanted episode whose download failed drops back
// outside the window; Lire waited for it forever.
#[test]
fn episode_state_off_the_window_is_not_lined_up_until_wanted() {
    block_on(async {
        let (s, mut owner) = setup(&[W as u64 + 3]);
        let oldest = s.episodes[0][0];
        let lined = |h: Option<Heading>| h.map(|h| h.lined_up);
        assert_eq!(lined(episode_state(&mut owner, oldest).await), Some(false));
        assert!(matches!(want(&mut owner, oldest).await, Reply::Done));
        assert_eq!(lined(episode_state(&mut owner, oldest).await), Some(true));
    });
}
