//! The alarm screens in English (t-415): Réveil ("Alarm"), its day editor,
//! Périodicité ("Repeat"), Playlist Réveil ("Alarm playlist") and Ça sonne
//! with its snooze. Each text is checked in both languages, in portrait and
//! in landscape.
//!
//! A `Text` has no accessible label in the testing backend: the tests read
//! the `*Copy` globals and the formatting functions the screens bind to.
//! With `THEO_SIM_SNAPSHOT_DIR` set, the `scene_*` tests save a PNG of each
//! screen in both orientations.

use super::alarm::alarm_ui;
use super::english_library::{both, pair, snap, snapshot_dir};
use super::*;
use crate::{
    AlarmCopy, AlarmDayCopy, AlarmPeriodicity, AlarmWeek, AlarmWeeks, NextAlarm, PeriodCopy,
    PlaylistCopy, RingClock, RingCopy, Tr, WeekDates,
};

/// Tuesday.
const TUESDAY: i32 = 1;
/// Tuesday 15 December 2026, in days since 1970-01-01.
const TUESDAY_15_DECEMBER: i32 = 20_802;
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

fn english_alarm(size: PhysicalSize) -> Ui {
    let ui = alarm_ui(size, TUESDAY);
    ui.set_language(Language::En);
    ui
}

