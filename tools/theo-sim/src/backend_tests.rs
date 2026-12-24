use super::*;
use speculoos::prelude::*;

const NORMAL_SHOW_ONE: u32 = 1;
/// Downloaded, 24 min, unplayed.
const FRESH: u32 = 101;
const FRESH_DURATION: u32 = 24 * 60;
/// Downloaded, partially played at 600 s.
const PARTIAL: u32 = 102;
/// Downloading at 10 %.
const BUSY: u32 = 103;
/// Queued, behind `BUSY`.
const NEXT: u32 = 104;

pub(super) fn secs(b: &mut Backend, n: u64) {
    b.tick(Duration::from_secs(n));
}

/// Boot: the fake radio scans (2 s), then joins Maison-Box (3 s).
fn online(scenario: Scenario) -> Backend {
    let mut b = Backend::new(scenario);
    secs(&mut b, 5);
    b
}

pub(super) fn download(b: &Backend, id: u32) -> Option<Download> {
    b.episode(id).map(|e| e.download)
}

fn position(b: &Backend, id: u32) -> Option<u32> {
    b.episode(id).map(|e| e.position_s)
}

pub(super) fn playing_id(b: &Backend) -> Option<u32> {
    b.now_playing().map(|e| e.id)
}

type Snapshot = (
    Scenario,
    bool,
    Vec<Show>,
    Option<u32>,
    Vec<Option<Episode>>,
    Playback,
    Option<u32>,
    u8,
    Network,
    u8,
    bool,
);

fn snapshot(b: &Backend) -> Snapshot {
    (
        b.scenario(),
        b.storage_ready(),
        b.shows().to_vec(),
        b.selected_show(),
        (0..500).map(|id| b.episode(id).cloned()).collect(),
        b.playback(),
        playing_id(b),
        b.volume(),
        b.network(),
        b.battery_percent(),
        b.charging(),
    )
}

// Time

#[test]
fn backend_tick_zero_is_noop() {
    let mut b = online(Scenario::Normal);
    let before = snapshot(&b);
    b.tick(Duration::ZERO);
    assert_that!(snapshot(&b)).is_equal_to(before);
}

#[test]
fn backend_tick_accumulates_subsecond_remainders() {
    let mut b = Backend::new(Scenario::Normal);
    for _ in 0..49 {
        b.tick(Duration::from_millis(100));
    }
    assert_that!(b.network()).is_equal_to(Network::Connecting);
    b.tick(Duration::from_millis(100));
    assert_that!(b.network()).is_equal_to(Network::Online);
}

#[test]
fn backend_large_tick_equals_many_small_ticks() {
    let mut big = Backend::new(Scenario::DownloadFailure);
    let mut small = Backend::new(Scenario::DownloadFailure);
    big.play(FRESH);
    small.play(FRESH);
    big.tick(Duration::from_secs(95));
    for _ in 0..950 {
        small.tick(Duration::from_millis(100));
    }
    assert_that!(snapshot(&big)).is_equal_to(snapshot(&small));
}

// Network

#[test]
fn backend_scans_then_connects_before_five_seconds() {
    let mut b = Backend::new(Scenario::Normal);
    let scanning = b.network();
    b.tick(Duration::from_secs(2));
    let joining = b.network();
    b.tick(Duration::from_millis(2999));
    assert_that!(scanning).is_equal_to(Network::Offline);
    assert_that!(joining).is_equal_to(Network::Connecting);
    assert_that!(b.network()).is_equal_to(Network::Connecting);
}

#[test]
fn backend_normal_connects_after_five_seconds() {
    assert_that!(online(Scenario::Normal).network()).is_equal_to(Network::Online);
}

#[test]
fn backend_no_wifi_stays_offline() {
    let mut b = Backend::new(Scenario::NoWifi);
    assert_that!(b.network()).is_equal_to(Network::Offline);
    secs(&mut b, 600);
    assert_that!(b.network()).is_equal_to(Network::Offline);
}

