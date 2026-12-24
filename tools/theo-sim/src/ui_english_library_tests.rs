//! The library and playback screens in English (t-415): the Library and its
//! full screens, Années and Mois, Épisodes and its rows, Lecture and the
//! mini-player, Ne plus suivre, Supprimer tous les épisodes and the banners.
//! Each text is checked in both languages, each plural at 0, 1 and 2.
//!
//! A `Text` has no accessible label in the testing backend: the tests read
//! the `*Copy` globals and the formatting functions the screens bind to.
//! With `THEO_SIM_SNAPSHOT_DIR` set, the `scene_*` tests save a PNG of
//! each screen in both orientations.

use std::path::PathBuf;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

use super::settings::settings_ui;
use super::*;
use crate::{
    EpisodeCopy, EraseCopy, EraseState, Format, LibraryCopy, Lookup, MiniPlayerCopy, NoticeKind,
    Notices, PeriodName, PlayerCopy, Tr, UnfollowText,
};

/// Tuesday.
const TUESDAY: i32 = 1;
/// 7h05.
const SEVEN_FIVE: i32 = 7 * 60 + 5;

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

impl Ui {
    pub(super) fn has_id(&self, id: &str) -> bool {
        ElementHandle::find_by_element_id(&self.window, id)
            .next()
            .is_some()
    }

    /// A UI in `language`.
    pub(super) fn speaking(language: Language, size: PhysicalSize) -> Self {
        let ui = Ui::with(
            vec![episode(101, DownloadState::Downloaded)],
            &[],
            &[SHOW],
            size,
        );
        ui.set_language(language);
        ui
    }
}

/// The text a function gives in French then in English.
pub(super) fn both(ui: &Ui, text: impl Fn(&Ui) -> String) -> (String, String) {
    ui.set_language(Language::Fr);
    let fr = text(ui);
    ui.set_language(Language::En);
    (fr, text(ui))
}

pub(super) fn pair(fr: &str, en: &str) -> (String, String) {
    (fr.to_owned(), en.to_owned())
}

fn playlist_summary(ui: &Ui, wide: bool) -> String {
    ui.window
        .global::<Lookup>()
        .invoke_wake_summary(wide)
        .to_string()
}

fn meta(ui: &Ui, episode: Episode, offline: bool) -> String {
    ui.window
        .global::<Format>()
        .invoke_episode_meta(episode, offline)
        .to_string()
}

// The Library is "Podcasts" in both languages since the Accueil (t-428).
fn library_title_is_podcasts_in_both_languages(size: PhysicalSize) {
    let ui = Ui::speaking(Language::En, size);
    let copy = ui.window.global::<LibraryCopy>();

    assert_that!(ui.has_id("Library::header")).is_true();
    assert_that!(copy.get_title().as_str()).is_equal_to("Podcasts");
    ui.set_language(Language::Fr);
    assert_that!(copy.get_title().as_str()).is_equal_to("Podcasts");
}
sizes!(library_title_is_podcasts_in_both_languages);

fn english_library_full_screens_in_both_orientations(size: PhysicalSize) {
    let ui = Ui::speaking(Language::En, size);
    let copy = ui.window.global::<LibraryCopy>();
    ui.pod().set_storage_ready(false);

    assert_that!(ui.count("NoCard")).is_equal_to(1);
    assert_that!(copy.get_no_card_title().as_str()).is_equal_to("No SD card");
    assert_that!(copy.get_no_card_body().as_str()).is_equal_to(
        "Put the microSD card back to find your episodes. The alarm will still ring, with the built-in sound.",
    );
    ui.pod().set_storage_ready(true);
    ui.shows.clear();
    ui.settle();

    assert_that!(ui.count("NoShow")).is_equal_to(1);
    assert_that!(copy.get_no_show_title().as_str()).is_equal_to("No shows");
    assert_that!(copy.get_no_show_body().as_str())
        .is_equal_to("Add a show in Settings › Add a show.");
    ui.set_language(Language::Fr);
    assert_that!(copy.get_no_card_title().as_str()).is_equal_to("Pas de carte SD");
    assert_that!(copy.get_no_show_title().as_str()).is_equal_to("Aucune émission");
}
sizes!(english_library_full_screens_in_both_orientations);

