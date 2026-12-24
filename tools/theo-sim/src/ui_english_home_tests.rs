//! The Accueil (t-428) and Ajouter une émission (t-343) in English
//! (t-415). Each text is checked in both languages, in portrait and in
//! landscape.
//!
//! A `Text` has no accessible label in the testing backend: the tests read
//! the `*Copy` globals the screens bind to. With `THEO_SIM_SNAPSHOT_DIR` set,
//! the `scene_*` tests save a PNG of each screen in both orientations.

use super::english_library::{both, pair, snap, snapshot_dir};
use super::search::Host;
use super::*;
use crate::{EraseState, HomeCopy, NetworkState, Notices, SearchCopy};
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

/// The Accueil, one downloaded episode, nothing playing.
fn home(size: PhysicalSize) -> Ui {
    Ui::at_home(vec![episode(101, DownloadState::Downloaded)], size)
}

/// Episode 101 playing.
fn playing(ui: &Ui) {
    let pod = ui.pod();
    pod.set_now_playing(101);
    pod.set_now_playing_title("Episode 101".into());
    pod.set_playback(PlaybackState::Playing);
    ui.settle();
}

fn english_home_tiles_in_both_orientations(size: PhysicalSize) {
    let ui = home(size);
    ui.set_language(Language::En);
    let copy = ui.window.global::<HomeCopy>();

    assert_that!(ui.home_shown()).is_true();
    assert_that!(both(&ui, |_| copy.invoke_podcasts().to_string()))
        .is_equal_to(pair("Podcasts", "Podcasts"));
    assert_that!(both(&ui, |_| copy.invoke_alarm().to_string()))
        .is_equal_to(pair("Réveil", "Alarm"));
    assert_that!(both(&ui, |_| copy.invoke_player().to_string()))
        .is_equal_to(pair("Lecture", "Player"));
    assert_that!(both(&ui, |_| copy.invoke_settings().to_string()))
        .is_equal_to(pair("Paramètres", "Settings"));
    assert_that!(both(&ui, |_| copy.invoke_nothing_playing().to_string()))
        .is_equal_to(pair("Rien en cours", "Not playing"));
    assert_that!(both(&ui, |_| copy.invoke_wifi().to_string())).is_equal_to(pair("Wi-Fi", "Wi-Fi"));
    assert_that!(both(&ui, |_| copy.invoke_wifi_state(true).to_string()))
        .is_equal_to(pair("Allumé", "On"));
    assert_that!(both(&ui, |_| copy.invoke_wifi_state(false).to_string()))
        .is_equal_to(pair("Coupé", "Off"));
    assert_that!(both(&ui, |_| copy.invoke_power_off().to_string()))
        .is_equal_to(pair("Éteindre", "Turn off"));
    assert_that!(both(&ui, |_| copy.invoke_power_hint().to_string()))
        .is_equal_to(pair("BOOT rallume", "BOOT restarts"));
}
sizes!(english_home_tiles_in_both_orientations);

fn english_home_notice_chip_in_both_orientations(size: PhysicalSize) {
    let ui = home(size);
    let pod = ui.pod();
    let short = |ui: &Ui| ui.window.global::<Notices>().get_short_text().to_string();

    pod.set_network(NetworkState::Connecting);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("Connexion…", "Connecting…"));
    pod.set_network(NetworkState::Offline);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("Hors ligne", "Offline"));
    pod.set_erase_state(EraseState::Erasing);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("Efface…", "Deleting…"));
    pod.set_erase_state(EraseState::Failed);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("Non effacé", "Not deleted"));
    pod.set_battery_known(true);
    pod.set_battery_percent(8);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("Branche-moi", "Plug me in"));
    // Plugging in counts only past the first second.
    pod.set_erase_state(EraseState::Idle);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
    pod.set_charging(true);
    ui.settle();
    assert_that!(both(&ui, short)).is_equal_to(pair("En charge", "Charging"));
}
sizes!(english_home_notice_chip_in_both_orientations);

