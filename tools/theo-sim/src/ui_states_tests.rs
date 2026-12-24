//! Special states of the firmware UI (t-244): the full screens (no SD card,
//! no show), the banners under the header (network, battery, charging) and
//! the corail dot of a never-started episode (t-315).
//!
//! The software renderer compiles accessibility out, so no text is findable
//! by label: the tests count the elements of a type instead. A banner is
//! instantiated only in the visible screen and a full screen only in place
//! of the list, so a count is what the screen shows. `Notices.text` is the
//! banner's text.

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

use super::*;
use crate::{Format, Notices};

const OFFLINE: &str = "Hors ligne · seuls les épisodes téléchargés se lisent";
const CONNECTING: &str = "Connexion au Wi-Fi…";

fn low_battery(percent: i32) -> String {
    format!("{percent} % · branche-moi bientôt")
}

fn charging(percent: i32) -> String {
    format!("En charge · {percent} %")
}

impl Ui {
    pub(super) fn pod(&self) -> Pod<'_> {
        self.window.global::<Pod>()
    }

    /// Runs the `changed` handlers, as the firmware's event loop does
    /// between two updates.
    pub(super) fn settle(&self) {
        mock_elapsed_time(Duration::ZERO);
    }

    /// How many elements of type `name` the window holds.
    pub(super) fn count(&self, name: &str) -> usize {
        ElementHandle::find_by_element_type_name(&self.window, name).count()
    }

    /// The text of the banner the visible screen shows, if any; the Accueil
    /// shows it shortened, in the status bar (t-495).
    pub(super) fn banner(&self) -> Option<String> {
        match self.count("Notice") + self.count("NoticeChip") {
            0 => None,
            1 => Some(self.window.global::<Notices>().get_text().to_string()),
            n => panic!("{n} banners"),
        }
    }

    /// An episode row's meta line, as `EpisodeRow` computes it.
    fn meta(&self, episode: Episode, offline: bool) -> String {
        self.window
            .global::<Format>()
            .invoke_episode_meta(episode, offline)
            .to_string()
    }

    /// Whether the Library is the visible screen: only the visible screen
    /// holds the banner, so the test must show one (offline, say).
    pub(super) fn library_shown(&self) -> bool {
        assert_that!(self.count("Notice")).is_equal_to(1);
        ElementHandle::find_by_element_id(&self.window, "Library::notice").count() == 1
    }

    /// The Lecture cover's height.
    fn cover(&self) -> f32 {
        ElementHandle::find_by_element_type_name(&self.window, "Cover")
            .next()
            .expect("a cover")
            .size()
            .height
    }

    /// How many banners can be closed.
    pub(super) fn closable(&self) -> usize {
        ElementHandle::find_by_element_id(&self.window, "Banner::close").count()
    }

    /// The bottom edge of the first element of type `name`.
    fn bottom_of(&self, name: &str) -> f32 {
        let element = ElementHandle::find_by_element_type_name(&self.window, name)
            .next()
            .expect("an element of that type");
        element.absolute_position().y + element.size().height
    }

    /// A tap on the banner's close target.
    pub(super) fn close_banner(&self) {
        let close = ElementHandle::find_by_element_id(&self.window, "Banner::close")
            .next()
            .expect("a closable banner");
        let at = close.absolute_position();
        let size = close.size();
        self.tap(at.x + size.width / 2.0, at.y + size.height / 2.0);
    }
}

fn library() -> Ui {
    Ui::new(vec![episode(101, DownloadState::Queued)], &[])
}

// Regression (t-244): without a card the Library listed nothing, silently.
#[test]
fn ui_no_card_shows_a_full_screen_until_the_card_returns() {
    let ui = library();
    ui.pod().set_storage_ready(false);

    assert_that!(ui.count("NoCard")).is_equal_to(1);
    assert_that!(ui.count("ShowList")).is_equal_to(0);

    ui.pod().set_storage_ready(true);

    assert_that!(ui.count("NoCard")).is_equal_to(0);
    assert_that!(ui.count("ShowList")).is_equal_to(1);
}

#[test]
fn ui_no_card_boot_does_nothing() {
    let ui = library();
    ui.pod().set_storage_ready(false);

    ui.boot();

    assert_that!(ui.calls()).is_empty();
    assert_that!(ui.count("NoCard")).is_equal_to(1);
}