fn library_shows_loading_until_the_first_listing(size: PhysicalSize) {
    // Regression (t-498): before the library was listed once, the pod said
    // "No shows" for minutes over a catalogue still loading.
    let ui = Ui::speaking(Language::En, size);
    let copy = ui.window.global::<LibraryCopy>();
    ui.shows.clear();
    ui.pod().set_shows_listed(false);
    ui.settle();

    assert_that!(ui.count("Loading")).is_equal_to(1);
    assert_that!(ui.count("NoShow")).is_equal_to(0);
    assert_that!(copy.get_loading_title().as_str()).is_equal_to("Loading shows…");
    assert_that!(copy.get_loading_body().as_str()).is_equal_to("This can take a minute.");
    ui.pod().set_storage_ready(false);
    ui.settle();
    assert_that!(ui.count("NoCard")).is_equal_to(1);
    assert_that!(ui.count("Loading")).is_equal_to(0);
    ui.pod().set_storage_ready(true);
    ui.pod().set_shows_listed(true);
    ui.settle();
    assert_that!(ui.count("NoShow")).is_equal_to(1);
    assert_that!(ui.count("Loading")).is_equal_to(0);
    ui.set_language(Language::Fr);
    assert_that!(copy.get_loading_title().as_str()).is_equal_to("Chargement des émissions…");
    assert_that!(copy.get_loading_body().as_str()).is_equal_to("Ça peut prendre une minute.");
}
sizes!(library_shows_loading_until_the_first_listing);

#[test]
fn english_period_names() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let names = ui.window.global::<PeriodName>();
    let text = |f: &dyn Fn(&PeriodName<'_>) -> String| both(&ui, |_| f(&names));

    assert_that!(text(&|n| n.invoke_year(0).to_string())).is_equal_to(pair("Sans date", "No date"));
    assert_that!(text(&|n| n.invoke_year(2024).to_string())).is_equal_to(pair("2024", "2024"));
    assert_that!(text(&|n| n.invoke_month(0).to_string()))
        .is_equal_to(pair("Sans date", "No date"));
    assert_that!(text(&|n| n.invoke_month(3).to_string())).is_equal_to(pair("Mars", "March"));
    assert_that!(text(&|n| n.invoke_month(12).to_string()))
        .is_equal_to(pair("Décembre", "December"));
    assert_that!(text(&|n| n.invoke_full(2024, 3).to_string()))
        .is_equal_to(pair("Mars 2024", "March 2024"));
    assert_that!(text(&|n| n.invoke_full(0, 0).to_string()))
        .is_equal_to(pair("Sans date", "No date"));
}

#[test]
fn english_minutes_in_both_languages_at_zero_one_two() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let minutes = |seconds| {
        both(&ui, |ui| {
            ui.window
                .global::<Format>()
                .invoke_minutes(seconds)
                .to_string()
        })
    };

    // Rounded, at least one: 0 s and 60 s give 1, 120 s gives 2.
    assert_that!(minutes(0)).is_equal_to(pair("1 min", "1 min"));
    assert_that!(minutes(60)).is_equal_to(pair("1 min", "1 min"));
    assert_that!(minutes(120)).is_equal_to(pair("2 min", "2 min"));
}

