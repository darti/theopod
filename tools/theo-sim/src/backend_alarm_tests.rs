use std::time::Duration;

use speculoos::prelude::*;
use theo_alarm::{
    AlarmTime, LATE_GRACE_SECONDS, LocalTime, RAMP_START_PERCENT, Ring, WakeChoice, WeekId,
    Weekday, ramp_volume,
};

use crate::alarm::START;
use crate::backend::{Backend, Playback, Scenario};

/// Downloaded, partially played: first in the seed Wake playlist.
const FIRST: u32 = 102;
const SECOND: u32 = 201;
/// Downloaded, 8 min long.
const THIRD: u32 = 401;
/// Downloading at 10 %: last in the seed Wake playlist.
const BUSY: u32 = 103;
/// Not in the seed Wake playlist.
const OTHER: u32 = 301;

fn secs(b: &mut Backend, n: u64) {
    b.tick(Duration::from_secs(n));
}

fn playing(b: &Backend) -> Option<u32> {
    b.now_playing().map(|e| e.id)
}

fn ringing(b: &Backend) -> bool {
    matches!(b.alarm().clock().state(), Ring::Ringing { .. })
}

/// Tuesday 07:00, the first seeded alarm after `START`.
fn tuesday_seven() -> LocalTime {
    LocalTime::at(START.day() + 1, 7 * 60)
}

#[test]
fn clock_starts_at_start_and_follows_ticks() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.now()).is_equal_to(START);
    secs(&mut b, 61);
    assert_that!(b.now()).is_equal_to(START.plus_seconds(61));
}

#[test]
fn jump_rings_the_first_wake_episode() {
    let mut b = Backend::new(Scenario::Normal);
    b.jump_to_next_alarm();
    assert_that!(b.now()).is_equal_to(tuesday_seven());
    assert_that!(ringing(&b)).is_true();
    assert_that!(playing(&b)).is_equal_to(Some(FIRST));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn jump_after_a_ring_goes_to_the_next_day() {
    let mut b = Backend::new(Scenario::Normal);
    b.jump_to_next_alarm();
    b.jump_to_next_alarm();
    assert_that!(b.now()).is_equal_to(LocalTime::at(START.day() + 2, 7 * 60));
    assert_that!(playing(&b)).is_equal_to(Some(SECOND));
}

#[test]
fn jump_with_alarm_off_does_nothing() {
    let mut b = Backend::new(Scenario::Normal);
    b.alarm_toggle();
    b.jump_to_next_alarm();
    assert_that!(b.now()).is_equal_to(START);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
}

#[test]
fn tick_reaching_an_alarm_rings_once() {
    let mut b = Backend::new(Scenario::Normal);
    let soon = AlarmTime::from_hm(16, 1).unwrap_or(AlarmTime::MIDNIGHT);
    b.alarm_set_day_time(WeekId::A, Weekday::Monday, soon);
    secs(&mut b, 59);
    assert_that!(ringing(&b)).is_false();
    secs(&mut b, 1);
    assert_that!(ringing(&b)).is_true();
    b.alarm_stop();
    secs(&mut b, 30);
    assert_that!(ringing(&b)).is_false();
    // Not again within the late grace window either.
    secs(&mut b, u64::try_from(LATE_GRACE_SECONDS).unwrap_or(0));
    assert_that!(ringing(&b)).is_false();
}

#[test]
fn ring_while_asleep_wakes_the_pod() {
    let mut b = Backend::new(Scenario::Normal);
    let soon = AlarmTime::from_hm(16, 1).unwrap_or(AlarmTime::MIDNIGHT);
    b.alarm_set_day_time(WeekId::A, Weekday::Monday, soon);
    b.sleep();
    secs(&mut b, 60);
    assert_that!(b.asleep()).is_false();
    assert_that!(ringing(&b)).is_true();
}

#[test]
fn asleep_freezes_everything_but_clock_and_alarm() {
    let mut b = Backend::new(Scenario::Normal);
    b.sleep();
    secs(&mut b, 10);
    assert_that!(b.now()).is_equal_to(START.plus_seconds(10));
    // Frozen in its boot scan (2 s awake would have ended it).
    assert_that!(b.network()).is_equal_to(crate::backend::Network::Offline);
    assert_that!(b.wifi().view().scanning).is_true();
}

#[test]
fn ring_volume_ramps_to_the_set_volume() {
    let mut b = Backend::new(Scenario::Normal);
    let set = b.volume();
    b.ring_now();
    assert_that!(b.volume()).is_equal_to(RAMP_START_PERCENT);
    secs(&mut b, 15);
    assert_that!(b.volume()).is_equal_to(ramp_volume(set, 15));
    secs(&mut b, 15);
    assert_that!(b.volume()).is_equal_to(set);
    b.alarm_stop();
    assert_that!(b.volume()).is_equal_to(set);
}

#[test]
fn ring_volume_follows_a_change_mid_ring() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    secs(&mut b, 10);
    b.volume_down();
    let ramped = b.volume();
    b.alarm_stop();
    assert_that!(ramped).is_equal_to(ramp_volume(b.volume(), 10));
}