#[test]
fn ui_card_removed_in_a_show_goes_back_to_the_library() {
    let ui = library();
    ui.pod().set_network(NetworkState::Offline);
    ui.boot();
    assert_that!(ui.library_shown()).is_false();

    ui.pod().set_storage_ready(false);
    ui.settle();

    assert_that!(ui.library_shown()).is_true();
    assert_that!(ui.count("NoCard")).is_equal_to(1);
}

#[test]
fn ui_card_removed_in_lecture_closes_to_the_library() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pod().set_network(NetworkState::Offline);
    ui.boot(); // Episodes.
    ui.boot(); // Expand.
    ui.boot(); // Lire: Lecture.

    ui.pod().set_storage_ready(false);
    ui.settle();
    assert_that!(ui.cover()).is_greater_than(0.0);
    assert_that!(ui.library_shown()).is_false();

    ui.pwr();
    assert_that!(ui.library_shown()).is_true();
    assert_that!(ui.count("NoCard")).is_equal_to(1);
}

#[test]
fn ui_no_card_boot_toggles_the_mini_player() {
    let ui = lecture(PORTRAIT);
    ui.pwr(); // Back to the Library.
    ui.pod().set_storage_ready(false);
    ui.settle();

    ui.boot();

    assert_that!(ui.calls().last().cloned()).is_equal_to(Some("pause".to_owned()));
}

#[test]
fn ui_no_show_shows_a_full_screen() {
    let ui = Ui::with(Vec::new(), &[], &[], PORTRAIT);

    assert_that!(ui.count("NoShow")).is_equal_to(1);
    assert_that!(ui.count("NoCard")).is_equal_to(0);
}

#[test]
fn ui_no_card_wins_over_no_show() {
    let ui = Ui::with(Vec::new(), &[], &[], LANDSCAPE);
    ui.pod().set_storage_ready(false);

    assert_that!(ui.count("NoCard")).is_equal_to(1);
    assert_that!(ui.count("NoShow")).is_equal_to(0);
}

#[test]
fn ui_online_shows_no_banner() {
    let ui = library();

    assert_that!(ui.banner()).is_none();
}

#[test]
fn ui_offline_banner_follows_the_visible_screen() {
    let ui = library();
    ui.pod().set_network(NetworkState::Offline);

    assert_that!(ui.banner()).is_equal_to(Some(OFFLINE.to_string()));
    ui.boot();
    assert_that!(ui.banner()).is_equal_to(Some(OFFLINE.to_string()));

    ui.pod().set_network(NetworkState::Connecting);

    assert_that!(ui.banner()).is_equal_to(Some(CONNECTING.to_string()));
}

#[test]
fn ui_offline_download_waits_for_the_network() {
    let ui = library();
    let mut downloading = episode(102, DownloadState::Downloading);
    downloading.download_percent = 40;

    assert_that!(ui.meta(episode(101, DownloadState::Queued), true))
        .is_equal_to("Attend le réseau · 10 min".to_string());
    assert_that!(ui.meta(downloading.clone(), true))
        .is_equal_to("Attend le réseau · 40 %".to_string());
    assert_that!(ui.meta(episode(101, DownloadState::Queued), false))
        .is_equal_to("En attente · 10 min".to_string());
    assert_that!(ui.meta(downloading, false)).is_equal_to("40 % · 10 min".to_string());
}

// Regression (t-474): an episode row off the pod and not lined up showed
// only its length; it reads « Non téléchargé », online or not.
#[test]
fn ui_remote_episode_meta_reads_not_downloaded() {
    let ui = library();

    assert_that!(ui.meta(episode(101, DownloadState::Remote), false))
        .is_equal_to("Non téléchargé · 10 min".to_string());
    assert_that!(ui.meta(episode(101, DownloadState::Remote), true))
        .is_equal_to("Non téléchargé · 10 min".to_string());
}

#[test]
fn ui_low_battery_banner_closes_and_returns_at_five_percent() {
    let ui = library();
    ui.pod().set_battery_percent(8);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(low_battery(8)));
    assert_that!(ui.closable()).is_equal_to(1);

    ui.close_banner();
    assert_that!(ui.banner()).is_none();
    ui.pod().set_battery_percent(6);
    ui.settle();
    assert_that!(ui.banner()).is_none();

    ui.pod().set_battery_percent(5);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(low_battery(5)));
    // Back at 5 %, a gauge reading 6 again does not hide it.
    ui.pod().set_battery_percent(6);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(low_battery(6)));

    // Closed at 5 % or below, it stays closed.
    ui.pod().set_battery_percent(5);
    ui.settle();
    ui.close_banner();
    ui.pod().set_battery_percent(3);
    ui.settle();
    assert_that!(ui.banner()).is_none();
}