#[test]
fn english_episode_meta_names_each_state() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let row = |download, percent| Episode {
        download,
        download_percent: percent,
        ..episode(101, DownloadState::Downloaded)
    };
    let started = Episode {
        position_s: 180,
        ..row(DownloadState::Downloaded, 100)
    };
    let played = Episode {
        played: true,
        ..row(DownloadState::Downloaded, 100)
    };

    let cases = [
        (
            row(DownloadState::Failed, 0),
            false,
            ("Échec du téléchargement", "Download failed"),
        ),
        (played, false, ("Écouté · 10 min", "Played · 10 min")),
        (
            row(DownloadState::Queued, 0),
            false,
            ("En attente · 10 min", "Queued · 10 min"),
        ),
        (
            row(DownloadState::Remote, 0),
            false,
            ("Non téléchargé · 10 min", "Not downloaded · 10 min"),
        ),
        (
            row(DownloadState::Downloading, 40),
            false,
            ("40 % · 10 min", "40% · 10 min"),
        ),
        (
            row(DownloadState::Queued, 0),
            true,
            ("Attend le réseau · 10 min", "Needs network · 10 min"),
        ),
        (
            row(DownloadState::Downloading, 40),
            true,
            ("Attend le réseau · 40 %", "Needs network · 40%"),
        ),
        (
            started,
            false,
            ("10 min · reste 7 min", "10 min · 7 min left"),
        ),
        (
            row(DownloadState::Downloaded, 100),
            false,
            ("10 min", "10 min"),
        ),
    ];
    for (episode, offline, (fr, en)) in cases {
        assert_that!(both(&ui, |ui| meta(ui, episode.clone(), offline))).is_equal_to(pair(fr, en));
    }
}

#[test]
fn english_wake_meta_names_each_state() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let row = |download, percent| WakeEpisode {
        download,
        download_percent: percent,
        ..wake_row(101)
    };
    let cases = [
        (
            WakeEpisode {
                next: true,
                ..row(DownloadState::Downloaded, 100)
            },
            false,
            ("prochain", "next"),
        ),
        (
            WakeEpisode {
                played: true,
                ..row(DownloadState::Downloaded, 100)
            },
            false,
            ("Écouté", "Played"),
        ),
        (row(DownloadState::Failed, 0), false, ("Échec", "Failed")),
        (
            row(DownloadState::Queued, 0),
            false,
            ("En attente", "Queued"),
        ),
        (
            row(DownloadState::Queued, 0),
            true,
            ("Attend le réseau", "Needs network"),
        ),
        (row(DownloadState::Downloading, 40), false, ("40 %", "40%")),
        (
            row(DownloadState::Downloading, 40),
            true,
            ("Attend le réseau · 40 %", "Needs network · 40%"),
        ),
        (
            row(DownloadState::Downloaded, 100),
            false,
            ("Prêt", "Ready"),
        ),
    ];
    for (episode, offline, (fr, en)) in cases {
        let got = both(&ui, |ui| {
            ui.window
                .global::<Format>()
                .invoke_wake_meta(episode.clone(), offline)
                .to_string()
        });
        assert_that!(got).is_equal_to(pair(fr, en));
    }
}

#[test]
fn english_playlist_summary_counts_at_zero_one_two() {
    let ui = Ui::speaking(Language::En, PORTRAIT);

    // Nothing in the playlist, then one and two rows, the first one next.
    assert_that!(both(&ui, |ui| playlist_summary(ui, false)))
        .is_equal_to(pair("Vide : son intégré", "Empty: built-in sound"));
    assert_that!(both(&ui, |ui| playlist_summary(ui, true)))
        .is_equal_to(pair("Sonnerie", "Ringtone"));

    ui.wake.push(wake_row(1));
    assert_that!(both(&ui, |ui| playlist_summary(ui, false))).is_equal_to(pair(
        "Rien de prêt : son intégré",
        "Nothing ready: built-in sound",
    ));

    ui.set_next(0);
    assert_that!(both(&ui, |ui| playlist_summary(ui, false)))
        .is_equal_to(pair("1 épisode · prochain : n°1", "1 episode · next: #1"));
    assert_that!(both(&ui, |ui| playlist_summary(ui, true)))
        .is_equal_to(pair("prochain n°1", "next #1"));

    ui.wake.push(wake_row(2));
    assert_that!(both(&ui, |ui| playlist_summary(ui, false)))
        .is_equal_to(pair("2 épisodes · prochain : n°1", "2 episodes · next: #1"));
}