#[test]
fn backend_wifi_drop_goes_offline_and_back() {
    let mut b = online(Scenario::Normal);
    b.set_wifi(false);
    assert_that!(b.network()).is_equal_to(Network::Offline);
    secs(&mut b, 10);
    assert_that!(b.network()).is_equal_to(Network::Offline);
    b.set_wifi(true);
    assert_that!(b.network()).is_equal_to(Network::Offline);
    secs(&mut b, 2);
    assert_that!(b.network()).is_equal_to(Network::Connecting);
    secs(&mut b, 2);
    assert_that!(b.network()).is_equal_to(Network::Connecting);
    secs(&mut b, 1);
    assert_that!(b.network()).is_equal_to(Network::Online);
}

// Downloads

#[test]
fn backend_tick_online_advances_download_five_percent_per_second() {
    let mut b = online(Scenario::Normal);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(10)));
    secs(&mut b, 2);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(20)));
}

#[test]
fn backend_download_reaching_hundred_is_downloaded() {
    let mut b = online(Scenario::Normal);
    secs(&mut b, 17);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(95)));
    secs(&mut b, 1);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloaded));
}

#[test]
fn backend_queued_starts_when_none_downloading() {
    let mut b = online(Scenario::Normal);
    secs(&mut b, 18);
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Queued));
    secs(&mut b, 1);
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Downloading(0)));
    secs(&mut b, 1);
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Downloading(5)));
}

#[test]
fn backend_queued_played_episode_is_skipped() {
    // Regression (t-388): the sim downloaded a queued episode even once
    // played; `next_job` skips read episodes.
    let mut b = online(Scenario::Normal);
    b.mark_played(NEXT);
    secs(&mut b, 19);
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Queued));
    assert_that!(download(&b, NEXT + 1)).is_equal_to(Some(Download::Downloading(0)));
}

#[test]
fn backend_offline_tick_keeps_downloads() {
    let mut b = Backend::new(Scenario::NoWifi);
    secs(&mut b, 600);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(10)));
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Queued));
}

#[test]
fn backend_download_failure_fails_at_forty_percent() {
    let mut b = online(Scenario::DownloadFailure);
    secs(&mut b, 5);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(35)));
    secs(&mut b, 1);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Failed));
}

#[test]
fn backend_fast_tick_still_fails_at_forty_percent() {
    let mut b = Backend::new(Scenario::DownloadFailure);
    secs(&mut b, 11);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Failed));
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Queued));
}

#[test]
fn backend_failed_stays_failed_and_queue_moves_on() {
    let mut b = Backend::new(Scenario::DownloadFailure);
    secs(&mut b, 12);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Failed));
    assert_that!(download(&b, NEXT)).is_equal_to(Some(Download::Downloading(0)));
    secs(&mut b, 200);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Failed));
}

/// A backend online with one show of 8 queued episodes, ids 1..=8
/// published one month apart (8 newest).
/// The newest of [`queued_past_window`]'s episodes: 1 to 3 are older
/// than the window, `NEWEST` down to 4 fill it.
pub(super) const NEWEST: u32 = AUTO_DOWNLOADS as u32 + 3;

/// The window, newest first, from `top` down to episode 4.
pub(super) fn window_from(top: u32) -> Vec<u32> {
    (4..=top).rev().collect()
}

pub(super) fn queued_past_window() -> Backend {
    let mut b = online(Scenario::EmptyLibrary);
    b.shows.push(Show {
        id: 9,
        title: "Show".into(),
        cover_rgb: [0; 3],
    });
    for id in 1..=NEWEST {
        b.episodes.push(Episode {
            id,
            show_id: 9,
            title: format!("e{id}"),
            duration_s: 60,
            position_s: 0,
            played: false,
            download: Download::Queued,
            // Months 1 to 12, then the next year: newer as the id grows.
            published: (
                u16::try_from(2025 + (id - 1) / 12).unwrap_or(2025),
                u8::try_from((id - 1) % 12 + 1).unwrap_or(1),
            ),
        });
    }
    b
}