#[test]
fn snooze_pauses_then_rings_the_same_episode_after_five_minutes() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_snooze();
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    assert_that!(b.alarm_next()).is_equal_to(Some(START.plus_seconds(300)));
    secs(&mut b, 299);
    assert_that!(ringing(&b)).is_false();
    secs(&mut b, 1);
    assert_that!(ringing(&b)).is_true();
    assert_that!(playing(&b)).is_equal_to(Some(FIRST));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(b.volume()).is_equal_to(RAMP_START_PERCENT);
}

#[test]
fn stop_pauses_and_ends_the_ring() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_stop();
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    assert_that!(b.alarm_next()).is_equal_to(Some(tuesday_seven()));
}

#[test]
fn rings_walk_the_playlist_and_wrap() {
    let mut b = Backend::new(Scenario::Normal);
    let mut played = Vec::new();
    for _ in 0..4 {
        b.ring_now();
        played.extend(playing(&b));
        b.alarm_stop();
    }
    // BUSY is not downloaded yet: skipped, then the playlist starts over.
    assert_that!(played).is_equal_to(vec![FIRST, SECOND, THIRD, FIRST]);
}

#[test]
fn wake_next_follows_the_last_ring() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.wake_next()).is_equal_to(Some(FIRST));
    b.ring_now();
    assert_that!(b.wake_next()).is_equal_to(Some(SECOND));
}

#[test]
fn empty_library_rings_the_tone() {
    let mut b = Backend::new(Scenario::EmptyLibrary);
    b.ring_now();
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Ringing {
        since: START,
        choice: WakeChoice::Tone,
    });
    assert_that!(b.now_playing()).is_none();
    assert_that!(b.wake_next()).is_none();
}

#[test]
fn episode_end_ends_the_ring() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.seek_by(i32::MAX);
    secs(&mut b, 1);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
}

#[test]
fn playing_another_episode_ends_the_ring() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.play(OTHER);
    secs(&mut b, 1);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
}

#[test]
fn toggle_off_while_ringing_pauses() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_toggle();
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    assert_that!(b.alarm_next()).is_none();
}

#[test]
fn sleep_ends_the_ring() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.sleep();
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
}

// Regression (t-232): sleeping after a snooze cancelled the snooze.
#[test]
fn sleep_keeps_a_snooze() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_snooze();
    b.sleep();
    secs(&mut b, 300);
    assert_that!(b.asleep()).is_false();
    assert_that!(ringing(&b)).is_true();
    assert_that!(playing(&b)).is_equal_to(Some(FIRST));
}

// Regression (t-232): a paused ring stayed "ringing" with nothing playing.
#[test]
fn pausing_the_ring_ends_it() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.pause();
    secs(&mut b, 1);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
}

#[test]
fn stop_from_snooze_keeps_other_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_snooze();
    b.play(OTHER);
    b.alarm_stop();
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    secs(&mut b, 300);
    assert_that!(ringing(&b)).is_false();
}

#[test]
fn jump_while_snoozed_lands_on_the_snooze_end() {
    let mut b = Backend::new(Scenario::Normal);
    b.ring_now();
    b.alarm_snooze();
    b.jump_to_next_alarm();
    assert_that!(b.now()).is_equal_to(START.plus_seconds(300));
    assert_that!(ringing(&b)).is_true();
}

#[test]
fn jumps_skip_the_weekend() {
    let mut b = Backend::new(Scenario::Normal);
    for _ in 0..5 {
        b.jump_to_next_alarm();
    }
    // Tuesday to Friday, then Monday of the next week.
    assert_that!(b.now()).is_equal_to(LocalTime::at(START.day() + 7, 7 * 60));
}

#[test]
fn alternating_weeks_ring_week_b_then_week_a() {
    let mut b = Backend::new(Scenario::Normal);
    b.alarm_set_periodicity(theo_alarm::Periodicity::every_other_week(START, WeekId::B));
    for _ in 0..4 {
        b.jump_to_next_alarm();
    }
    // Tue-Fri of a B week at 07:30, then Monday of an A week at 07:00.
    assert_that!(b.now().minute_of_day()).is_equal_to(7 * 60 + 30);
    b.jump_to_next_alarm();
    assert_that!(b.now()).is_equal_to(LocalTime::at(START.day() + 7, 7 * 60));
}