#[test]
fn english_wake_place_names_the_rank() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    ui.wake.push(wake_row(1));
    ui.wake.push(wake_row(2));
    let place = both(&ui, |ui| {
        ui.window
            .global::<Lookup>()
            .invoke_wake_place(2)
            .to_string()
    });

    assert_that!(place).is_equal_to(pair(
        "Émission 1 · n°2 de la playlist",
        "Émission 1 · #2 in the playlist",
    ));
}

#[test]
fn english_episode_buttons() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let copy = ui.window.global::<EpisodeCopy>();
    let texts = |ui: &Ui| {
        let copy = ui.window.global::<EpisodeCopy>();
        format!(
            "{} / {} / {} / {}",
            copy.get_play(),
            copy.invoke_played(false),
            copy.invoke_played(true),
            copy.get_wake()
        )
    };

    assert_that!(both(&ui, texts)).is_equal_to(pair(
        "Lire / Écouté / Déjà écouté / Réveil",
        "Play / Played / Already played / Alarm",
    ));
    assert_that!(copy.get_play().as_str()).is_equal_to("Play");
}

fn english_episodes_expand_in_both_orientations(size: PhysicalSize) {
    let ui = Ui::speaking(Language::En, size);
    ui.boot(); // Episodes.
    ui.boot(); // Expand the row: its three buttons.

    assert_that!(ui.has_id("EpisodeRow::fresh-dot")).is_true();
    assert_that!(ui.count("Button")).is_greater_than_or_equal_to(3);
}
sizes!(english_episodes_expand_in_both_orientations);

fn english_lecture_in_both_orientations(size: PhysicalSize) {
    let ui = lecture(size);
    ui.set_language(Language::En);

    // Lecture is open: its Cover shows, the Library's list does not.
    assert_that!(ui.count("Cover")).is_equal_to(1);
    assert_that!(ui.window.global::<PlayerCopy>().get_title().as_str()).is_equal_to("Now playing");
    ui.set_language(Language::Fr);
    assert_that!(ui.window.global::<PlayerCopy>().get_title().as_str()).is_equal_to("Lecture");
}
sizes!(english_lecture_in_both_orientations);

#[test]
fn english_mini_player_caption() {
    let ui = Ui::speaking(Language::En, LANDSCAPE);
    let pod = ui.pod();
    pod.set_now_playing(101);
    pod.set_now_playing_title("Épisode 101".into());
    pod.set_playback(PlaybackState::Playing);
    ui.settle();

    assert_that!(ui.count("MiniPlayer")).is_equal_to(1);
    assert_that!(both(&ui, |ui| {
        ui.window
            .global::<MiniPlayerCopy>()
            .get_caption()
            .to_string()
    }))
    .is_equal_to(pair("En cours", "Playing"));
}

/// A show of two years, each of two months, opened on its years.
fn unfollow_ui(language: Language, size: PhysicalSize) -> Ui {
    let ui = Ui::dated(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        size,
        &[2026, 2025],
        &[12, 11],
    );
    ui.set_language(language);
    ui.boot(); // Library: the show's years.
    ui
}

fn english_unfollow_opens_in_both_orientations(size: PhysicalSize) {
    let ui = unfollow_ui(Language::En, size);
    assert_that!(ui.has_id("Periods::unfollow-button")).is_true();
    ui.tap_id("Periods::unfollow-button", 0);

    assert_that!(ui.has_id("Unfollow::confirm-button")).is_true();
    let text = ui.window.global::<UnfollowText>();
    assert_that!(text.get_title().as_str()).is_equal_to("Unfollow");
    assert_that!(text.get_confirm().as_str()).is_equal_to("Delete");
    assert_that!(text.get_cancel().as_str()).is_equal_to("Cancel");
}
sizes!(english_unfollow_opens_in_both_orientations);

