//! Supprimer tous les épisodes (t-384): the Paramètres row and its
//! confirmation. Only Supprimer erases; Annuler, BOOT, PWR, the header and
//! a removed card and the 30 s timeout go back to Paramètres.
//!
//! On Paramètres, PWR goes back to the Accueil (t-428), where BOOT opens
//! Podcasts and a second BOOT the show (`select-show 1`); still on the
//! confirmation, the same three keys leave no call: the tests tell the two
//! screens apart that way.
//!
//! Then the erase's banner (t-394): `Pod.erase-state` running or failed.

use std::time::Duration;

use i_slint_backend_testing::mock_elapsed_time;

use super::settings::settings_ui;
use super::*;
use crate::EraseState;

const ROW: &str = "Settings::erase";
const CONFIRM: &str = "Confirm::confirm-button";
const CANCEL: &str = "Confirm::cancel-button";
const HEADER: &str = "Confirm::header";

impl Ui {
    /// Opens the confirmation from Paramètres.
    fn ask_erase(&self) {
        self.open_settings();
        self.tap_last_settings_row(ROW);
    }

    /// PWR then BOOT twice, the screen probe: from Paramètres they log
    /// `select-show 1` (the Accueil, Podcasts, then the show), from the
    /// question nothing (Paramètres, where BOOT does nothing).
    fn pwr_then_boot(&self) {
        self.pwr();
        self.boot();
        self.boot();
    }
}

fn library_then_show() -> Vec<String> {
    vec!["select-show 1".to_owned()]
}

#[test]
fn ui_erase_confirmed_erases_and_goes_home() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.tap_id(CONFIRM, 0);
    assert_that!(ui.home_shown()).is_true();
    ui.boot(); // The Accueil: open Podcasts.
    ui.boot(); // Open the show.

    assert_that!(ui.calls()).is_equal_to(vec!["erase-all".to_owned(), "select-show 1".to_owned()]);
}

#[test]
fn ui_erase_confirmed_in_landscape_erases_all() {
    let ui = settings_ui(LANDSCAPE);
    ui.ask_erase();
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["erase-all".to_owned()]);
}

#[test]
fn ui_erase_cancelled_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.tap_id(CANCEL, 0);
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_erase_boot_cancels_never_deletes() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.boot(); // Annuler holds the focus.
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_erase_pwr_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.pwr();
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_erase_header_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.tap_id(HEADER, 0);
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

#[test]
fn ui_erase_stays_open_before_the_timeout() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    mock_elapsed_time(Duration::from_secs(29));
    ui.pwr_then_boot(); // PWR: Paramètres; BOOT does nothing there.

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_erase_timeout_goes_back_to_settings_without_deleting() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    mock_elapsed_time(Duration::from_secs(31));
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

// The timer restarts with each opening: a second question gets its 30 s.
#[test]
fn ui_erase_timeout_restarts_on_each_opening() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    mock_elapsed_time(Duration::from_secs(20));
    ui.pwr(); // Paramètres.
    ui.tap_id(ROW, 0);
    mock_elapsed_time(Duration::from_secs(20));
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["erase-all".to_owned()]);
}

#[test]
fn ui_erase_without_a_card_cannot_delete() {
    let ui = settings_ui(PORTRAIT);
    ui.pod().set_storage_ready(false);
    ui.ask_erase();
    ui.tap_id(CONFIRM, 0); // Greyed: ignored, still on the question.
    ui.pod().set_storage_ready(true);
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["erase-all".to_owned()]);
}

#[test]
fn ui_erase_card_removed_goes_back_to_settings() {
    let ui = settings_ui(PORTRAIT);
    ui.ask_erase();
    ui.pod().set_storage_ready(false);
    ui.settle();
    // Card back in: the erase screen already went back to Settings, so PWR
    // goes to the Accueil, then BOOT opens Podcasts and BOOT the show.
    ui.pod().set_storage_ready(true);
    ui.pwr_then_boot();

    assert_that!(ui.calls()).is_equal_to(library_then_show());
}

const ERASING: &str = "Suppression des épisodes…";
const ERASE_FAILED: &str = "Suppression des épisodes interrompue";

fn erase_state(ui: &Ui, state: EraseState) {
    ui.pod().set_erase_state(state);
    ui.settle();
}

#[test]
fn ui_erase_running_shows_a_banner_until_idle() {
    let ui = settings_ui(PORTRAIT);
    erase_state(&ui, EraseState::Erasing);
    assert_that!(ui.banner()).is_equal_to(Some(ERASING.to_owned()));
    assert_that!(ui.closable()).is_equal_to(0);

    erase_state(&ui, EraseState::Idle);
    assert_that!(ui.banner()).is_none();
}

#[test]
fn ui_erase_failed_banner_closes_until_the_state_changes() {
    let ui = settings_ui(PORTRAIT);
    erase_state(&ui, EraseState::Failed);
    assert_that!(ui.banner()).is_equal_to(Some(ERASE_FAILED.to_owned()));
    assert_that!(ui.closable()).is_equal_to(1);

    ui.close_banner();
    ui.settle();
    assert_that!(ui.banner()).is_none();

    // Retried: running, then failing again, opens it again.
    erase_state(&ui, EraseState::Erasing);
    assert_that!(ui.banner()).is_equal_to(Some(ERASING.to_owned()));
    erase_state(&ui, EraseState::Failed);
    assert_that!(ui.banner()).is_equal_to(Some(ERASE_FAILED.to_owned()));
}

#[test]
fn ui_erase_banners_rank_between_the_battery_and_the_network() {
    let ui = settings_ui(PORTRAIT);
    ui.pod().set_network(NetworkState::Offline);
    erase_state(&ui, EraseState::Erasing);
    assert_that!(ui.banner()).is_equal_to(Some(ERASING.to_owned()));

    erase_state(&ui, EraseState::Failed);
    assert_that!(ui.banner()).is_equal_to(Some(ERASE_FAILED.to_owned()));

    ui.pod().set_battery_percent(8);
    ui.settle();
    assert_that!(ui.banner()).is_equal_to(Some("8 % · branche-moi bientôt".to_owned()));
}

#[test]
fn ui_erase_failed_banner_closed_opens_again_after_idle() {
    let ui = settings_ui(PORTRAIT);
    erase_state(&ui, EraseState::Failed);
    ui.close_banner();
    erase_state(&ui, EraseState::Failed); // No change: stays closed.
    assert_that!(ui.banner()).is_none();

    erase_state(&ui, EraseState::Idle);
    erase_state(&ui, EraseState::Failed);
    assert_that!(ui.banner()).is_equal_to(Some(ERASE_FAILED.to_owned()));
}

// A request failing again leaves `failed` as it was: the request itself
// opens the closed banner.
#[test]
fn ui_erase_request_failing_again_opens_the_closed_banner() {
    let ui = settings_ui(PORTRAIT);
    erase_state(&ui, EraseState::Failed);
    ui.close_banner();
    ui.settle();
    ui.ask_erase();
    ui.tap_id(CONFIRM, 0);
    ui.settle();
    // Back on the Accueil, which shows the banner (t-428).
    assert_that!(ui.home_shown()).is_true();

    assert_that!(ui.banner()).is_equal_to(Some(ERASE_FAILED.to_owned()));
}
