use super::super::{Backend, Playback, Scenario};
use speculoos::prelude::*;

const SHOW_ONE: u32 = 1;
const SHOW_TWO: u32 = 2;
/// Show 1, downloaded and unplayed.
const FRESH: u32 = 101;
/// Show 2.
const OTHER: u32 = 201;

#[test]
fn backend_unfollow_removes_the_show_and_its_episodes() {
    let mut b = Backend::new(Scenario::Normal);
    b.unfollow(SHOW_ONE);
    assert_that!(b.shows().iter().any(|s| s.id == SHOW_ONE)).is_false();
    assert_that!(b.episode(FRESH)).is_none();
    assert_that!(b.episode(OTHER)).is_some();
    assert_that!(b.unplayed(SHOW_ONE)).is_equal_to(0);
}

#[test]
fn backend_unfollow_playing_show_stops_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.unfollow(SHOW_ONE);
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_unfollow_paused_show_stops_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.pause();
    b.unfollow(SHOW_ONE);
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_unfollow_other_show_keeps_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.unfollow(SHOW_TWO);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(b.now_playing().map(|e| e.id)).is_equal_to(Some(FRESH));
}

#[test]
fn backend_unfollow_selected_show_clears_the_selection() {
    let mut b = Backend::new(Scenario::Normal);
    b.select_show(SHOW_ONE);
    b.select_year(Some(2026));
    b.unfollow(SHOW_ONE);
    assert_that!(b.selected_show()).is_none();
    assert_that!(b.selected_year()).is_none();
    assert_that!(b.episodes_of_selected()).is_empty();
}

#[test]
fn backend_unfollow_other_show_keeps_the_selection() {
    let mut b = Backend::new(Scenario::Normal);
    b.select_show(SHOW_TWO);
    b.unfollow(SHOW_ONE);
    assert_that!(b.selected_show()).is_equal_to(Some(SHOW_TWO));
}

#[test]
fn backend_unfollow_drops_the_show_from_the_wake_playlist() {
    let mut b = Backend::new(Scenario::Normal);
    b.wake_add(FRESH);
    b.wake_add(OTHER);
    b.unfollow(SHOW_ONE);
    let playlist = b.alarm().playlist().to_vec();
    assert_that!(playlist).does_not_contain(FRESH);
    assert_that!(playlist).contains(OTHER);
    assert_that!(playlist.iter().all(|&id| b.episode(id).is_some())).is_true();
}

#[test]
fn backend_unfollow_unknown_show_changes_nothing() {
    let mut b = Backend::new(Scenario::Normal);
    let shows = b.shows().to_vec();
    b.unfollow(999);
    assert_that!(b.shows().to_vec()).is_equal_to(shows);
    assert_that!(b.episode(FRESH)).is_some();
}