#[test]
fn english_unfollow_question_names_the_show() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let question = both(&ui, |ui| {
        ui.window
            .global::<UnfollowText>()
            .invoke_question("Les Odyssées".into())
            .to_string()
    });

    assert_that!(question).is_equal_to(pair(
        "Ne plus suivre «\u{a0}Les Odyssées\u{a0}»\u{a0}?",
        "Unfollow “Les Odyssées”?",
    ));
}

#[test]
fn english_unfollow_counts_episodes_at_zero_one_two() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let text = |count| {
        both(&ui, |ui| {
            ui.window
                .global::<UnfollowText>()
                .invoke_episodes(count)
                .to_string()
        })
    };

    assert_that!(text(0)).is_equal_to(pair(
        "Ses épisodes seront effacés de la carte.",
        "Its episodes will be deleted from the card.",
    ));
    assert_that!(text(1)).is_equal_to(pair(
        "Son épisode sera effacé de la carte.",
        "Its episode will be deleted from the card.",
    ));
    assert_that!(text(2)).is_equal_to(pair(
        "Ses 2 épisodes seront effacés de la carte.",
        "Its 2 episodes will be deleted from the card.",
    ));
}

fn english_erase_opens_in_both_orientations(size: PhysicalSize) {
    let ui = settings_ui(size);
    ui.set_language(Language::En);
    ui.open_settings();
    ui.tap_last_settings_row("Settings::erase");

    assert_that!(ui.has_id("Confirm::confirm-button")).is_true();
    let copy = ui.window.global::<EraseCopy>();
    assert_that!(copy.get_title().as_str()).is_equal_to("Delete all");
    assert_that!(copy.get_question().as_str()).is_equal_to("Delete all episodes?");
    assert_that!(copy.get_body().as_str()).is_equal_to(
        "They will be deleted from the card and counted as played. The next episodes will be downloaded as usual.",
    );
    assert_that!(copy.get_cancel().as_str()).is_equal_to("Cancel");
    assert_that!(copy.get_confirm().as_str()).is_equal_to("Delete");
    ui.set_language(Language::Fr);
    assert_that!(copy.get_question().as_str()).is_equal_to("Supprimer tous les épisodes\u{a0}?");
    assert_that!(copy.get_cancel().as_str()).is_equal_to("Annuler");
}
sizes!(english_erase_opens_in_both_orientations);

fn charge(ui: &Ui, percent: i32, charging: bool, risk: bool) {
    let pod = ui.pod();
    pod.set_battery_percent(percent);
    pod.set_charging(charging);
    pod.set_alarm_low_battery_risk(risk);
    ui.settle();
}

fn banner(ui: &Ui) -> (String, String) {
    both(ui, |ui| {
        ui.window.global::<Notices>().get_text().to_string()
    })
}

#[test]
fn english_banners() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let pod = ui.pod();
    pod.set_clock_synced(true);
    pod.set_alarm_enabled(true);
    pod.set_alarm_next_day(TUESDAY);
    pod.set_alarm_next_minute(SEVEN_FIVE);

    charge(&ui, 9, false, true);
    assert_that!(banner(&ui)).is_equal_to(pair(
        "9 % : branche-moi, sinon pas de réveil mardi 7h05",
        "9%: plug me in or no alarm on Tuesday 7:05",
    ));
    let inline = both(&ui, |ui| {
        ui.window.global::<Notices>().get_inline_text().to_string()
    });
    assert_that!(inline).is_equal_to(pair(
        "Réveil mar 7h05 : branche-moi",
        "Alarm Tue 7:05 · plug me in",
    ));

    charge(&ui, 9, false, false);
    assert_that!(banner(&ui))
        .is_equal_to(pair("9 % · branche-moi bientôt", "9% · plug me in soon"));

    charge(&ui, 80, false, false);
    ui.pod().set_network(NetworkState::Offline);
    ui.settle();
    assert_that!(banner(&ui)).is_equal_to(pair(
        "Hors ligne · seuls les épisodes téléchargés se lisent",
        "Offline · downloads only",
    ));
    ui.pod().set_network(NetworkState::Connecting);
    ui.settle();
    assert_that!(banner(&ui)).is_equal_to(pair("Connexion au Wi-Fi…", "Connecting to Wi-Fi…"));
}