/// Ticks until no download runs two seconds in a row (one ends, the next
/// starts a second later); the ids started, in order.
pub(super) fn drain(b: &mut Backend) -> Vec<u32> {
    let mut started = Vec::new();
    let mut idle = false;
    for _ in 0..1_000 {
        secs(b, 1);
        let running = b
            .episodes
            .iter()
            .find(|e| matches!(e.download, Download::Downloading(_)));
        match running {
            Some(e) if !started.contains(&e.id) => started.push(e.id),
            Some(_) => {}
            None if idle => return started,
            None => {}
        }
        idle = running.is_none();
    }
    panic!("downloads end")
}

// Regression (t-463): the sim downloaded a show's whole feed.
#[test]
fn backend_downloads_only_the_window_per_show() {
    let mut b = queued_past_window();
    assert_that!(drain(&mut b)).is_equal_to(window_from(NEWEST));
    assert_that!(download(&b, 3)).is_equal_to(Some(Download::Queued));
}

#[test]
fn backend_refills_after_mark_played() {
    let mut b = queued_past_window();
    drain(&mut b);
    b.mark_played(NEWEST);
    assert_that!(drain(&mut b)).is_equal_to(vec![3]);
    assert_that!(download(&b, 2)).is_equal_to(Some(Download::Queued));
}

// Regression (t-463): an episode outside the window could not be
// downloaded; a tap starts it right after the running one.
#[test]
fn backend_download_starts_the_tapped_episode_next() {
    let mut b = queued_past_window();
    secs(&mut b, 1);
    assert_that!(download(&b, NEWEST)).is_equal_to(Some(Download::Downloading(0)));
    b.want(1);
    let mut want = vec![NEWEST, 1];
    want.extend(window_from(NEWEST - 1));
    assert_that!(drain(&mut b)).is_equal_to(want);
    assert_that!(download(&b, NEWEST)).is_equal_to(Some(Download::Downloaded));
    assert_that!(download(&b, 1)).is_equal_to(Some(Download::Downloaded));
}

// Regression (t-463): a second tap during a download dropped the first.
#[test]
fn backend_taps_download_in_order() {
    let mut b = queued_past_window();
    secs(&mut b, 1);
    b.want(1);
    b.want(2);
    b.want(1);
    let mut want = vec![NEWEST, 1, 2];
    want.extend(window_from(NEWEST - 1));
    assert_that!(drain(&mut b)).is_equal_to(want);
}

#[test]
fn backend_want_retries_a_failed_episode_and_ignores_the_rest() {
    let mut b = queued_past_window();
    b.episodes[0].download = Download::Failed;
    b.want(1);
    assert_that!(download(&b, 1)).is_equal_to(Some(Download::Queued));
    b.mark_played(2);
    b.want(2); // Played: nothing.
    b.want(99); // Unknown: nothing.
    let mut want = vec![1];
    want.extend(window_from(NEWEST));
    assert_that!(drain(&mut b)).is_equal_to(want);
    assert_that!(download(&b, 2)).is_equal_to(Some(Download::Queued));
}

// Battery

#[test]
fn backend_battery_unchanged_before_sixty_seconds() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.battery_percent()).is_equal_to(80);
    secs(&mut b, 59);
    assert_that!(b.battery_percent()).is_equal_to(80);
}

#[test]
fn backend_battery_drains_one_percent_per_minute() {
    let mut b = Backend::new(Scenario::Normal);
    secs(&mut b, 60);
    assert_that!(b.battery_percent()).is_equal_to(79);
    secs(&mut b, 120);
    assert_that!(b.battery_percent()).is_equal_to(77);
}

