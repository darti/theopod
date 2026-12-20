//! The language screen (t-415): the welcome shown at first boot, and
//! Langue reached from Paramètres. A row sets `Pod.language`, asks the
//! backend to store it (`choose-language`), then the welcome opens the
//! Accueil (t-428) while Paramètres stays on the list, the current language
//! marked. On the Accueil, BOOT opens Podcasts and a second BOOT the show
//! (`select-show 1`).
//!
//! The testing backend gives a `Text` no accessible label, so the header's
//! text is read through `LanguageCopy`, which the screen binds to it.

use i_slint_backend_testing::ElementHandle;

use super::settings::settings_ui;
use super::*;
use crate::{LanguageCopy, Tr};

const FR_ROW: &str = "LanguageList::fr-row";
const EN_ROW: &str = "LanguageList::en-row";

impl Ui {
    /// The UI at first boot: no language chosen yet. Built on the root
    /// screen and never navigated, so `screen` keeps its binding to
    /// `Pod.language-chosen`.
    fn welcome(size: PhysicalSize) -> Self {
        let ui = Ui::at_home(vec![episode(101, DownloadState::Downloaded)], size);
        ui.window.global::<Pod>().set_language_chosen(false);
        ui
    }

    /// Opens Langue from Paramètres.
    fn open_language(&self) {
        self.open_settings();
        self.tap_id("Settings::language", 0);
    }

    fn language(&self) -> Language {
        self.window.global::<Pod>().get_language()
    }

    fn language_title(&self) -> String {
        self.window.global::<LanguageCopy>().get_title().to_string()
    }

    /// Whether a check mark sits inside the row `id`.
    fn row_checked(&self, id: &str) -> bool {
        let row = self.element(id, 0);
        let (at, size) = (row.absolute_position(), row.size());
        ElementHandle::find_by_element_id(&self.window, "LanguageRow::check").any(|check| {
            let c = check.absolute_position();
            c.x >= at.x && c.x < at.x + size.width && c.y >= at.y && c.y < at.y + size.height
        })
    }

    /// Whether any element has the qualified id `id`.
    fn has(&self, id: &str) -> bool {
        ElementHandle::find_by_element_id(&self.window, id)
            .next()
            .is_some()
    }
}

#[test]
fn ui_welcome_shown_when_no_language_in_portrait() {
    welcome_shown(PORTRAIT);
}

#[test]
fn ui_welcome_shown_when_no_language_in_landscape() {
    welcome_shown(LANDSCAPE);
}

fn welcome_shown(size: PhysicalSize) {
    let ui = Ui::welcome(size);

    assert_that!(ui.has(EN_ROW)).is_true();
    assert_that!(ui.has(FR_ROW)).is_true();
    assert_that!(ui.home_shown()).is_false();
}

#[test]
fn ui_welcome_pick_english_opens_home_in_portrait() {
    pick_english(PORTRAIT);
}

#[test]
fn ui_welcome_pick_english_opens_home_in_landscape() {
    pick_english(LANDSCAPE);
}

fn pick_english(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    ui.tap_id(EN_ROW, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["choose-language en".to_owned()]);
    assert_that!(ui.language() == Language::En).is_true();
    assert_that!(ui.home_shown()).is_true();
    assert_that!(ui.has(EN_ROW)).is_false();
    // The Accueil is on: BOOT opens Podcasts, then its show.
    ui.boot();
    ui.boot();
    assert_that!(ui.calls().last().cloned()).is_equal_to(Some("select-show 1".to_owned()));
    // And the interface speaks English.
    let clock = ui.window.global::<Tr>().invoke_status_clock(false, -1);
    assert_that!(clock.as_str()).is_equal_to("--:--");
}

#[test]
fn ui_welcome_boot_picks_focused_row_in_portrait() {
    boot_picks(PORTRAIT);
}

#[test]
fn ui_welcome_boot_picks_focused_row_in_landscape() {
    boot_picks(LANDSCAPE);
}

