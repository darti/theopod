use speculoos::prelude::*;

use crate::wake::{RAMP_SECONDS, RAMP_START_PERCENT, WakeChoice, WakeEntry, pick, ramp_volume};

fn entry(id: u32, played: bool, downloaded: bool) -> WakeEntry {
    WakeEntry {
        id,
        played,
        downloaded,
    }
}

#[test]
fn pick_empty_playlist_is_tone() {
    assert_that!(pick(&[], None)).is_equal_to(WakeChoice::Tone);
}

#[test]
fn pick_without_cursor_starts_at_first_unplayed() {
    let list = [
        entry(1, true, true),
        entry(2, false, true),
        entry(3, false, true),
    ];
    assert_that!(pick(&list, None)).is_equal_to(WakeChoice::Episode(2));
}

#[test]
fn pick_starts_after_last_played() {
    let list = [
        entry(1, false, true),
        entry(2, false, true),
        entry(3, false, true),
    ];
    assert_that!(pick(&list, Some(1))).is_equal_to(WakeChoice::Episode(2));
}

#[test]
fn pick_wraps_past_the_end() {
    let list = [
        entry(1, false, true),
        entry(2, false, true),
        entry(3, false, true),
    ];
    assert_that!(pick(&list, Some(3))).is_equal_to(WakeChoice::Episode(1));
}

#[test]
fn pick_skips_played_and_not_downloaded() {
    let list = [
        entry(1, true, true),
        entry(2, false, false),
        entry(3, false, true),
    ];
    assert_that!(pick(&list, None)).is_equal_to(WakeChoice::Episode(3));
}

#[test]
fn pick_all_played_replays_next_downloaded() {
    let list = [
        entry(1, true, true),
        entry(2, true, false),
        entry(3, true, true),
    ];
    assert_that!(pick(&list, Some(1))).is_equal_to(WakeChoice::Episode(3));
}

#[test]
fn pick_nothing_downloaded_is_tone() {
    let list = [entry(1, false, false), entry(2, true, false)];
    assert_that!(pick(&list, None)).is_equal_to(WakeChoice::Tone);
}

#[test]
fn pick_unknown_cursor_starts_at_first() {
    let list = [entry(1, false, true), entry(2, false, true)];
    assert_that!(pick(&list, Some(99))).is_equal_to(WakeChoice::Episode(1));
}

#[test]
fn pick_single_entry_cursor_on_it_replays_it() {
    let list = [entry(1, false, true)];
    assert_that!(pick(&list, Some(1))).is_equal_to(WakeChoice::Episode(1));
}

#[test]
fn ramp_starts_low_and_reaches_target() {
    assert_that!(ramp_volume(80, 0)).is_equal_to(RAMP_START_PERCENT);
    assert_that!(ramp_volume(80, RAMP_SECONDS)).is_equal_to(80);
    assert_that!(ramp_volume(80, u32::MAX)).is_equal_to(80);
}

#[test]
fn ramp_rises_monotonically() {
    let mut previous = 0;
    for s in 0..=RAMP_SECONDS {
        let v = ramp_volume(100, s);
        assert_that!(v).is_greater_than_or_equal_to(previous);
        previous = v;
    }
    assert_that!(ramp_volume(100, RAMP_SECONDS / 2)).is_equal_to(55);
}

#[test]
fn ramp_target_below_start_stays_at_target() {
    assert_that!(ramp_volume(5, 0)).is_equal_to(5);
    assert_that!(ramp_volume(5, 10)).is_equal_to(5);
}

#[test]
fn ramp_clamps_target_to_100() {
    assert_that!(ramp_volume(200, RAMP_SECONDS)).is_equal_to(100);
}

#[test]
fn pick_rotation_prefers_after_the_cursor() {
    let list = [
        entry(1, false, true),
        entry(2, true, true),
        entry(3, false, true),
    ];
    assert_that!(pick(&list, Some(1))).is_equal_to(WakeChoice::Episode(3));
}

#[test]
fn pick_cursor_on_an_empty_playlist_is_tone() {
    assert_that!(pick(&[], Some(4))).is_equal_to(WakeChoice::Tone);
}

#[test]
fn pick_all_played_cursor_at_the_end_wraps_to_first() {
    let list = [
        entry(1, true, true),
        entry(2, true, false),
        entry(3, true, true),
    ];
    assert_that!(pick(&list, Some(3))).is_equal_to(WakeChoice::Episode(1));
}

#[test]
fn pick_full_playlist_wraps_to_the_entry_before_the_cursor() {
    let list: [WakeEntry; 50] = core::array::from_fn(|i| {
        let id = u32::try_from(i).unwrap_or(u32::MAX);
        entry(id, id != 9, true)
    });
    assert_that!(pick(&list, Some(10))).is_equal_to(WakeChoice::Episode(9));
}

#[test]
fn ramp_exact_values_near_the_ends() {
    assert_that!(ramp_volume(100, RAMP_SECONDS - 1)).is_equal_to(97);
    assert_that!(ramp_volume(11, 15)).is_equal_to(10);
    assert_that!(ramp_volume(0, 0)).is_equal_to(0);
    assert_that!(ramp_volume(RAMP_START_PERCENT, 5)).is_equal_to(RAMP_START_PERCENT);
}