fn english_search_screen_in_both_orientations(size: PhysicalSize) {
    let host = Host::sized(Scenario::Normal, size);
    host.ui.set_language(Language::En);
    host.search("odys");
    let ui = &host.ui;
    let copy = ui.window.global::<SearchCopy>();

    assert_that!(host.count("row")).is_equal_to(3);
    assert_that!(both(ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Ajouter une émission", "Add a show"));
    assert_that!(both(ui, |_| copy.invoke_submit().to_string()))
        .is_equal_to(pair("Rechercher", "Search"));
    assert_that!(both(ui, |_| copy.invoke_searching().to_string()))
        .is_equal_to(pair("Recherche…", "Searching…"));
    assert_that!(both(ui, |_| copy.invoke_add().to_string())).is_equal_to(pair("Ajouter", "Add"));
    assert_that!(both(ui, |_| copy.invoke_followed().to_string()))
        .is_equal_to(pair("Suivie", "Following"));
}
sizes!(english_search_screen_in_both_orientations);

#[test]
fn english_search_messages() {
    let host = Host::sized(Scenario::Normal, PORTRAIT);
    let ui = &host.ui;
    let copy = ui.window.global::<SearchCopy>();

    assert_that!(both(ui, |_| copy.invoke_none().to_string()))
        .is_equal_to(pair("Aucune émission trouvée", "No shows found"));
    assert_that!(both(ui, |_| copy.invoke_offline().to_string())).is_equal_to(pair(
        "Pas de Wi-Fi : connecte le pod dans Paramètres › Wi-Fi",
        "No Wi-Fi: connect the pod in Settings › Wi-Fi",
    ));
    assert_that!(both(ui, |_| copy.invoke_failed().to_string()))
        .is_equal_to(pair("La recherche n'a pas abouti", "The search failed"));
    assert_that!(both(ui, |_| copy.invoke_retry().to_string()))
        .is_equal_to(pair("Réessayer", "Try again"));
    assert_that!(both(ui, |_| copy.invoke_follow_failed().to_string())).is_equal_to(pair(
        "Impossible d'ajouter l'émission",
        "Couldn't add the show",
    ));
}

fn scene_home(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = home(size);
    ui.set_language(Language::En);
    snap(&ui, "home");
}
sizes!(scene_home);

/// The second page (t-495), in both languages.
fn scene_home_second_page(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = home(size);
    let (x, y) = (size.width as f32 / 2.0, size.height as f32 / 2.0);
    ui.drag((x, y), &[(x - 40.0, y), (x - 120.0, y)]);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(300));
    snap(&ui, "home-page-2-fr");
    ui.set_language(Language::En);
    ui.pod().set_wifi_on(false);
    snap(&ui, "home-page-2");
}
sizes!(scene_home_second_page);

/// The coloured tiles (t-495): a set alarm in corail, new episodes.
fn scene_home_alarm_set(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = home(size);
    let pod = ui.pod();
    pod.set_unplayed_total(22);
    pod.set_alarm_enabled(true);
    pod.set_alarm_periodicity(crate::AlarmPeriodicity::EveryWeek);
    pod.set_alarm_next_day(1); // Tuesday.
    pod.set_alarm_next_minute(7 * 60 + 5);
    snap(&ui, "home-alarm-set");
    pod.set_alarm_low_battery_risk(true);
    snap(&ui, "home-alarm-risk");
}
sizes!(scene_home_alarm_set);

/// The Accueil's notice chips (t-495), beside the widest clock.
fn scene_home_notices(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = home(size);
    let pod = ui.pod();
    pod.set_clock_synced(true);
    pod.set_clock_minute(20 * 60 + 48);
    for (language, tag) in [(Language::Fr, "fr"), (Language::En, "en")] {
        ui.set_language(language);
        pod.set_network(NetworkState::Connecting);
        snap(&ui, &format!("home-connecting-{tag}"));
        pod.set_network(NetworkState::Offline);
        snap(&ui, &format!("home-offline-{tag}"));
        pod.set_erase_state(EraseState::Failed);
        ui.settle();
        snap(&ui, &format!("home-not-erased-{tag}"));
        pod.set_erase_state(EraseState::Idle);
        ui.settle();
    }
}
sizes!(scene_home_notices);

fn scene_home_playing(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = home(size);
    ui.set_language(Language::En);
    playing(&ui);
    snap(&ui, "home-playing");
}
sizes!(scene_home_playing);

fn scene_library_no_show(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    ui.shows.clear();
    ui.settle();
    snap(&ui, "library-no-show");
}
sizes!(scene_library_no_show);

/// The screen after a search for `query`, in English.
fn search_scene(size: PhysicalSize, query: &str, label: &str) {
    if snapshot_dir().is_none() {
        return;
    }
    let host = Host::sized(Scenario::Normal, size);
    host.ui.set_language(Language::En);
    host.search(query);
    snap(&host.ui, label);
}

fn scene_search_results(size: PhysicalSize) {
    search_scene(size, "odys", "search-results");
}
sizes!(scene_search_results);

fn scene_search_none(size: PhysicalSize) {
    search_scene(size, "zzz", "search-none");
}
sizes!(scene_search_none);

fn scene_search_offline(size: PhysicalSize) {
    search_scene(size, "offline", "search-offline");
}
sizes!(scene_search_offline);

fn scene_search_failed(size: PhysicalSize) {
    search_scene(size, "panne", "search-failed");
}
sizes!(scene_search_failed);

fn scene_search_no_time(size: PhysicalSize) {
    search_scene(size, "heure", "search-no-time");
}
sizes!(scene_search_no_time);

fn scene_search_searching(size: PhysicalSize) {
    search_scene(size, "lent", "search-searching");
}
sizes!(scene_search_searching);

fn scene_search_keyboard(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let host = Host::sized(Scenario::Normal, size);
    host.ui.set_language(Language::En);
    host.open();
    snap(&host.ui, "search-keyboard");
}
sizes!(scene_search_keyboard);