#[test]
fn backend_battery_floors_at_zero() {
    let mut b = Backend::new(Scenario::LowBattery);
    secs(&mut b, 60 * 10);
    assert_that!(b.battery_percent()).is_equal_to(0);
}

#[test]
fn backend_low_battery_starts_at_five() {
    assert_that!(Backend::new(Scenario::LowBattery).battery_percent()).is_equal_to(5);
}

#[test]
fn backend_charging_raises_battery_up_to_hundred() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.charging()).is_false();
    b.set_charging(true);
    assert_that!(b.charging()).is_true();
    secs(&mut b, 60);
    assert_that!(b.battery_percent()).is_equal_to(81);
    secs(&mut b, 60 * 40);
    assert_that!(b.battery_percent()).is_equal_to(100);
}

// Playback

#[test]
fn backend_play_downloaded_resumes_saved_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(PARTIAL);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(playing_id(&b)).is_equal_to(Some(PARTIAL));
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
}

#[test]
fn backend_play_not_downloaded_keeps_current_playing() {
    let mut b = Backend::new(Scenario::DownloadFailure);
    b.play(FRESH);
    secs(&mut b, 11);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Failed));
    // Failed, queued and unknown ids, then a downloading one.
    for id in [BUSY, NEXT, 999] {
        b.play(id);
        assert_that!(playing_id(&b)).is_equal_to(Some(FRESH));
        assert_that!(position(&b, FRESH)).is_equal_to(Some(11));
        assert_that!(b.playback()).is_equal_to(Playback::Playing);
    }
    let mut c = Backend::new(Scenario::Normal);
    c.play(FRESH);
    c.play(BUSY);
    assert_that!(playing_id(&c)).is_equal_to(Some(FRESH));
    assert_that!(c.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn backend_play_same_episode_is_noop() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    b.play(FRESH);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(5));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn backend_play_other_keeps_previous_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 10);
    b.play(PARTIAL);
    assert_that!(playing_id(&b)).is_equal_to(Some(PARTIAL));
    assert_that!(position(&b, FRESH)).is_equal_to(Some(10));
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
    b.play(FRESH);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(10));
}

#[test]
fn backend_play_marked_played_episode_resumes_saved_position() {
    // Regression (t-388): marking played no longer rewinds the episode.
    let mut b = Backend::new(Scenario::Normal);
    b.mark_played(PARTIAL);
    b.play(PARTIAL);
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn backend_tick_playing_advances_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 3);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(3));
}

#[test]
fn backend_end_of_episode_marks_played_and_stops() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.seek_by(i32::try_from(FRESH_DURATION).unwrap_or(0) - 5);
    secs(&mut b, 5);
    assert_that!(b.episode(FRESH).map(|e| e.played)).is_equal_to(Some(true));
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_overshooting_tick_ends_at_duration() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.seek_by(i32::try_from(FRESH_DURATION).unwrap_or(0) - 5);
    secs(&mut b, 100);
    assert_that!(b.episode(FRESH).map(|e| e.played)).is_equal_to(Some(true));
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_pause_freezes_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    b.pause();
    secs(&mut b, 10);
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(5));
    b.resume();
    secs(&mut b, 2);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(7));
}

#[test]
fn backend_pause_and_resume_when_stopped_are_noops() {
    let mut b = Backend::new(Scenario::Normal);
    b.pause();
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    b.resume();
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    b.play(FRESH);
    b.resume();
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    b.pause();
    b.pause();
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
}

// Seek

#[test]
fn backend_seek_when_stopped_is_ignored() {
    let mut b = Backend::new(Scenario::Normal);
    b.seek_by(30);
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
}

#[test]
fn backend_seek_before_start_clamps_to_zero() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    b.seek_by(-100);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn backend_seek_to_duration_minus_one_keeps_playing() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.seek_by(i32::try_from(FRESH_DURATION).unwrap_or(0) - 1);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(FRESH_DURATION - 1));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
}