fn boot_picks(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["choose-language fr".to_owned()]);
    assert_that!(ui.language() == Language::Fr).is_true();
    assert_that!(ui.home_shown()).is_true();
    ui.boot();
    ui.boot();
    assert_that!(ui.calls().last().cloned()).is_equal_to(Some("select-show 1".to_owned()));
}

#[test]
fn ui_welcome_pwr_does_nothing_in_portrait() {
    pwr_does_nothing(PORTRAIT);
}

#[test]
fn ui_welcome_pwr_does_nothing_in_landscape() {
    pwr_does_nothing(LANDSCAPE);
}

fn pwr_does_nothing(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    ui.pwr();

    assert_that!(ui.calls()).is_empty();
    // Still the welcome, and the screen did not blank: BOOT picks.
    ui.boot();
    assert_that!(ui.calls()).is_equal_to(vec!["choose-language fr".to_owned()]);
}

#[test]
fn ui_settings_language_opens_the_list_in_portrait() {
    settings_opens_list(PORTRAIT);
}

#[test]
fn ui_settings_language_opens_the_list_in_landscape() {
    settings_opens_list(LANDSCAPE);
}

fn settings_opens_list(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.open_language();

    assert_that!(ui.has(EN_ROW)).is_true();
    // The list, not the Library: BOOT picks the focused (current) row.
    ui.boot();
    ui.pwr(); // Paramètres.
    ui.pwr(); // The Accueil.
    ui.boot(); // Podcasts.
    ui.boot();
    assert_that!(ui.calls()).is_equal_to(vec![
        "choose-language fr".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

#[test]
fn ui_settings_language_header_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.open_language();
    ui.tap_id("LanguageList::header", 0);
    ui.pwr(); // Paramètres to the Accueil.
    ui.boot(); // Podcasts.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_settings_language_switch_is_live_in_portrait() {
    switch_is_live(PORTRAIT);
}

#[test]
fn ui_settings_language_switch_is_live_in_landscape() {
    switch_is_live(LANDSCAPE);
}

fn switch_is_live(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.open_language();
    assert_that!(ui.language_title()).is_equal_to("Langue".to_owned());
    assert_that!(ui.row_checked(FR_ROW)).is_true();
    assert_that!(ui.row_checked(EN_ROW)).is_false();

    ui.tap_id(EN_ROW, 0);
    assert_that!(ui.calls()).is_equal_to(vec!["choose-language en".to_owned()]);
    assert_that!(ui.language_title()).is_equal_to("Language".to_owned());
    assert_that!(ui.row_checked(EN_ROW)).is_true();
    assert_that!(ui.row_checked(FR_ROW)).is_false();

    ui.tap_id(FR_ROW, 0);
    assert_that!(ui.language_title()).is_equal_to("Langue".to_owned());
    assert_that!(ui.row_checked(FR_ROW)).is_true();
    assert_that!(ui.row_checked(EN_ROW)).is_false();
    // Still on the list: PWR goes to Paramètres, not the Accueil.
    ui.pwr();
    ui.pwr();
    ui.boot();
    ui.boot();
    assert_that!(ui.calls().last().cloned()).is_equal_to(Some("select-show 1".to_owned()));
}

#[test]
fn ui_settings_language_focus_starts_on_the_current_language() {
    let ui = settings_ui(PORTRAIT);
    ui.window.global::<Pod>().set_language(Language::En);
    ui.open_language();
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["choose-language en".to_owned()]);
}

#[test]
fn ui_language_rows_fit_in_portrait() {
    rows_fit(PORTRAIT);
}

#[test]
fn ui_language_rows_fit_in_landscape() {
    rows_fit(LANDSCAPE);
}

/// Both rows sit inside the window, one under the other, 48 px targets.
fn rows_fit(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    let (w, h) = (size.width as f32, size.height as f32);
    let rows = [FR_ROW, EN_ROW].map(|id| ui.element(id, 0));
    for row in &rows {
        let (at, s) = (row.absolute_position(), row.size());
        assert_that!(s.height).is_greater_than_or_equal_to(48.0);
        assert_that!(at.x).is_greater_than_or_equal_to(0.0);
        assert_that!(at.x + s.width).is_less_than_or_equal_to(w);
        assert_that!(at.y + s.height).is_less_than_or_equal_to(h);
    }
    let first = rows[0].absolute_position().y + rows[0].size().height;
    assert_that!(first).is_less_than_or_equal_to(rows[1].absolute_position().y);
}

// Regression (t-415): a ring over the welcome must stop on BOOT and leave
// the welcome in place; the ring covers the rows, so a tap on one picks
// nothing.
#[test]
fn ui_welcome_ring_covers_welcome_in_portrait() {
    ring_covers_welcome(PORTRAIT);
}

#[test]
fn ui_welcome_ring_covers_welcome_in_landscape() {
    ring_covers_welcome(LANDSCAPE);
}

fn ring_covers_welcome(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Ringing);
    ui.tap_id(EN_ROW, 0);
    assert_that!(ui.calls()).is_empty();

    ui.boot(); // Arrêter.
    ui.boot(); // The welcome again: its focused row.

    assert_that!(ui.calls()).is_equal_to(vec![
        "alarm-stop".to_owned(),
        "choose-language fr".to_owned(),
    ]);
}