#[test]
fn ui_low_battery_banner_reopens_after_a_recharge() {
    let ui = library();
    ui.pod().set_battery_percent(8);
    ui.settle();
    ui.close_banner();

    ui.pod().set_battery_percent(15);
    ui.settle();
    ui.pod().set_battery_percent(10);
    ui.settle();

    assert_that!(ui.banner()).is_equal_to(Some(low_battery(10)));
}

#[test]
fn ui_closed_low_battery_banner_ignores_jitter_and_a_brief_plug() {
    let ui = library();
    ui.pod().set_battery_percent(10);
    ui.settle();
    ui.close_banner();

    ui.pod().set_battery_percent(11);
    ui.settle();
    ui.pod().set_battery_percent(10);
    ui.settle();
    ui.pod().set_charging(true);
    ui.settle();
    ui.pod().set_charging(false);
    ui.settle();
    mock_elapsed_time(Duration::from_secs(3));

    assert_that!(ui.banner()).is_none();
}

#[test]
fn ui_low_battery_wins_over_offline() {
    let ui = library();
    ui.pod().set_network(NetworkState::Offline);
    ui.pod().set_battery_percent(8);

    assert_that!(ui.banner()).is_equal_to(Some(low_battery(8)));

    ui.close_banner();

    assert_that!(ui.banner()).is_equal_to(Some(OFFLINE.to_string()));
}

#[test]
fn ui_charging_banner_shows_for_three_seconds_after_plugging() {
    let ui = library();
    ui.pod().set_battery_percent(8);
    mock_elapsed_time(Duration::from_secs(1));

    ui.pod().set_charging(true);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(charging(8)));
    assert_that!(ui.closable()).is_equal_to(0);

    mock_elapsed_time(Duration::from_millis(2_900));
    assert_that!(ui.banner()).is_equal_to(Some(charging(8)));
    mock_elapsed_time(Duration::from_millis(200));
    assert_that!(ui.banner()).is_none();
}

#[test]
fn ui_charging_banner_restarts_on_a_replug() {
    let ui = library();
    mock_elapsed_time(Duration::from_secs(1));
    ui.pod().set_charging(true);
    ui.settle();
    mock_elapsed_time(Duration::from_secs(2));

    ui.pod().set_charging(false);
    ui.settle();
    assert_that!(ui.banner()).is_none();
    ui.pod().set_charging(true);
    ui.settle();
    mock_elapsed_time(Duration::from_secs(2));

    assert_that!(ui.banner()).is_equal_to(Some(charging(80)));
}

// The first readings of a boot already on the cable are no plug-in.
#[test]
fn ui_charging_at_boot_shows_no_banner() {
    let ui = library();

    ui.pod().set_charging(true);
    ui.settle();

    assert_that!(ui.banner()).is_none();
}

// Regression (t-319): Lecture's banner now sits in the zone that reduces;
// closing it must not reduce.
#[test]
fn ui_lecture_banner_closes_without_reducing_in_portrait() {
    lecture_banner_closes_without_reducing(PORTRAIT);
}

#[test]
fn ui_lecture_banner_closes_without_reducing_in_landscape() {
    lecture_banner_closes_without_reducing(LANDSCAPE);
}

fn lecture_banner_closes_without_reducing(size: PhysicalSize) {
    let ui = lecture(size);
    ui.pod().set_battery_percent(8);
    ui.settle();
    ui.close_banner();
    ui.boot(); // Still Lecture: BOOT pauses.

    assert_that!(ui.banner()).is_none();
    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
}

// Regression (t-319): a tap on the banner itself fell through to the zone
// that reduces Lecture.
#[test]
fn ui_lecture_banner_tap_does_not_reduce_in_portrait() {
    lecture_banner_tap_does_not_reduce(PORTRAIT);
}

#[test]
fn ui_lecture_banner_tap_does_not_reduce_in_landscape() {
    lecture_banner_tap_does_not_reduce(LANDSCAPE);
}

fn lecture_banner_tap_does_not_reduce(size: PhysicalSize) {
    let ui = lecture(size);
    ui.pod().set_network(NetworkState::Offline);
    let banner = ElementHandle::find_by_element_type_name(&ui.window, "Banner")
        .next()
        .expect("a banner");
    let at = banner.absolute_position();
    ui.tap(at.x + 40.0, at.y + banner.size().height / 2.0);
    ui.boot(); // Still Lecture: BOOT pauses.

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
}