#[test]
fn backend_seek_to_end_finishes_episode() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.seek_by(i32::try_from(FRESH_DURATION).unwrap_or(0));
    assert_that!(b.episode(FRESH).map(|e| e.played)).is_equal_to(Some(true));
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.now_playing()).is_none();
}

#[test]
fn backend_seek_extremes_do_not_overflow() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    b.seek_by(i32::MIN);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(0));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    b.seek_by(i32::MAX);
    assert_that!(b.playback()).is_equal_to(Playback::Stopped);
    assert_that!(b.episode(FRESH).map(|e| e.played)).is_equal_to(Some(true));
}

#[test]
fn backend_seek_while_paused_moves_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    b.pause();
    b.seek_by(30);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(30));
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
}

// Volume

#[test]
fn backend_volume_up_sequence_from_sixty_one() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.volume()).is_equal_to(61);
    let mut seen = Vec::new();
    for _ in 0..9 {
        b.volume_up();
        seen.push(b.volume());
    }
    assert_that!(seen).is_equal_to(vec![66, 71, 76, 81, 86, 91, 96, 100, 100]);
}

#[test]
fn backend_volume_down_from_hundred_is_ninety_five() {
    let mut b = Backend::new(Scenario::Normal);
    for _ in 0..8 {
        b.volume_up();
    }
    assert_that!(b.volume()).is_equal_to(100);
    b.volume_down();
    assert_that!(b.volume()).is_equal_to(95);
}

#[test]
fn backend_set_volume_clamps_to_zero_and_hundred() {
    let mut b = Backend::new(Scenario::Normal);
    let mut seen = Vec::new();
    for percent in [42, -5, 150, 0, 100] {
        b.set_volume(percent);
        seen.push(b.volume());
    }
    assert_that!(seen).is_equal_to(vec![42, 0, 100, 0, 100]);
}

#[test]
fn backend_volume_down_sequence_reaches_zero() {
    let mut b = Backend::new(Scenario::Normal);
    let mut seen = Vec::new();
    for _ in 0..14 {
        b.volume_down();
        seen.push(b.volume());
    }
    assert_that!(seen).is_equal_to(vec![56, 51, 46, 41, 36, 31, 26, 21, 16, 11, 6, 1, 0, 0]);
}

// Other

#[test]
fn backend_mark_played_updates_unplayed_count() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.unplayed(NORMAL_SHOW_ONE)).is_equal_to(5);
    b.mark_played(FRESH);
    assert_that!(b.unplayed(NORMAL_SHOW_ONE)).is_equal_to(4);
    assert_that!(b.unplayed(999)).is_equal_to(0);
}

#[test]
fn backend_mark_played_keeps_position_and_is_idempotent() {
    // Regression (t-388): the sim rewound the episode; `mark_read` only
    // sets `read`.
    let mut b = Backend::new(Scenario::Normal);
    b.mark_played(PARTIAL);
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
    b.mark_played(PARTIAL);
    b.mark_played(999);
    assert_that!(position(&b, PARTIAL)).is_equal_to(Some(600));
    assert_that!(b.episode(PARTIAL).map(|e| e.played)).is_equal_to(Some(true));
    assert_that!(b.unplayed(NORMAL_SHOW_ONE)).is_equal_to(4);
}

#[test]
fn backend_mark_played_on_playing_keeps_playing() {
    // Regression (t-388): the sim stopped playback; marking read leaves the
    // firmware's player alone.
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 3);
    b.mark_played(FRESH);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(playing_id(&b)).is_equal_to(Some(FRESH));
    secs(&mut b, 1);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(4));
}

#[test]
fn backend_select_show_lists_only_its_episodes() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(b.selected_show()).is_none();
    assert_that!(b.episodes_of_selected().is_empty()).is_true();
    b.select_show(2);
    // Two months: none listed until one is selected.
    assert_that!(b.episodes_of_selected().is_empty()).is_true();
    b.select_month(Some(9));
    let ids: Vec<u32> = b.episodes_of_selected().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to((203..=211).collect::<Vec<_>>());
}