#[test]
fn english_erase_banners() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    ui.pod().set_erase_state(EraseState::Erasing);
    ui.settle();
    assert_that!(banner(&ui)).is_equal_to(pair("Suppression des épisodes…", "Deleting episodes…"));
    ui.pod().set_erase_state(EraseState::Failed);
    ui.settle();
    assert_that!(banner(&ui)).is_equal_to(pair(
        "Suppression des épisodes interrompue",
        "Episode deletion interrupted",
    ));
}

#[test]
fn english_charging_banner_with_and_without_the_level() {
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let pod = ui.pod();
    pod.set_battery_known(true);
    pod.set_battery_percent(42);
    mock_elapsed_time(Duration::from_secs(1)); // Armed: a plug-in now.
    pod.set_charging(true);
    ui.settle();

    assert_that!(ui.window.global::<Notices>().get_kind()).is_equal_to(NoticeKind::Charging);
    assert_that!(banner(&ui)).is_equal_to(pair("En charge · 42 %", "Charging · 42%"));
    ui.pod().set_battery_known(false);
    ui.settle();
    assert_that!(banner(&ui)).is_equal_to(pair("En charge", "Charging"));
}

#[test]
fn english_chip_next_alarm_label_is_untouched() {
    // The chip is Réveil's (Task 7): only the shared `Tr` format is read.
    let ui = Ui::speaking(Language::En, PORTRAIT);
    let tr = ui.window.global::<Tr>();
    assert_that!(tr.invoke_next_alarm(TUESDAY, SEVEN_FIVE).as_str()).is_equal_to("Tue 7:05");
}

/// Where the PNGs go, when asked for.
pub(super) fn snapshot_dir() -> Option<PathBuf> {
    std::env::var_os("THEO_SIM_SNAPSHOT_DIR").map(PathBuf::from)
}

pub(super) fn snap(ui: &Ui, label: &str) {
    let Some(dir) = snapshot_dir() else { return };
    ui.settle();
    let orientation = if ui.window.window().size().width > ui.window.window().size().height {
        "landscape"
    } else {
        "portrait"
    };
    let written =
        theo_sim::snapshot::save(ui.window.window(), &format!("{label}-{orientation}"), &dir);
    assert_that!(written.is_ok()).is_true();
}

fn scene_library(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    snap(&ui, "library");
}
sizes!(scene_library);

fn scene_library_playing(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    let pod = ui.pod();
    pod.set_now_playing(101);
    pod.set_now_playing_title("Les Odyssées : le cheval de bois".into());
    pod.set_playback(PlaybackState::Playing);
    snap(&ui, "library-playing");
}
sizes!(scene_library_playing);

fn scene_no_card(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    ui.pod().set_storage_ready(false);
    snap(&ui, "no-card");
}
sizes!(scene_no_card);

fn scene_no_show(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    ui.shows.clear();
    snap(&ui, "no-show");
}
sizes!(scene_no_show);

fn scene_lecture(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = lecture(size);
    ui.set_language(Language::En);
    snap(&ui, "lecture");
}
sizes!(scene_lecture);

fn scene_years(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = unfollow_ui(Language::En, size);
    snap(&ui, "years");
}
sizes!(scene_years);

fn scene_months(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = unfollow_ui(Language::En, size);
    ui.boot(); // 2026: its months.
    snap(&ui, "months");
}
sizes!(scene_months);

fn scene_unfollow(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = unfollow_ui(Language::En, size);
    ui.tap_id("Periods::unfollow-button", 0);
    snap(&ui, "unfollow");
}
sizes!(scene_unfollow);

