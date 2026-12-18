use super::super::{Backend, Download, EraseStatus, Network, Playback, Scenario};
use super::ERASE_SECONDS;
use core::time::Duration;
use speculoos::prelude::*;

/// Show 1, downloaded and unplayed.
const FRESH: u32 = 101;
/// Show 1, downloading at 10 %; fails at 40 % under `DownloadFailure`.
const BUSY: u32 = 103;

#[test]
fn backend_erase_all_marks_every_episode_read_and_queued() {
    let mut b = Backend::new(Scenario::Normal);
    b.erase_all();
    for e in &b.episodes {
        assert_that!(e.played).is_true();
        assert_that!(e.download).is_equal_to(Download::Queued);
    }
    assert_that!(b.unplayed(1)).is_equal_to(0);
}

#[test]
fn backend_erase_all_keeps_a_failed_download_failed() {
    let mut b = Backend::new(Scenario::DownloadFailure);
    b.tick(Duration::from_secs(60));
    assert_that!(b.episode(BUSY).map(|e| e.download)).is_equal_to(Some(Download::Failed));
    b.erase_all();
    let busy = b.episode(BUSY);
    assert_that!(busy.map(|e| e.download)).is_equal_to(Some(Download::Failed));
    assert_that!(busy.map(|e| e.played)).is_equal_to(Some(true));
}

#[test]
fn backend_erase_all_stops_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.erase_all();
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_erase_all_stops_paused_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.pause();
    b.erase_all();
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_erase_all_keeps_shows_positions_and_wake_playlist() {
    let mut b = Backend::new(Scenario::Normal);
    let shows: Vec<_> = b.shows().iter().map(|s| s.id).collect();
    let positions: Vec<_> = b.episodes.iter().map(|e| (e.id, e.position_s)).collect();
    let wake: Vec<_> = b.wake_playlist().iter().map(|e| e.id).collect();
    b.erase_all();
    assert_that!(b.shows().iter().map(|s| s.id).collect::<Vec<_>>()).is_equal_to(shows);
    assert_that!(
        b.episodes
            .iter()
            .map(|e| (e.id, e.position_s))
            .collect::<Vec<_>>()
    )
    .is_equal_to(positions);
    assert_that!(b.wake_playlist().iter().map(|e| e.id).collect::<Vec<_>>()).is_equal_to(wake);
}

#[test]
fn backend_erase_all_downloads_nothing_afterwards() {
    let mut b = Backend::new(Scenario::Normal);
    b.erase_all();
    b.tick(Duration::from_secs(600));
    assert_that!(b.network()).is_equal_to(Network::Online);
    for e in &b.episodes {
        assert_that!(e.download).is_equal_to(Download::Queued);
    }
}

#[test]
fn backend_erase_status_idle_before_any_erase() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Idle);
    b.tick(Duration::from_secs(10));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Idle);
}

#[test]
fn backend_erase_status_runs_a_few_seconds_then_idles() {
    let mut b = Backend::new(Scenario::Normal);
    b.erase_all();
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Erasing);
    b.tick(Duration::from_secs(ERASE_SECONDS - 1));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Erasing);
    b.tick(Duration::from_secs(1));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Idle);
}

#[test]
fn backend_erase_all_again_restarts_the_erase() {
    let mut b = Backend::new(Scenario::Normal);
    b.erase_all();
    b.tick(Duration::from_secs(ERASE_SECONDS - 1));
    b.erase_all();
    b.tick(Duration::from_secs(ERASE_SECONDS - 1));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Erasing);
    b.tick(Duration::from_secs(1));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Idle);
}

#[test]
fn backend_erase_all_without_a_card_fails_and_erases_nothing() {
    let mut b = Backend::new(Scenario::NoCard);
    let before: Vec<_> = b.episodes.iter().map(|e| (e.played, e.download)).collect();
    b.erase_all();
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Failed);
    let after: Vec<_> = b.episodes.iter().map(|e| (e.played, e.download)).collect();
    assert_that!(after).is_equal_to(before);
    b.tick(Duration::from_secs(60));
    assert_that!(b.erase_status()).is_equal_to(EraseStatus::Failed);
}
