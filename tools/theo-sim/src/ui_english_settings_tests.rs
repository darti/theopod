//! Paramètres ("Settings"), its Wi-Fi screen and the keyboard in English
//! (t-415). Each text is checked in both languages, in portrait and in
//! landscape.
//!
//! A `Text` has no accessible label in the testing backend: the tests read
//! the `*Copy` globals the screens bind to. With `THEO_SIM_SNAPSHOT_DIR` set,
//! the `scene_*` tests save a PNG of each screen in both orientations.

use super::english_library::{both, pair, snap, snapshot_dir};
use super::settings::settings_ui;
use super::wifi::Air;
use super::*;
use crate::{KeyboardCopy, SettingsCopy, WifiCopy, WifiState};
use theo_sim::Scenario;

/// Runs `$name` in portrait and in landscape: one Slint backend per thread,
/// so one window per test.
macro_rules! sizes {
    ($name:ident) => {
        mod $name {
            #[test]
            fn in_portrait() {
                super::$name(super::PORTRAIT);
            }
            #[test]
            fn in_landscape() {
                super::$name(super::LANDSCAPE);
            }
        }
    };
}

/// Tall enough for the stored network out of range, last of the rows.
const TALL: PhysicalSize = PhysicalSize::new(368, 640);
/// A wrong but valid password.
const WRONG: &str = "theo4321";

fn english_settings_rows_in_both_orientations(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.set_language(Language::En);
    ui.open_settings();
    let copy = ui.window.global::<SettingsCopy>();

    // The first row shows, the last one once the list scrolls (t-452).
    assert_that!(ui.has_id("Settings::language")).is_true();
    ui.scroll(10_000.0);
    assert_that!(ui.has_id("Settings::reset")).is_true();
    assert_that!(both(&ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Paramètres", "Settings"));
    assert_that!(both(&ui, |_| copy.invoke_language().to_string()))
        .is_equal_to(pair("Langue", "Language"));
    assert_that!(both(&ui, |_| copy.invoke_wifi().to_string())).is_equal_to(pair("Wi-Fi", "Wi-Fi"));
    assert_that!(both(&ui, |_| copy.invoke_add_show().to_string()))
        .is_equal_to(pair("Ajouter une émission", "Add a show"));
    assert_that!(both(&ui, |_| copy.invoke_erase().to_string()))
        .is_equal_to(pair("Supprimer tous les épisodes", "Delete all episodes"));
    assert_that!(both(&ui, |_| copy.invoke_reset().to_string()))
        .is_equal_to(pair("Réinitialiser l'appareil", "Reset the device"));
}
sizes!(english_settings_rows_in_both_orientations);

fn english_wifi_screen_in_both_orientations(size: PhysicalSize) {
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.open();
    let copy = air.ui.window.global::<WifiCopy>();

    assert_that!(air.ui.count("Wifi")).is_equal_to(1);
    assert_that!(both(&air.ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Wi-Fi", "Wi-Fi"));
    assert_that!(both(&air.ui, |_| copy.invoke_nearby_heading().to_string()))
        .is_equal_to(pair("Réseaux à proximité", "Nearby networks"));
    assert_that!(both(&air.ui, |_| copy.invoke_forget().to_string()))
        .is_equal_to(pair("Oublier", "Forget"));
    assert_that!(both(&air.ui, |_| copy.invoke_password().to_string()))
        .is_equal_to(pair("Mot de passe", "Password"));
    assert_that!(both(&air.ui, |_| copy.invoke_out_of_range().to_string()))
        .is_equal_to(pair("Hors de portée", "Out of range"));
}
sizes!(english_wifi_screen_in_both_orientations);

#[test]
fn english_wifi_states_and_failures() {
    let air = Air::new(Scenario::Normal);
    let copy = air.ui.window.global::<WifiCopy>();
    let state = |state, current: &str| copy.invoke_state(state, current.into()).to_string();

    assert_that!(both(&air.ui, |_| state(WifiState::Connecting, "")))
        .is_equal_to(pair("Connexion…", "Connecting…"));
    assert_that!(both(&air.ui, |_| state(WifiState::Connected, "Maison-Box")))
        .is_equal_to(pair("Connecté", "Connected"));
    assert_that!(both(&air.ui, |_| state(WifiState::Offline, "")))
        .is_equal_to(pair("Hors ligne", "Offline"));
    assert_that!(both(&air.ui, |_| copy
        .invoke_failure(WifiState::WrongPassword)
        .to_string()))
    .is_equal_to(pair("Mot de passe incorrect", "Wrong password"));
    assert_that!(both(&air.ui, |_| copy
        .invoke_failure(WifiState::Unreachable)
        .to_string()))
    .is_equal_to(pair("Réseau injoignable", "Network unreachable"));
    assert_that!(both(&air.ui, |_| copy
        .invoke_failure(WifiState::Offline)
        .to_string()))
    .is_equal_to(pair("", ""));
    assert_that!(both(&air.ui, |_| copy.invoke_off().to_string())).is_equal_to(pair(
        "Wi-Fi coupé pour économiser la batterie. Tes réseaux sont gardés.",
        "Wi-Fi is off to save battery. Your networks are kept.",
    ));
    assert_that!(both(&air.ui, |_| copy.invoke_nearby(true, 3).to_string()))
        .is_equal_to(pair("Recherche…", "Scanning…"));
    assert_that!(both(&air.ui, |_| copy.invoke_nearby(false, 0).to_string()))
        .is_equal_to(pair("Aucun réseau trouvé", "No networks found"));
    assert_that!(both(&air.ui, |_| copy.invoke_nearby(false, 2).to_string()))
        .is_equal_to(pair("", ""));
}

#[test]
fn english_keyboard_names_the_space_key() {
    let ui = settings_ui(PORTRAIT);
    let copy = ui.window.global::<KeyboardCopy>();

    assert_that!(both(&ui, |_| copy.invoke_space().to_string()))
        .is_equal_to(pair("espace", "space"));
}

fn scene_settings(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = settings_ui(size);
    ui.set_language(Language::En);
    ui.open_settings();
    snap(&ui, "settings");
}
sizes!(scene_settings);

fn scene_wifi(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.join("Café");
    air.open();
    snap(&air.ui, "wifi");
}
sizes!(scene_wifi);

fn scene_wifi_off(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.open();
    air.ui.tap_id("Wifi::power", 0);
    air.sync();
    snap(&air.ui, "wifi-off");
}
sizes!(scene_wifi_off);

fn scene_wifi_away(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::NoWifi, size);
    air.ui.set_language(Language::En);
    air.open();
    air.run(5);
    snap(&air.ui, "wifi-away");
}
sizes!(scene_wifi_away);

#[test]
fn scene_wifi_away_row_tall() {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, TALL);
    air.ui.set_language(Language::En);
    air.open();
    snap(&air.ui, "wifi-away-row");
}

fn scene_wifi_keyboard(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.open();
    air.tap_row("Livebox-12AB");
    snap(&air.ui, "wifi-keyboard");
}
sizes!(scene_wifi_keyboard);

fn scene_wifi_refused(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(30); // Refused: the keyboard comes back with its message.
    snap(&air.ui, "wifi-refused");
}
sizes!(scene_wifi_refused);

fn scene_wifi_connecting(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let air = Air::sized(Scenario::Normal, size);
    air.ui.set_language(Language::En);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("theo1234");
    air.ok(); // Connecting: the answer has not come yet.
    snap(&air.ui, "wifi-connecting");
}
sizes!(scene_wifi_connecting);