// Regression guard (t-286): a show of a single year and month lists its
// episodes at once, with both levels selected.
#[test]
fn backend_single_month_show_skips_years_and_months() {
    let mut b = Backend::new(Scenario::Normal);
    b.select_show(4);
    assert_that!((b.selected_year(), b.selected_month())).is_equal_to((Some(2026), Some(12)));
    let ids: Vec<u32> = b.episodes_of_selected().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to(vec![401, 402, 403, 404]);
}

fn period(year: u16, month: u8, episodes: u32, unplayed: u32) -> PeriodCount {
    PeriodCount {
        year,
        month,
        episodes,
        unplayed,
    }
}

// Regression (t-286): a show lists its years, then a year's months, then a
// month's episodes; a single year or month is selected for the UI.
#[test]
fn backend_periods_drill_down_and_select_single_entries() {
    let mut b = Backend::new(Scenario::Normal);
    b.mark_played(102);
    b.select_show(1);
    assert_that!(b.years()).is_equal_to(vec![
        period(2026, 0, 3, 2),
        period(2025, 0, 1, 1),
        period(0, 0, 1, 1),
    ]);
    assert_that!(b.selected_year()).is_none();
    assert_that!(b.months().is_empty()).is_true();
    assert_that!(b.episodes_of_selected().is_empty()).is_true();
    b.select_year(Some(2026));
    assert_that!(b.months()).is_equal_to(vec![period(2026, 12, 1, 1), period(2026, 11, 2, 1)]);
    assert_that!(b.selected_month()).is_none();
    b.select_month(Some(11));
    let ids: Vec<u32> = b.episodes_of_selected().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to(vec![102, 103]);
    // The undated episodes: year 0, month 0, selected as the only month.
    b.select_year(Some(0));
    assert_that!(b.selected_month()).is_equal_to(Some(0));
    let ids: Vec<u32> = b.episodes_of_selected().iter().map(|e| e.id).collect();
    assert_that!(ids).is_equal_to(vec![105]);
    // A single year is selected, not its two months.
    b.select_show(2);
    assert_that!(b.selected_year()).is_equal_to(Some(2026));
    assert_that!(b.selected_month()).is_none();
    // A period not listed selects nothing; another show clears the month.
    b.select_year(Some(1999));
    assert_that!(b.selected_year()).is_none();
    b.select_year(Some(2026));
    b.select_month(Some(9));
    b.select_show(3);
    assert_that!((b.selected_year(), b.selected_month())).is_equal_to((Some(2026), Some(12)));
    b.select_year(None);
    assert_that!(b.selected_year()).is_equal_to(Some(2026));
}

#[test]
fn backend_select_unknown_show_is_ignored() {
    let mut b = Backend::new(Scenario::Normal);
    b.select_show(99);
    assert_that!(b.selected_show()).is_none();
    b.select_show(3);
    b.select_show(99);
    assert_that!(b.selected_show()).is_equal_to(Some(3));
}

#[test]
fn backend_select_show_does_not_touch_playback() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 4);
    b.select_show(2);
    assert_that!(playing_id(&b)).is_equal_to(Some(FRESH));
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(4));
}

#[test]
fn backend_no_card_has_no_storage_and_no_shows() {
    let b = Backend::new(Scenario::NoCard);
    assert_that!(b.storage_ready()).is_false();
    assert_that!(b.shows().is_empty()).is_true();
}

#[test]
fn backend_empty_library_has_storage_and_no_shows() {
    let b = Backend::new(Scenario::EmptyLibrary);
    assert_that!(b.storage_ready()).is_true();
    assert_that!(b.shows().is_empty()).is_true();
}

