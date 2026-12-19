//! Accueil (t-428), the root screen: four tiles (Podcasts, Réveil, Lecture,
//! Paramètres) that every module goes back to. BOOT opens the focused tile
//! (Lecture while something plays, else Podcasts); PWR blanks the screen.
//!
//! Like the other UI tests, these check what the UI asks of `Pod`: on the
//! Accueil BOOT opens Podcasts without a call, a second BOOT opens the show
//! (`select-show 1`). The tiles are instantiated only while the Accueil
//! shows, so finding one tells the screen.

use i_slint_backend_testing::ElementHandle;

use super::*;
use crate::{AlarmPeriodicity, AlarmWeek, NextAlarm};

const PODCASTS: &str = "Home::podcasts";
const ALARM: &str = "Home::alarm";
const PLAYER: &str = "Home::player";
const SETTINGS: &str = "Home::settings";
const BADGE: &str = "Home::badge";
const TOGGLE: &str = "Home::player-toggle";
const ALARM_NEXT: &str = "Home::alarm-next";
const NOTICE: &str = "Home::notice";
/// `Theme.status-height`: the tiles start under the status bar.
const STATUS_HEIGHT: f32 = 36.0;

/// An element's bounds: left, top, right, bottom.
fn bounds(element: &ElementHandle) -> (f32, f32, f32, f32) {
    let (at, size) = (element.absolute_position(), element.size());
    (at.x, at.y, at.x + size.width, at.y + size.height)
}

/// Whether `inner` lies whole inside `outer`.
fn inside(inner: (f32, f32, f32, f32), outer: (f32, f32, f32, f32)) -> bool {
    inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
}

impl Ui {
    /// Whether the Accueil is the visible screen.
    pub(super) fn home_shown(&self) -> bool {
        ElementHandle::find_by_element_id(&self.window, PODCASTS).count() == 1
    }

    /// PWR back to the Accueil, from wherever the test stands (a module
    /// or one sub-screen of it; never PWR on the Accueil itself: it
    /// blanks). Two presses at most, so a wrong back target shows.
    pub(super) fn go_home(&self) {
        for _ in 0..2 {
            if self.home_shown() {
                return;
            }
            self.pwr();
        }
        assert_that!(self.home_shown()).is_true();
    }

    /// Something playing: episode 101.
    fn playing(&self) {
        let pod = self.window.global::<Pod>();
        pod.set_now_playing(101);
        pod.set_now_playing_title("Épisode 101".into());
        pod.set_playback(PlaybackState::Playing);
        self.settle();
    }

    fn count_id(&self, id: &str) -> usize {
        ElementHandle::find_by_element_id(&self.window, id).count()
    }

    /// A tap on the Lecture tile itself, never on its toggle disc: near the
    /// tile's bottom (under the progress bar), checked to lie outside the
    /// disc when there is one.
    fn tap_player_tile(&self) {
        let (left, _, right, bottom) = bounds(&self.element(PLAYER, 0));
        let (x, y) = ((left + right) / 2.0, bottom - 8.0);
        if let Some(disc) = ElementHandle::find_by_element_id(&self.window, TOGGLE).next() {
            let (left, top, right, bottom) = bounds(&disc);
            let on_disc = x >= left && x <= right && y >= top && y <= bottom;
            assert_that!(on_disc).is_false();
        }
        self.tap(x, y);
    }
}

fn home(size: PhysicalSize) -> Ui {
    Ui::at_home(vec![episode(101, DownloadState::Downloaded)], size)
}

fn show_opened() -> Vec<String> {
    vec!["select-show 1".to_owned()]
}