/// One month of episodes in each state, in English.
fn episodes_ui(size: PhysicalSize) -> Ui {
    let ui = Ui::dated(
        vec![
            episode(101, DownloadState::Downloaded),
            Episode {
                download: DownloadState::Downloading,
                download_percent: 40,
                ..episode(102, DownloadState::Queued)
            },
            Episode {
                position_s: 180,
                ..episode(103, DownloadState::Downloaded)
            },
            Episode {
                played: true,
                ..episode(104, DownloadState::Downloaded)
            },
            episode(105, DownloadState::Failed),
        ],
        &[],
        &[SHOW],
        size,
        &[2026],
        &[3],
    );
    ui.set_language(Language::En);
    ui.boot();
    ui
}

fn scene_episodes(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = episodes_ui(size);
    snap(&ui, "episodes");
}
sizes!(scene_episodes);

fn scene_episodes_open(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = episodes_ui(size);
    ui.boot();
    snap(&ui, "episodes-open");
}
sizes!(scene_episodes_open);

fn scene_episodes_offline(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = episodes_ui(size);
    ui.pod().set_network(NetworkState::Offline);
    snap(&ui, "episodes-offline");
}
sizes!(scene_episodes_offline);

fn scene_erase(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = settings_ui(size);
    ui.set_language(Language::En);
    ui.open_settings();
    ui.tap_last_settings_row("Settings::erase");
    snap(&ui, "erase");
}
sizes!(scene_erase);

fn scene_banner_risk(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    let pod = ui.pod();
    pod.set_clock_synced(true);
    pod.set_alarm_enabled(true);
    pod.set_alarm_next_day(TUESDAY);
    pod.set_alarm_next_minute(SEVEN_FIVE);
    charge(&ui, 9, false, true);
    snap(&ui, "banner-risk");
}
sizes!(scene_banner_risk);

fn scene_banner_offline(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::speaking(Language::En, size);
    ui.pod().set_network(NetworkState::Offline);
    snap(&ui, "banner-offline");
}
sizes!(scene_banner_offline);

/// The quotes and no-break spaces of both languages, between letters so a
/// gap shows; "→" ends it as a control: neither font has it, so it shows
/// what a missing glyph looks like (t-415).
const GLYPHS: &str = "a«\u{a0}b\u{a0}»\u{a0}?“c”d\u{202f}e→";

/// The show titled `GLYPHS` in `language`: in the Library row, or in Ne
/// plus suivre's question (Titre, Nunito 600/26, the face the translated
/// quotes use).
fn glyphs(language: Language, unfollow: bool, size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = if unfollow {
        unfollow_ui(language, size)
    } else {
        Ui::speaking(language, size)
    };
    let shows = ui.pod().get_shows();
    let mut show = shows.row_data(0).expect("one show");
    show.title = GLYPHS.into();
    shows.set_row_data(0, show);
    if unfollow {
        ui.tap_id("Periods::unfollow-button", 0);
    }
    let code = if language == Language::Fr { "fr" } else { "en" };
    let screen = if unfollow { "unfollow" } else { "library" };
    snap(&ui, &format!("glyphs-{code}-{screen}"));
}

fn scene_glyphs_fr_library(size: PhysicalSize) {
    glyphs(Language::Fr, false, size);
}
sizes!(scene_glyphs_fr_library);

fn scene_glyphs_en_library(size: PhysicalSize) {
    glyphs(Language::En, false, size);
}
sizes!(scene_glyphs_en_library);

fn scene_glyphs_fr_unfollow(size: PhysicalSize) {
    glyphs(Language::Fr, true, size);
}
sizes!(scene_glyphs_fr_unfollow);

fn scene_glyphs_en_unfollow(size: PhysicalSize) {
    glyphs(Language::En, true, size);
}
sizes!(scene_glyphs_en_unfollow);