// Regression (t-415): Arrêter on an alarm that played an episode opened
// Lecture by assigning `screen`, which skipped the welcome of an upgraded
// pod (an alarm stored, no language) and cut `screen`'s binding to
// `Pod.language-chosen`. The welcome stays, and the binding with it.
#[test]
fn ui_welcome_stays_after_an_alarm_episode_stops_in_portrait() {
    welcome_stays_after_an_alarm_episode_stops(PORTRAIT);
}

#[test]
fn ui_welcome_stays_after_an_alarm_episode_stops_in_landscape() {
    welcome_stays_after_an_alarm_episode_stops(LANDSCAPE);
}

fn welcome_stays_after_an_alarm_episode_stops(size: PhysicalSize) {
    let ui = Ui::welcome(size);
    let pod = ui.window.global::<Pod>();
    pod.set_now_playing(101);
    pod.set_playback(PlaybackState::Playing);
    pod.set_alarm_ring(AlarmRing::Ringing);

    ui.boot(); // Arrêter.
    ui.boot(); // The welcome again: its focused row, not Lecture's resume.
    assert_that!(ui.calls()).is_equal_to(vec![
        "alarm-stop".to_owned(),
        "choose-language fr".to_owned(),
    ]);
}

// Regression (t-415): the same stop leaves `screen` bound, so a language
// stored behind the UI's back still opens the Accueil.
#[test]
fn ui_welcome_binding_survives_an_alarm_episode_stop() {
    let ui = Ui::welcome(PORTRAIT);
    let pod = ui.window.global::<Pod>();
    pod.set_now_playing(101);
    pod.set_playback(PlaybackState::Playing);
    pod.set_alarm_ring(AlarmRing::Ringing);
    ui.boot(); // Arrêter.

    pod.set_language_chosen(true);
    assert_that!(ui.home_shown()).is_true();
}

// Regression (t-415): the status bar's house (t-428) must not skip the
// first-boot language choice; it shows again on the Accueil's modules.
#[test]
fn ui_welcome_has_no_home_icon() {
    let ui = Ui::welcome(PORTRAIT);
    let houses = || ElementHandle::find_by_element_id(&ui.window, "StatusBar::home-tap").count();
    assert_that!(houses()).is_equal_to(0);

    ui.tap_id(FR_ROW, 0);
    ui.tap_id("Home::podcasts", 0);
    assert_that!(houses()).is_equal_to(1);
}
