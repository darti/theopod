//! Réinitialiser l'appareil (t-445): the last Paramètres row and its
//! confirmation. Only Réinitialiser calls `factory-reset`; Annuler, BOOT,
//! PWR, the header and the 30 s timeout go back to Paramètres.
//!
//! As in `ui_erase_tests.rs`, PWR then BOOT twice tells the screens apart:
//! from Paramètres they log `select-show 1`, from the question nothing.

use std::time::Duration;

use i_slint_backend_testing::mock_elapsed_time;
use slint::ComponentHandle;

use super::settings::settings_ui;
use super::*;
use crate::ResetCopy;

const ROW: &str = "Settings::reset";
const CONFIRM: &str = "Confirm::confirm-button";
const CANCEL: &str = "Confirm::cancel-button";
const HEADER: &str = "Confirm::header";

impl Ui {
    /// Opens the confirmation from Paramètres.
    fn ask_reset(&self) {
        self.open_settings();
        self.tap_last_settings_row(ROW);
    }

    fn pwr_then_boot_twice(&self) {
        self.pwr();
        self.boot();
        self.boot();
    }
}

fn library_then_show() -> Vec<String> {
    vec!["select-show 1".to_owned()]
}

#[test]
fn ui_reset_confirmed_calls_factory_reset_and_shows_the_welcome() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    ui.tap_id(CONFIRM, 0);
    // The welcome: a language row chooses, then the Accueil opens.
    ui.tap_id("LanguageList::en-row", 0);

    assert_that!(ui.calls()).is_equal_to(vec![
        "factory-reset".to_owned(),
        "choose-language en".to_owned(),
    ]);
    assert_that!(ui.home_shown()).is_true();
}

#[test]
fn ui_reset_confirmed_in_landscape_calls_factory_reset() {
    let ui = settings_ui(LANDSCAPE);
    ui.ask_reset();
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["factory-reset".to_owned()]);
}

#[test]
fn ui_reset_cancelled_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    ui.tap_id(CANCEL, 0);
    ui.pwr_then_boot_twice();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_reset_boot_cancels_never_resets() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    ui.boot(); // Annuler holds the focus: back to Paramètres.
    ui.pwr_then_boot_twice();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_reset_pwr_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    ui.pwr(); // Paramètres.
    ui.pwr_then_boot_twice();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_reset_header_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    ui.tap_id(HEADER, 0);
    ui.pwr_then_boot_twice();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_reset_timeout_goes_back_to_settings_without_resetting() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    mock_elapsed_time(Duration::from_secs(31));
    ui.pwr_then_boot_twice();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_reset_stays_open_before_the_timeout() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_reset();
    mock_elapsed_time(Duration::from_secs(29));
    ui.pwr_then_boot_twice(); // PWR: Paramètres; BOOT does nothing there.

    assert_that!(ui.calls()).is_empty();
}

// Without a card only the settings are erased: the reset does not wait.
#[test]
fn ui_reset_without_a_card_still_resets() {
    let ui = settings_ui(PORTRAIT);
    ui.pod().set_storage_ready(false);
    ui.ask_reset();
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["factory-reset".to_owned()]);
}

#[test]
fn ui_reset_copy_in_both_languages() {
    let ui = settings_ui(PORTRAIT);
    let copy = ui.window.global::<ResetCopy>();
    let texts = || {
        [
            copy.invoke_title(),
            copy.invoke_question(),
            copy.invoke_body(),
            copy.invoke_cancel(),
            copy.invoke_confirm(),
        ]
        .map(|text| text.to_string())
    };

    assert_that!(texts()).is_equal_to([
        "Réinitialiser".to_owned(),
        "Réinitialiser l'appareil\u{a0}?".to_owned(),
        "Réseaux Wi-Fi, langue, émissions et épisodes seront effacés. L'appareil redémarre."
            .to_owned(),
        "Annuler".to_owned(),
        "Réinitialiser".to_owned(),
    ]);
    ui.set_language(Language::En);
    assert_that!(texts()).is_equal_to([
        "Reset".to_owned(),
        "Reset the device?".to_owned(),
        "Wi-Fi networks, language, shows and episodes will be erased. The device restarts."
            .to_owned(),
        "Cancel".to_owned(),
        "Reset".to_owned(),
    ]);
}
