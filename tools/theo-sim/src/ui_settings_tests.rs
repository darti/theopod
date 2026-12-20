//! Paramètres (t-341): opened from the Accueil's tile (t-428, the Library's
//! gear before); Wi-Fi opens its screen (t-342, `ui_wifi_tests.rs`),
//! erasing its confirmation (t-384, `ui_erase_tests.rs`), adding a show its
//! search (t-343, `ui_search_tests.rs`). PWR and the header go back to the
//! Accueil; BOOT does nothing. The list scrolls (t-452).
//!
//! From the Accueil, BOOT opens Podcasts and a second BOOT the show
//! (`select-show 1`); on Paramètres both do nothing.

use super::*;

impl Ui {
    /// Opens Paramètres from the Accueil's tile (t-428).
    pub(super) fn open_settings(&self) {
        self.go_home();
        self.tap_id("Home::settings", 0);
    }

    /// Scrolls Paramètres to its end, then taps the row `id` (t-452: the
    /// last rows sit below the window, clipped until the list scrolls).
    pub(super) fn tap_last_settings_row(&self, id: &str) {
        self.scroll(10_000.0);
        self.tap_id(id, 0);
    }
}

/// One downloaded episode, nothing playing.
pub(super) fn settings_ui(size: PhysicalSize) -> Ui {
    Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        size,
    )
}

#[test]
fn ui_settings_tile_opens_settings_in_portrait() {
    tile_opens_settings(PORTRAIT);
}

#[test]
fn ui_settings_tile_opens_settings_in_landscape() {
    tile_opens_settings(LANDSCAPE);
}

/// On the Accueil, BOOT twice would open the show (a tile that did nothing
/// would fail here): on Paramètres it does nothing.
fn tile_opens_settings(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.open_settings();
    ui.boot();
    ui.boot();

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_settings_pwr_goes_home() {
    let ui = settings_ui(PORTRAIT);
    ui.open_settings();
    ui.pwr();
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

// Regression (t-341): PWR on Paramètres opened from the Library went back
// to Episodes, the screen Lecture was last opened from.
#[test]
fn ui_settings_pwr_ignores_player_from() {
    let ui = settings_ui(PORTRAIT);
    ui.boot(); // Episodes.
    ui.boot(); // Expand.
    ui.boot(); // Lire: Lecture.
    ui.pwr(); // Lecture back to Episodes.
    ui.pwr(); // Collapse.
    ui.pwr(); // Podcasts.
    ui.open_settings();
    ui.pwr(); // The Accueil, not Episodes (its tile is there to tap).
    ui.tap_id("Home::podcasts", 0); // BOOT would open Lecture: it plays.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "play 101".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

// Regression (t-341): without its own branch in `activate`, BOOT on
// Paramètres reached Lecture's play/pause.
#[test]
fn ui_settings_boot_does_not_touch_playback() {
    let ui = settings_ui(PORTRAIT);
    ui.boot();
    ui.boot();
    ui.boot(); // Playing.
    ui.pwr();
    ui.pwr();
    ui.pwr();
    ui.open_settings();
    ui.boot(); // Not Lecture's play/pause.
    ui.pwr(); // The Accueil.
    ui.tap_id("Home::podcasts", 0);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "play 101".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

#[test]
fn ui_settings_header_tap_goes_back() {
    let ui = settings_ui(PORTRAIT);
    ui.open_settings();
    ui.tap_id("Settings::header", 0);
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

// Regression (t-452): five 80 px rows overflow the 448 px window and the
// list did not scroll, so Réinitialiser stayed off screen on the board.
fn last_row_bottom_after_scroll(size: PhysicalSize) -> f32 {
    let ui = settings_ui(size);
    ui.open_settings();
    ui.scroll(10_000.0);
    let reset = ui.element("Settings::reset", 0);
    reset.absolute_position().y + reset.size().height
}

#[test]
fn ui_settings_scroll_brings_the_last_row_on_screen_in_portrait() {
    assert_that!(last_row_bottom_after_scroll(PORTRAIT))
        .is_less_than_or_equal_to(PORTRAIT.height as f32);
}

#[test]
fn ui_settings_scroll_brings_the_last_row_on_screen_in_landscape() {
    assert_that!(last_row_bottom_after_scroll(LANDSCAPE))
        .is_less_than_or_equal_to(LANDSCAPE.height as f32);
}
