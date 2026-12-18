//! Paramètres (t-341): opened from the Library's gear; Wi-Fi opens its
//! screen (t-342, `ui_wifi_tests.rs`), erasing its confirmation (t-384,
//! `ui_erase_tests.rs`); adding a show is not active yet. PWR and the
//! header go back to the Library; BOOT does nothing.

use super::*;

impl Ui {
    /// Opens Paramètres from the Library's gear.
    pub(super) fn open_settings(&self) {
        self.tap_id("Library::settings-button", 0);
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
fn ui_settings_gear_opens_settings_in_portrait() {
    gear_opens_settings(PORTRAIT);
}

#[test]
fn ui_settings_gear_opens_settings_in_landscape() {
    gear_opens_settings(LANDSCAPE);
}

/// On the Library, BOOT would open the show (a gear that did nothing would
/// fail here): on Paramètres it does nothing.
fn gear_opens_settings(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.open_settings();
    ui.boot();

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_settings_pwr_goes_back_to_the_library() {
    let ui = settings_ui(PORTRAIT);
    ui.open_settings();
    ui.pwr();
    ui.boot();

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
    ui.pwr(); // Library.
    ui.open_settings();
    ui.pwr(); // The Library, not Episodes.
    ui.boot();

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
    ui.pwr();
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
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

/// A tap on the inactive row stays on Paramètres: PWR then goes back to
/// the Library.
#[test]
fn ui_settings_inactive_row_stays_on_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.open_settings();
    ui.tap_id("Settings::add-show", 0);
    ui.boot();
    ui.pwr();
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_settings_header_fits_in_portrait() {
    header_fits(PORTRAIT);
}

#[test]
fn ui_settings_header_fits_in_landscape() {
    header_fits(LANDSCAPE);
}

/// The title, the gear and the alarm chip (its longest text) sit side by
/// side inside the window, the gear a 48 px target. The title is never
/// elided: too long a header overflows instead.
fn header_fits(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.alarm_on_wednesday();
    let gear = ui.element("Library::settings-button", 0);
    let chip = ui.element("Library::alarm-chip", 0);
    let title = ui.element("Header::title", 0);
    let (t, g, c) = (
        title.absolute_position(),
        gear.absolute_position(),
        chip.absolute_position(),
    );
    let width = size.width as f32;

    assert_that!(gear.size().width).is_greater_than_or_equal_to(48.0);
    assert_that!(gear.size().height).is_greater_than_or_equal_to(48.0);
    assert_that!(t.x + title.size().width).is_less_than_or_equal_to(g.x);
    assert_that!(g.x + gear.size().width).is_less_than_or_equal_to(c.x);
    assert_that!(c.x + chip.size().width).is_less_than_or_equal_to(width);
}

impl Ui {
    /// The alarm on, next ringing Wednesday at 23h55 (the widest chip).
    fn alarm_on_wednesday(&self) {
        let pod = self.window.global::<Pod>();
        pod.set_alarm_enabled(true);
        pod.set_alarm_next_day(2);
        pod.set_alarm_next_minute(23 * 60 + 55);
    }
}