fn english_alarm_overview_in_both_orientations(size: PhysicalSize) {
    let ui = english_alarm(size);
    ui.open_alarm();
    let copy = ui.window.global::<AlarmCopy>();

    assert_that!(ui.count("DayTile")).is_equal_to(7);
    assert_that!(both(&ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Réveil", "Alarm"));
    assert_that!(both(&ui, |_| copy.invoke_periodicity_title().to_string()))
        .is_equal_to(pair("Périodicité", "Repeat"));
    assert_that!(both(&ui, |_| copy.invoke_next_alarm().to_string()))
        .is_equal_to(pair("Prochain réveil", "Next alarm"));
    assert_that!(both(&ui, |_| copy.invoke_off().to_string())).is_equal_to(pair("off", "off"));
    assert_that!(both(&ui, |_| copy.invoke_no_alarm().to_string()))
        .is_equal_to(pair("Aucun réveil prévu", "No alarm set"));
    assert_that!(both(&ui, |_| copy.invoke_alarm_off().to_string()))
        .is_equal_to(pair("Réveil coupé", "Alarm off"));
    assert_that!(both(&ui, |_| copy.invoke_clock_banner().to_string())).is_equal_to(pair(
        "Heure pas encore réglée : elle se règle seule dès que le Wi\u{2011}Fi est capté.",
        "Time not set yet: it sets itself once Wi\u{2011}Fi connects.",
    ));
}
sizes!(english_alarm_overview_in_both_orientations);

#[test]
fn english_alarm_week_tabs_and_rows() {
    let ui = english_alarm(PORTRAIT);
    let copy = ui.window.global::<AlarmCopy>();

    assert_that!(both(&ui, |_| copy.invoke_week_a().to_string()))
        .is_equal_to(pair("Semaine A", "Week A"));
    assert_that!(both(&ui, |_| copy.invoke_week_b().to_string()))
        .is_equal_to(pair("Semaine B", "Week B"));
    assert_that!(both(&ui, |_| copy.invoke_current().to_string()))
        .is_equal_to(pair("en cours", "current"));
    assert_that!(both(&ui, |_| copy.invoke_playlist_title(false).to_string()))
        .is_equal_to(pair("Playlist Réveil", "Alarm playlist"));
    assert_that!(both(&ui, |_| copy.invoke_playlist_title(true).to_string()))
        .is_equal_to(pair("Playlist", "Playlist"));
}

#[test]
fn english_alarm_periodicity_subtitle() {
    let ui = english_alarm(PORTRAIT);
    let copy = ui.window.global::<AlarmCopy>();
    let pod = ui.pod();

    pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    assert_that!(both(&ui, |_| copy
        .invoke_periodicity_subtitle(false)
        .to_string()))
    .is_equal_to(pair("chaque semaine", "every week"));
    assert_that!(both(&ui, |_| copy
        .invoke_periodicity_subtitle(true)
        .to_string()))
    .is_equal_to(pair("chaque semaine", "every week"));
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    assert_that!(both(&ui, |_| copy
        .invoke_periodicity_subtitle(false)
        .to_string()))
    .is_equal_to(pair("une semaine sur deux", "every 2 weeks"));
    assert_that!(both(&ui, |_| copy
        .invoke_periodicity_subtitle(true)
        .to_string()))
    .is_equal_to(pair("1 sem. sur 2", "every 2 weeks"));
}

#[test]
fn english_alarm_chip_label_says_when_and_why_not() {
    let ui = english_alarm(PORTRAIT);
    let pod = ui.pod();
    let label = |ui: &Ui| ui.window.global::<NextAlarm>().get_label().to_string();

    pod.set_clock_synced(true);
    pod.set_alarm_next_day(TUESDAY);
    pod.set_alarm_next_minute(SEVEN_FIVE);
    assert_that!(both(&ui, label)).is_equal_to(pair("mar 7h05", "Tue 7:05"));
    pod.set_alarm_next_day(-1);
    assert_that!(both(&ui, label)).is_equal_to(pair("off", "off"));
    pod.set_clock_synced(false);
    assert_that!(both(&ui, label)).is_equal_to(pair("heure ?", "no time"));
}

#[test]
fn english_alarm_copied_banner_names_the_week_when_alternating() {
    let ui = english_alarm(PORTRAIT);
    let weeks = ui.window.global::<AlarmWeeks>();
    let pod = ui.pod();

    pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    assert_that!(both(&ui, |_| weeks.invoke_copied(AlarmWeek::A).to_string()))
        .is_equal_to(pair("Copié sur lun–ven", "Copied to Mon–Fri"));
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    assert_that!(both(&ui, |_| weeks.invoke_copied(AlarmWeek::A).to_string())).is_equal_to(pair(
        "Copié sur lun–ven (sem. A)",
        "Copied to Mon–Fri (week A)",
    ));
    assert_that!(both(&ui, |_| weeks.invoke_copied(AlarmWeek::B).to_string())).is_equal_to(pair(
        "Copié sur lun–ven (sem. B)",
        "Copied to Mon–Fri (week B)",
    ));
}

fn english_alarm_day_editor_in_both_orientations(size: PhysicalSize) {
    let ui = english_alarm(size);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tile", 1);
    let copy = ui.window.global::<AlarmDayCopy>();

    assert_that!(ui.count("OkButton")).is_equal_to(1);
    assert_that!(both(&ui, |_| copy.invoke_ok().to_string())).is_equal_to(pair("OK", "OK"));
    assert_that!(both(&ui, |_| copy.invoke_hour_mark().to_string())).is_equal_to(pair("h", ":"));
    assert_that!(both(&ui, |_| copy
        .invoke_copy_school_days(false)
        .to_string()))
    .is_equal_to(pair("Copier sur les jours d'école", "Copy to school days"));
    assert_that!(both(&ui, |_| copy
        .invoke_copy_school_days(true)
        .to_string()))
    .is_equal_to(pair("Copier jours d'école", "Copy school days"));
}
sizes!(english_alarm_day_editor_in_both_orientations);

#[test]
fn english_alarm_day_title_names_the_day_and_the_week() {
    let ui = english_alarm(PORTRAIT);
    let copy = ui.window.global::<AlarmDayCopy>();
    let pod = ui.pod();

    pod.set_alarm_periodicity(AlarmPeriodicity::EveryWeek);
    assert_that!(both(&ui, |_| copy
        .invoke_title(TUESDAY, AlarmWeek::A)
        .to_string()))
    .is_equal_to(pair("Mardi", "Tuesday"));
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    assert_that!(both(&ui, |_| copy
        .invoke_title(TUESDAY, AlarmWeek::A)
        .to_string()))
    .is_equal_to(pair("Mardi · sem. A", "Tuesday · A"));
    assert_that!(both(&ui, |_| copy
        .invoke_title(6, AlarmWeek::B)
        .to_string()))
    .is_equal_to(pair("Dimanche · sem. B", "Sunday · B"));
}

fn english_period_in_both_orientations(size: PhysicalSize) {
    let ui = english_alarm(size);
    ui.open_period(size);
    let copy = ui.window.global::<PeriodCopy>();

    assert_that!(ui.count("WeekRow")).is_equal_to(4);
    assert_that!(both(&ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Périodicité", "Repeat"));
    assert_that!(both(&ui, |_| copy.invoke_next_weeks().to_string()))
        .is_equal_to(pair("4 prochaines semaines", "Next 4 weeks"));
    assert_that!(both(&ui, |_| copy.invoke_every_week(false).to_string()))
        .is_equal_to(pair("Chaque sem.", "Every week"));
    assert_that!(both(&ui, |_| copy.invoke_every_week(true).to_string()))
        .is_equal_to(pair("Chaque semaine", "Every week"));
    assert_that!(both(&ui, |_| copy.invoke_every_other_week().to_string()))
        .is_equal_to(pair("1 sem. sur 2", "Every 2 weeks"));
    assert_that!(both(&ui, |_| copy.invoke_this_week().to_string()))
        .is_equal_to(pair("Cette semaine :", "This week:"));
}
sizes!(english_period_in_both_orientations);

#[test]
fn english_week_dates_with_and_without_a_clock() {
    let ui = english_alarm(PORTRAIT);
    let dates = ui.window.global::<WeekDates>();
    let pod = ui.pod();

    pod.set_clock_day(-1);
    assert_that!(both(&ui, |_| dates.invoke_label(0, false).to_string()))
        .is_equal_to(pair("Cette sem.", "This wk"));
    assert_that!(both(&ui, |_| dates.invoke_label(2, false).to_string()))
        .is_equal_to(pair("+2 sem.", "+2 wks"));
    assert_that!(both(&ui, |_| dates.invoke_label(1, false).to_string()))
        .is_equal_to(pair("+1 sem.", "+1 wk"));
    assert_that!(both(&ui, |_| dates.invoke_label(1, true).to_string()))
        .is_equal_to(pair("S+1", "+1"));
    assert_that!(both(&ui, |_| dates.invoke_label(0, true).to_string()))
        .is_equal_to(pair("S", "W"));
    assert_that!(both(&ui, |_| dates.invoke_label(3, true).to_string()))
        .is_equal_to(pair("S+3", "+3"));
    assert_that!(both(&ui, |_| dates.invoke_question().to_string()))
        .is_equal_to(pair("Cette semaine est :", "This week is:"));

    // Tuesday 15 December: the week of Monday 14.
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    assert_that!(both(&ui, |_| dates.invoke_label(0, false).to_string()))
        .is_equal_to(pair("14–20 déc", "14–20 Dec"));
    assert_that!(both(&ui, |_| dates.invoke_label(3, false).to_string()))
        .is_equal_to(pair("4–10 jan", "4–10 Jan"));
    assert_that!(both(&ui, |_| dates.invoke_label(2, false).to_string()))
        .is_equal_to(pair("28 déc–3 jan", "28 Dec–3 Jan"));
    assert_that!(both(&ui, |_| dates.invoke_question().to_string())).is_equal_to(pair(
        "Cette semaine (14–20 déc) est :",
        "This week (14–20 Dec) is:",
    ));
}

fn english_playlist_in_both_orientations(size: PhysicalSize) {
    let ui = english_alarm(size);
    ui.open_playlist();
    let copy = ui.window.global::<PlaylistCopy>();

    assert_that!(ui.has_id("AlarmPlaylist::add")).is_true();
    assert_that!(both(&ui, |_| copy.invoke_title().to_string()))
        .is_equal_to(pair("Playlist Réveil", "Alarm playlist"));
    assert_that!(both(&ui, |_| copy.invoke_edit(false).to_string()))
        .is_equal_to(pair("Modifier", "Edit"));
    assert_that!(both(&ui, |_| copy.invoke_edit(true).to_string())).is_equal_to(pair("OK", "OK"));
    assert_that!(both(&ui, |_| copy.invoke_add().to_string()))
        .is_equal_to(pair("Ajouter depuis la bibliothèque", "Add from library"));
    assert_that!(both(&ui, |_| copy.invoke_help().to_string())).is_equal_to(pair(
        "Le réveil joue le prochain épisode non écouté et téléchargé, à la suite du dernier joué.",
        "The alarm plays the next downloaded, unplayed episode after the last one played.",
    ));
}
sizes!(english_playlist_in_both_orientations);

fn english_ring_in_both_orientations(size: PhysicalSize) {
    let ui = Ui::ringing(-1, size);
    ui.set_language(Language::En);
    let copy = ui.window.global::<RingCopy>();

    assert_that!(ui.has_id(&format!("AlarmRinging::snooze{}", suffix(size)))).is_true();
    assert_that!(both(&ui, |_| copy.invoke_tone(false).to_string()))
        .is_equal_to(pair("Son du réveil intégré", "Built-in alarm sound"));
    assert_that!(both(&ui, |_| copy.invoke_tone(true).to_string()))
        .is_equal_to(pair("Son intégré", "Built-in sound"));
    assert_that!(both(&ui, |_| copy.invoke_no_episode().to_string())).is_equal_to(pair(
        "Aucun épisode prêt dans la playlist",
        "No episode ready in the playlist",
    ));
    assert_that!(both(&ui, |_| copy.invoke_rising().to_string()))
        .is_equal_to(pair("monte…", "rising…"));
    assert_that!(both(&ui, |_| copy.invoke_snooze().to_string()))
        .is_equal_to(pair("Encore 5 min", "Snooze 5 min"));
    assert_that!(both(&ui, |_| copy.invoke_track(false).to_string()))
        .is_equal_to(pair("Glisse pour arrêter", "Slide to stop"));
    assert_that!(both(&ui, |_| copy.invoke_track(true).to_string()))
        .is_equal_to(pair("Glisse", "Slide"));
    assert_that!(both(&ui, |_| copy.invoke_stop().to_string()))
        .is_equal_to(pair("arrêter", "stop"));
    assert_that!(both(&ui, |_| copy.invoke_plus_five().to_string()))
        .is_equal_to(pair("+5 min", "+5 min"));
    assert_that!(both(&ui, |_| copy.invoke_no_clock().to_string()))
        .is_equal_to(pair("Réveil", "Alarm"));
}
sizes!(english_ring_in_both_orientations);

fn suffix(size: PhysicalSize) -> &'static str {
    if size.width > size.height {
        "-wide"
    } else {
        ""
    }
}

#[test]
fn english_ring_face_reads_the_clock() {
    let ui = Ui::ringing(-1, PORTRAIT);
    ui.set_language(Language::En);
    let face = ui.window.global::<RingClock>();
    let pod = ui.pod();
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    pod.set_clock_minute(SEVEN_FIVE);

    assert_that!(both(&ui, |_| face.invoke_time().to_string())).is_equal_to(pair("7h05", "7:05"));
    assert_that!(both(&ui, |_| face.invoke_date().to_string()))
        .is_equal_to(pair("mardi 15 décembre", "Tuesday 15 December"));
    let tr = ui.window.global::<Tr>();
    assert_that!(both(&ui, |_| tr
        .invoke_date_short(TUESDAY_15_DECEMBER)
        .to_string()))
    .is_equal_to(pair("mardi 15 décembre", "Tue 15 Dec"));
    assert_that!(both(&ui, |_| tr.invoke_date_short(-1).to_string())).is_equal_to(pair("", ""));
}

fn scene_alarm(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    let pod = ui.pod();
    pod.set_clock_synced(true);
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    ui.open_alarm();
    snap(&ui, "alarm");
}
sizes!(scene_alarm);

fn scene_alarm_biweekly(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    let pod = ui.pod();
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    pod.set_clock_synced(true);
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    ui.open_alarm();
    snap(&ui, "alarm-biweekly");
}
sizes!(scene_alarm_biweekly);

fn scene_alarm_waiting(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    ui.pod().set_clock_synced(false);
    ui.open_alarm();
    snap(&ui, "alarm-waiting");
}
sizes!(scene_alarm_waiting);

fn scene_alarm_off(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    ui.pod().set_alarm_enabled(false);
    ui.pod().set_alarm_next_day(-1);
    ui.open_alarm();
    snap(&ui, "alarm-off");
}
sizes!(scene_alarm_off);

fn scene_alarm_day(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    ui.pod()
        .set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    ui.open_alarm();
    // Wednesday: the longest day name.
    ui.tap_id("AlarmOverview::tile", 2);
    snap(&ui, "alarm-day");
}
sizes!(scene_alarm_day);

fn scene_alarm_day_copied(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    ui.pod()
        .set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    ui.open_alarm();
    ui.tap_id("AlarmOverview::tile", 1);
    let copy = if size.width > size.height {
        "AlarmDayEditor::copy-wide"
    } else {
        "AlarmDayEditor::copy"
    };
    ui.tap_id(copy, 0);
    snap(&ui, "alarm-day-copied");
}
sizes!(scene_alarm_day_copied);

fn scene_period(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    let pod = ui.pod();
    pod.set_alarm_periodicity(AlarmPeriodicity::EveryOtherWeek);
    pod.set_clock_synced(true);
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    ui.open_period(size);
    snap(&ui, "period");
}
sizes!(scene_period);

fn scene_period_every_week_no_clock(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = english_alarm(size);
    ui.open_period(size);
    snap(&ui, "period-every-week");
}
sizes!(scene_period_every_week_no_clock);

/// The alarm with two episodes in the Wake playlist, in English.
fn playlist_ui(size: PhysicalSize) -> Ui {
    let ui = Ui::with(
        vec![
            episode(101, DownloadState::Downloaded),
            episode(102, DownloadState::Downloaded),
        ],
        &[101, 102],
        &[SHOW],
        size,
    );
    ui.alarm(TUESDAY);
    ui.set_language(Language::En);
    ui
}

fn scene_playlist(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = playlist_ui(size);
    ui.open_playlist();
    snap(&ui, "playlist");
}
sizes!(scene_playlist);

fn scene_playlist_editing(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = playlist_ui(size);
    ui.open_playlist();
    ui.boot();
    snap(&ui, "playlist-editing");
}
sizes!(scene_playlist_editing);

fn scene_ring_tone(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::ringing(-1, size);
    ui.set_language(Language::En);
    let pod = ui.pod();
    pod.set_clock_day(TUESDAY_15_DECEMBER);
    pod.set_clock_minute(SEVEN_FIVE);
    snap(&ui, "ring-tone");
}
sizes!(scene_ring_tone);

fn scene_ring_no_clock(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::ringing(101, size);
    ui.set_language(Language::En);
    snap(&ui, "ring-no-clock");
}
sizes!(scene_ring_no_clock);

fn scene_ring_snoozed(size: PhysicalSize) {
    if snapshot_dir().is_none() {
        return;
    }
    let ui = Ui::ringing(-1, size);
    ui.set_language(Language::En);
    ui.pod().set_alarm_next_minute(SEVEN_FIVE + 5);
    ui.pwr();
    snap(&ui, "ring-snoozed");
}
sizes!(scene_ring_snoozed);