#[test]
fn tone_ring_snoozes_and_rings_the_tone_again() {
    let mut b = Backend::new(Scenario::EmptyLibrary);
    b.ring_now();
    b.alarm_snooze();
    secs(&mut b, 300);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Ringing {
        since: START.plus_seconds(300),
        choice: WakeChoice::Tone,
    });
}

#[test]
fn wake_add_ignores_unknown_ids() {
    let mut b = Backend::new(Scenario::Normal);
    b.wake_add(9999);
    b.wake_add(OTHER);
    let ids: Vec<u32> = b.wake_playlist().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to(vec![FIRST, SECOND, THIRD, BUSY, OTHER]);
}

#[test]
fn wake_move_and_remove_reorder_the_playlist() {
    let mut b = Backend::new(Scenario::Normal);
    b.wake_move(BUSY, 0);
    b.wake_remove(SECOND);
    let ids: Vec<u32> = b.wake_playlist().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to(vec![BUSY, FIRST, THIRD]);
}

#[test]
fn scenario_switch_resets_the_alarm() {
    let mut b = Backend::new(Scenario::Normal);
    b.jump_to_next_alarm();
    b.set_scenario(Scenario::EmptyLibrary);
    assert_that!(b.now()).is_equal_to(START);
    assert_that!(b.alarm().clock().state()).is_equal_to(Ring::Idle);
    assert_that!(b.wake_playlist().is_empty()).is_true();
    assert_that!(b.wake_next()).is_none();
    assert_that!(b.alarm_next()).is_equal_to(Some(tuesday_seven()));
}

#[test]
fn wake_add_ignores_duplicates() {
    let mut b = Backend::new(Scenario::Normal);
    b.wake_add(FIRST);
    assert_that!(b.wake_playlist().len()).is_equal_to(4);
}

#[test]
fn no_wifi_since_boot_has_no_time_and_no_next_ring() {
    let b = Backend::new(Scenario::NoWifi);
    assert_that!(b.clock_synced()).is_false();
    assert_that!(b.alarm_next()).is_none();
}

#[test]
fn unsynced_clock_never_rings() {
    let mut b = Backend::new(Scenario::NoWifi);
    b.jump_to_next_alarm();
    assert_that!(ringing(&b)).is_false();
    let to_tuesday_seven = tuesday_seven().seconds() - START.seconds();
    let to_ring = u64::try_from(to_tuesday_seven).expect("the ring follows START");
    secs(&mut b, to_ring + 60);
    assert_that!(ringing(&b)).is_false();
}

#[test]
fn going_online_sets_the_time_and_the_next_ring() {
    let mut b = Backend::new(Scenario::NoWifi);
    b.set_wifi(true);
    secs(&mut b, 5);
    assert_that!(b.clock_synced()).is_true();
    assert_that!(b.alarm_next()).is_equal_to(Some(tuesday_seven()));
}

#[test]
fn going_offline_keeps_the_time() {
    let mut b = Backend::new(Scenario::Normal);
    secs(&mut b, 5);
    b.set_wifi(false);
    assert_that!(b.clock_synced()).is_true();
}

#[test]
fn low_battery_risk_starts_twelve_hours_before_the_ring() {
    let mut b = Backend::new(Scenario::LowBattery);
    let to_window = tuesday_seven().seconds() - START.seconds() - theo_alarm::RISK_WINDOW_SECONDS;
    let to_window = u64::try_from(to_window).expect("START is over 12 h before the ring");
    assert_that!(b.alarm_low_battery_risk()).is_false();
    secs(&mut b, to_window - 1);
    assert_that!(b.alarm_low_battery_risk()).is_false();
    secs(&mut b, 1);
    assert_that!(b.alarm_low_battery_risk()).is_true();
}

#[test]
fn low_battery_risk_ends_on_charging_or_alarm_off() {
    let mut b = Backend::new(Scenario::LowBattery);
    secs(&mut b, 3 * 3600);
    b.set_charging(true);
    assert_that!(b.alarm_low_battery_risk()).is_false();
    b.set_charging(false);
    b.alarm_toggle();
    assert_that!(b.alarm_low_battery_risk()).is_false();
}

#[test]
fn low_battery_without_the_time_is_no_risk() {
    let mut b = Backend::new(Scenario::NoWifi);
    let to_ring =
        u64::try_from(tuesday_seven().seconds() - START.seconds()).expect("the ring follows START");
    secs(&mut b, to_ring - 3600);
    // The battery has drained under the threshold, an hour before the ring.
    assert_that!(b.battery_percent()).is_less_than(theo_alarm::RISK_BATTERY_PERCENT);
    assert_that!(b.alarm_low_battery_risk()).is_false();
}