#[test]
fn ui_home_is_the_root_screen() {
    let ui = home(PORTRAIT);
    assert_that!(ui.home_shown()).is_true();

    ui.tap_id(PODCASTS, 0);
    ui.boot(); // Podcasts: opens the show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

#[test]
fn ui_home_boot_opens_podcasts_by_default() {
    let ui = home(PORTRAIT);
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

#[test]
fn ui_home_pwr_blanks_the_screen() {
    let ui = home(PORTRAIT);
    ui.pwr(); // Screen off.
    ui.boot(); // Relights only.
    assert_that!(ui.home_shown()).is_true();
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

#[test]
fn ui_home_podcasts_pwr_goes_home() {
    let ui = home(PORTRAIT);
    ui.tap_id(PODCASTS, 0);
    ui.pwr(); // The Accueil, not a blank screen.
    ui.tap_id(SETTINGS, 0);
    ui.boot(); // Paramètres: BOOT does nothing.

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_home_podcasts_header_goes_home() {
    let ui = home(PORTRAIT);
    ui.tap_id(PODCASTS, 0);
    ui.tap_id("Library::header", 0);
    ui.tap_id(SETTINGS, 0);
    ui.boot();

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_home_settings_goes_home() {
    module_goes_home(SETTINGS);
}

#[test]
fn ui_home_alarm_goes_home() {
    module_goes_home(ALARM);
}

/// PWR on the module opened by `tile` goes back to the Accueil, where BOOT
/// opens Podcasts.
fn module_goes_home(tile: &str) {
    let ui = home(PORTRAIT);
    ui.tap_id(tile, 0);
    assert_that!(ui.home_shown()).is_false();
    ui.pwr();
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

#[test]
fn ui_home_erase_goes_home() {
    let ui = home(PORTRAIT);
    ui.tap_id(SETTINGS, 0);
    ui.tap_id("Settings::erase", 0);
    ui.tap_id("EraseAll::confirm-button", 0);
    assert_that!(ui.home_shown()).is_true();
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(vec!["erase-all".to_owned(), "select-show 1".to_owned()]);
}

// Review Focus 3: a removed card sent Lecture's back to the Library, even
// opened from the Accueil.
#[test]
fn ui_home_card_removed_keeps_player_back_to_home() {
    let ui = home(PORTRAIT);
    ui.playing();
    ui.tap_player_tile(); // Lecture.
    assert_that!(ui.home_shown()).is_false();

    ui.pod().set_storage_ready(false);
    ui.settle();
    ui.pwr();

    assert_that!(ui.home_shown()).is_true();
}

// Review Focus 4: Ajouter in the Wake playlist opens Podcasts, whose PWR
// goes to the Accueil, not back to Réveil.
#[test]
fn ui_home_playlist_add_opens_podcasts() {
    let ui = home(PORTRAIT);
    ui.pod().set_network(NetworkState::Offline);
    ui.tap_id(ALARM, 0);
    ui.open_playlist_row();
    ui.tap_id("AlarmPlaylist::add", 0);
    assert_that!(ui.library_shown()).is_true();

    ui.pwr();

    assert_that!(ui.home_shown()).is_true();
}

// Review Focus 5: Arrêter opens Lecture, whose back goes to the Accueil,
// even rung over Podcasts.
#[test]
fn ui_home_ring_stop_player_back_to_home() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[101]);
    ui.playing();
    ui.pod().set_alarm_ring(AlarmRing::Ringing);
    ui.boot(); // Arrêter: Lecture.
    assert_that!(ui.home_shown()).is_false();

    ui.pwr();

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
    assert_that!(ui.home_shown()).is_true();
}

#[test]
fn ui_home_fits_in_portrait() {
    fits(PORTRAIT);
}

#[test]
fn ui_home_fits_in_landscape() {
    fits(LANDSCAPE);
}

/// The four tiles lie whole inside the window, under the status bar, two
/// to a row and apart.
fn fits(size: PhysicalSize) {
    let ui = home(size);
    let (width, height) = (size.width as f32, size.height as f32);
    let tiles = [PODCASTS, ALARM, PLAYER, SETTINGS].map(|id| ui.element(id, 0));
    for tile in &tiles {
        let (at, extent) = (tile.absolute_position(), tile.size());
        assert_that!(at.x).is_greater_than_or_equal_to(0.0);
        assert_that!(at.y).is_greater_than_or_equal_to(STATUS_HEIGHT);
        assert_that!(at.x + extent.width).is_less_than_or_equal_to(width);
        assert_that!(at.y + extent.height).is_less_than_or_equal_to(height);
        assert_that!(extent.width).is_greater_than_or_equal_to(160.0);
        assert_that!(extent.height).is_greater_than_or_equal_to(140.0);
    }
    let [podcasts, alarm, player, _] = &tiles;
    let right = podcasts.absolute_position().x + podcasts.size().width;
    let below = podcasts.absolute_position().y + podcasts.size().height;
    assert_that!(right).is_less_than(alarm.absolute_position().x);
    assert_that!(below).is_less_than(player.absolute_position().y);
}

#[test]
fn ui_home_badge_shows_unplayed_total() {
    let ui = home(PORTRAIT);
    ui.pod().set_unplayed_total(22);
    ui.settle();
    assert_that!(ui.count_id(BADGE)).is_equal_to(1);
    // Top right of the Podcasts tile.
    let (badge, tile) = (
        bounds(&ui.element(BADGE, 0)),
        bounds(&ui.element(PODCASTS, 0)),
    );
    assert_that!(inside(badge, tile)).is_true();
    assert_that!(badge.2).is_greater_than((tile.0 + tile.2) / 2.0);
    assert_that!(badge.1).is_less_than((tile.1 + tile.3) / 2.0);

    ui.pod().set_unplayed_total(0);
    ui.settle();

    assert_that!(ui.count_id(BADGE)).is_equal_to(0);
}

#[test]
fn ui_home_player_tile_inactive_when_stopped() {
    let ui = home(PORTRAIT);
    ui.tap_player_tile(); // Inactive: nothing.
    assert_that!(ui.home_shown()).is_true();
    assert_that!(ui.count_id(TOGGLE)).is_equal_to(0);
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

#[test]
fn ui_home_boot_opens_player_when_playing() {
    let ui = home(PORTRAIT);
    ui.playing();
    ui.boot(); // Lecture, without pausing.
    assert_that!(ui.home_shown()).is_false();
    assert_that!(ui.calls()).is_empty();
    ui.boot(); // Lecture's play/pause: it is Lecture.

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
}

#[test]
fn ui_home_player_tile_tap_opens_player() {
    let ui = home(LANDSCAPE);
    ui.playing();
    ui.tap_player_tile(); // Outside the disc: Lecture.
    assert_that!(ui.home_shown()).is_false();
    ui.boot(); // Lecture's play/pause.

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
}

#[test]
fn ui_home_player_toggle_pauses() {
    let ui = home(PORTRAIT);
    ui.playing();
    // The disc lies inside the Lecture tile.
    let (disc, tile) = (
        bounds(&ui.element(TOGGLE, 0)),
        bounds(&ui.element(PLAYER, 0)),
    );
    assert_that!(inside(disc, tile)).is_true();
    ui.tap_id(TOGGLE, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
    assert_that!(ui.home_shown()).is_true();
}

// Review Focus 2: playback stopping on the Accueil gives the focus back to
// Podcasts.
#[test]
fn ui_home_focus_falls_back_to_podcasts_when_playback_stops() {
    let ui = home(PORTRAIT);
    ui.playing();
    ui.pod().set_playback(PlaybackState::Stopped);
    ui.settle();
    ui.boot(); // Podcasts, not Lecture.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(show_opened());
}

// Review Focus 1: a banner in landscape leaves 276 px for a 308 px grid; the
// grid scrolls so the focused Lecture tile (second row) stays whole.
#[test]
fn ui_home_banner_keeps_focused_tile_visible_in_landscape() {
    let ui = home(LANDSCAPE);
    ui.playing();
    ui.pod().set_network(NetworkState::Offline);
    ui.settle();

    let notice = bounds(&ui.element(NOTICE, 0));
    let player = bounds(&ui.element(PLAYER, 0));
    let height = LANDSCAPE.height as f32;
    assert_that!(player.1).is_greater_than_or_equal_to(notice.3);
    assert_that!(player.3).is_less_than_or_equal_to(height);
    // The tiles keep their size under the banner.
    assert_that!(player.3 - player.1).is_greater_than_or_equal_to(140.0);
}

// The grid is rebuilt on each visit: entering the Accueil with the banner
// already shown scrolls to the focused tile too (not only a banner that
// appears while it shows).
#[test]
fn ui_home_banner_on_return_keeps_focused_tile_visible_in_landscape() {
    let ui = home(LANDSCAPE);
    ui.playing();
    ui.pod().set_network(NetworkState::Offline);
    ui.settle();
    ui.tap_player_tile(); // Lecture.
    assert_that!(ui.home_shown()).is_false();
    ui.pwr(); // Back to the Accueil, the banner already there.
    ui.settle();

    let notice = bounds(&ui.element(NOTICE, 0));
    let player = bounds(&ui.element(PLAYER, 0));
    assert_that!(player.1).is_greater_than_or_equal_to(notice.3);
    assert_that!(player.3).is_less_than_or_equal_to(LANDSCAPE.height as f32);
}

#[test]
fn ui_home_alarm_tile_shows_next_alarm() {
    let ui = home(PORTRAIT);
    let pod = ui.pod();
    pod.set_alarm_enabled(true);
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    pod.set_alarm_current_week(AlarmWeek::A);
    pod.set_clock_synced(true);
    pod.set_alarm_next_day(1); // Tuesday.
    pod.set_alarm_next_minute(7 * 60 + 5);
    ui.settle();
    // Texts are not findable (see `ui_states_tests.rs`): the tile's line is
    // `NextAlarm.label`, inside the tile.
    let next = ui.window.global::<NextAlarm>();
    let (line, tile) = (
        bounds(&ui.element(ALARM_NEXT, 0)),
        bounds(&ui.element(ALARM, 0)),
    );
    assert_that!(inside(line, tile)).is_true();
    assert_that!(next.get_label().as_str()).is_equal_to("mar 7h05");

    pod.set_alarm_enabled(false);
    ui.settle();

    assert_that!(ui.count_id(ALARM_NEXT)).is_equal_to(1);
    assert_that!(next.get_label().as_str()).is_equal_to("off");
}

// Regression (t-428): the firmware keeps the last `unplayed-total` when the
// card goes away; without a card the badge must be absent.
#[test]
fn ui_home_badge_hidden_without_a_card() {
    let ui = home(PORTRAIT);
    ui.pod().set_unplayed_total(22);
    ui.pod().set_storage_ready(false);
    ui.settle();

    assert_that!(ui.count_id(BADGE)).is_equal_to(0);
}