// Regression (t-319): the banner row pushed the 72/88 px controls off the
// screen; with the banner in a title's place, nothing below moves.
#[test]
fn ui_lecture_with_a_banner_fits_in_portrait() {
    lecture_with_a_banner_fits(PORTRAIT);
}

#[test]
fn ui_lecture_with_a_banner_fits_in_landscape() {
    lecture_with_a_banner_fits(LANDSCAPE);
}

fn lecture_with_a_banner_fits(size: PhysicalSize) {
    let ui = lecture(size);
    ui.pod().set_volume(60);
    let seek = ui.bottom_of("SeekBar");
    let volume = ui.bottom_of("VolumeRow");
    ui.pod().set_network(NetworkState::Offline);

    assert_that!(ui.banner()).is_equal_to(Some(OFFLINE.to_string()));
    assert_that!(ui.cover()).is_equal_to(96.0);
    assert_that!(ui.closable()).is_equal_to(0);
    // The volume row is the lowest control in both orientations.
    let height = f32::from(u16::try_from(size.height).expect("small window"));
    assert_that!(ui.bottom_of("VolumeRow")).is_less_than_or_equal_to(height);
    assert_that!(ui.bottom_of("SeekBar")).is_equal_to(seek);
    assert_that!(ui.bottom_of("VolumeRow")).is_equal_to(volume);

    ui.pod().set_network(NetworkState::Online);
    assert_that!(ui.cover()).is_equal_to(96.0);
}

/// The corail dots of the visible episode rows (t-315, ADR-0044).
fn fresh_dots(ui: &Ui) -> usize {
    ElementHandle::find_by_element_id(&ui.window, "EpisodeRow::fresh-dot").count()
}

#[test]
fn ui_fresh_dot_marks_only_never_started_episodes() {
    let started = Episode {
        position_s: 30,
        ..episode(103, DownloadState::Downloaded)
    };
    let played = Episode {
        played: true,
        ..episode(104, DownloadState::Downloaded)
    };
    let ui = Ui::new(
        vec![
            episode(101, DownloadState::Downloaded),
            episode(102, DownloadState::Queued),
            started,
            played,
            episode(105, DownloadState::Failed),
        ],
        &[],
    );
    ui.boot(); // Library: open the show.

    // 101 (downloaded) and 102 (queued); not started, played nor failed.
    assert_that!(fresh_dots(&ui)).is_equal_to(2);
}

#[test]
fn ui_fresh_dot_goes_once_the_episode_is_played() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloading)], &[]);
    ui.boot(); // Library: open the show.
    assert_that!(fresh_dots(&ui)).is_equal_to(1);

    ui.boot(); // Expand the row.
    ui.tap_id("EpisodeRow::played-button", 0); // Écouté.

    assert_that!(ui.calls()).contains("mark-played 101".to_owned());
    assert_that!(fresh_dots(&ui)).is_equal_to(0);
}

// Regression (t-368): with no reading yet, failing readings or no battery,
// the status bar showed a plausible 100 %; it now hides the level, and a
// low last value raises no banner.
#[test]
fn ui_unknown_battery_hides_the_level_and_the_low_banner() {
    let ui = library();
    ui.pod().set_battery_percent(5);
    ui.pod().set_battery_known(false);
    ui.settle();

    assert_that!(ui.banner()).is_none();
    assert_that!(battery_level_shown(&ui)).is_false();

    ui.pod().set_battery_known(true);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(low_battery(5)));
    assert_that!(battery_level_shown(&ui)).is_true();

    // Known 0 % is a level, not the unknown state.
    ui.pod().set_battery_percent(0);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some(low_battery(0)));
    assert_that!(battery_level_shown(&ui)).is_true();
}

// Regression (t-368): plugging the cable without a battery read
// "En charge · 100 %".
#[test]
fn ui_charging_banner_without_a_known_level_shows_no_percent() {
    let ui = library();
    ui.pod().set_battery_known(false);
    mock_elapsed_time(Duration::from_secs(1));

    ui.pod().set_charging(true);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some("En charge".to_string()));
}

/// Whether the status bar shows the battery percentage.
fn battery_level_shown(ui: &Ui) -> bool {
    i_slint_backend_testing::ElementHandle::find_by_element_id(
        &ui.window,
        "StatusBar::battery-level",
    )
    .count()
        > 0
}
