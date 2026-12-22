//! Lire on an episode not downloaded yet, and the line-up (t-474).
use super::backend_tests::{download, drain, eight_queued, playing_id, secs};
use super::*;
use speculoos::prelude::*;

// Regression (t-474): Lire on an episode not downloaded did nothing; it
// downloads it next, then plays it.
#[test]
fn play_of_queued_downloads_it_next_then_plays_it() {
    let mut b = eight_queued();
    secs(&mut b, 1);
    b.play(1);
    assert_that!(b.play_pending()).is_equal_to(Some(1));
    assert_that!(playing_id(&b)).is_none();
    // Episode 8 was already downloading; 1 comes next, and plays once in.
    assert_that!(download(&b, 8)).matches(|d| matches!(d, Some(Download::Downloading(_))));
    let mut waited = 0;
    while playing_id(&b).is_none() && waited < 600 {
        secs(&mut b, 1);
        waited += 1;
    }
    assert_that!(download(&b, 1)).is_equal_to(Some(Download::Downloaded));
    assert_that!(playing_id(&b)).is_equal_to(Some(1));
    assert_that!(b.play_pending()).is_none();
    assert_that!(download(&b, 7)).is_equal_to(Some(Download::Queued));
}

#[test]
fn play_of_another_episode_cancels_the_pending_one() {
    let mut b = eight_queued();
    secs(&mut b, 1);
    b.play(1);
    drain(&mut b);
    b.play(2);
    b.play(8);
    assert_that!(b.play_pending()).is_none();
    assert_that!(playing_id(&b)).is_equal_to(Some(8));
    drain(&mut b);
    assert_that!(playing_id(&b)).is_equal_to(Some(8));
}

#[test]
fn mark_played_clears_the_pending_play() {
    let mut b = eight_queued();
    b.play(1);
    b.mark_played(1);
    assert_that!(b.play_pending()).is_none();
}

#[test]
fn play_of_a_played_episode_not_downloaded_does_nothing() {
    let mut b = eight_queued();
    b.mark_played(1);
    b.play(1);
    assert_that!(b.play_pending()).is_none();
    assert_that!(download(&b, 1)).is_equal_to(Some(Download::Queued));
}

#[test]
fn lined_up_is_the_window_and_the_wanted() {
    let mut b = eight_queued();
    let lined: Vec<bool> = (1..=8).map(|id| b.lined_up(id)).collect();
    assert_that!(lined).is_equal_to(vec![false, false, false, true, true, true, true, true]);
    b.want(1);
    assert_that!(b.lined_up(1)).is_true();
}

#[test]
fn failed_download_clears_the_pending_play() {
    let mut b = eight_queued();
    b.play(1);
    if let Some(e) = b.episodes.iter_mut().find(|e| e.id == 1) {
        e.download = Download::Failed;
    }
    secs(&mut b, 1);
    assert_that!(b.play_pending()).is_none();
}

// Regression (t-483): resuming a paused episode left Lire's wait armed, so
// the waited download, once in, cut the resumed episode off.
#[test]
fn resume_cancels_the_pending_play() {
    let mut b = eight_queued();
    drain(&mut b);
    b.play(8);
    b.pause();
    b.play(1);
    assert_that!(b.play_pending()).is_equal_to(Some(1));
    b.resume();
    assert_that!(b.play_pending()).is_none();
    drain(&mut b);
    assert_that!(playing_id(&b)).is_equal_to(Some(8));
}