#[test]
fn backend_scenario_switch_resets_everything() {
    for target in Scenario::ALL {
        let mut b = online(Scenario::Normal);
        b.play(FRESH);
        b.select_show(2);
        b.volume_up();
        b.set_charging(true);
        b.mark_played(PARTIAL);
        b.set_wifi(false);
        b.tick(Duration::from_millis(59_600));
        b.set_scenario(target);
        let mut fresh = Backend::new(target);
        assert_that!(snapshot(&b)).is_equal_to(snapshot(&fresh));
        // Carries are cleared too: 0.5 s after a reset is not a full minute.
        b.tick(Duration::from_millis(500));
        fresh.tick(Duration::from_millis(500));
        assert_that!(snapshot(&b)).is_equal_to(snapshot(&fresh));
    }
    let mut same = online(Scenario::Normal);
    same.volume_down();
    same.set_scenario(Scenario::Normal);
    assert_that!(snapshot(&same)).is_equal_to(snapshot(&Backend::new(Scenario::Normal)));
}

#[test]
fn backend_factory_reset_restores_initial_state() {
    let mut b = online(Scenario::Normal);
    b.play(FRESH);
    b.set_language(theo_wifi::Language::En);
    b.tick(Duration::from_millis(1_500));
    b.factory_reset();
    assert_that!(snapshot(&b)).is_equal_to(snapshot(&Backend::new(Scenario::EmptyLibrary)));
    assert_that!(b.shows().is_empty()).is_true();
    assert_that!(b.language()).is_equal_to(theo_wifi::Language::Fr);
}

// Regression (t-209): a long press stops the pod; playback is paused and the
// backend is frozen while asleep, so waking has no position jump.
#[test]
fn sleep_pauses_playback_and_freezes_the_backend() {
    let mut b = online(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    let before = position(&b, FRESH);
    b.sleep();
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    secs(&mut b, 60);
    assert_that!(position(&b, FRESH)).is_equal_to(before);
    b.wake();
    assert_that!(b.playback()).is_equal_to(Playback::Paused);
    secs(&mut b, 1);
    assert_that!(position(&b, FRESH)).is_equal_to(before);
}

#[test]
fn sleep_freezes_downloads_and_battery() {
    let mut b = online(Scenario::Normal);
    let battery = b.battery_percent();
    let busy = download(&b, BUSY);
    b.sleep();
    secs(&mut b, 600);
    assert_that!(b.battery_percent()).is_equal_to(battery);
    assert_that!(download(&b, BUSY)).is_equal_to(busy);
}

#[test]
fn wake_resumes_ticking_and_playback_can_resume() {
    let mut b = online(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    let before = position(&b, FRESH).unwrap_or(0);
    b.sleep();
    secs(&mut b, 30);
    b.wake();
    b.resume();
    secs(&mut b, 3);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(before + 3));
}

#[test]
fn backend_play_current_while_paused_resumes_at_same_position() {
    let mut b = Backend::new(Scenario::Normal);
    b.play(FRESH);
    secs(&mut b, 5);
    b.pause();
    b.play(FRESH);
    assert_that!(b.playback()).is_equal_to(Playback::Playing);
    assert_that!(playing_id(&b)).is_equal_to(Some(FRESH));
    assert_that!(position(&b, FRESH)).is_equal_to(Some(5));
    secs(&mut b, 1);
    assert_that!(position(&b, FRESH)).is_equal_to(Some(6));
}

#[test]
fn backend_wifi_drop_mid_download_freezes_then_resumes_after_connecting() {
    let mut b = online(Scenario::Normal);
    secs(&mut b, 2);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(20)));
    b.set_wifi(false);
    secs(&mut b, 30);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(20)));
    b.set_wifi(true);
    secs(&mut b, 5);
    assert_that!(b.network()).is_equal_to(Network::Online);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(20)));
    secs(&mut b, 1);
    assert_that!(download(&b, BUSY)).is_equal_to(Some(Download::Downloading(25)));
}
