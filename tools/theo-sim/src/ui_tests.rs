//! Headless navigation tests of the firmware UI (`ui/main.slint`), driven by
//! BOOT (Return) and PWR (Escape) on the Slint testing backend.

use std::cell::RefCell;
use std::rc::Rc;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{
    ComponentHandle, LogicalPosition, Model, ModelRc, PhysicalSize, SharedString, VecModel,
};
use speculoos::prelude::*;

use super::{
    AlarmRing, DownloadState, Episode, Language, MainWindow, NetworkState, Period, PlaybackState,
    Pod, Show, WakeEpisode,
};

#[path = "ui_find.rs"]
mod find;

#[path = "ui_states_tests.rs"]
mod states;

#[path = "ui_alarm_tests.rs"]
mod alarm;

#[path = "ui_wake_tests.rs"]
mod wake;

#[path = "ui_ring_tests.rs"]
mod ring;

#[path = "ui_home_icon_tests.rs"]
mod home_icon;

#[path = "ui_edge_tests.rs"]
mod edge;

#[path = "ui_settings_tests.rs"]
mod settings;

#[path = "ui_keyboard_tests.rs"]
mod keyboard;

#[path = "ui_wifi_tests.rs"]
mod wifi;

#[path = "ui_wifi_power_tests.rs"]
mod wifi_power;

#[path = "ui_search_tests.rs"]
mod search;

#[path = "ui_clock_tests.rs"]
mod clock;

#[path = "ui_tr_tests.rs"]
mod tr;

#[path = "ui_language_tests.rs"]
mod language;

#[path = "ui_english_library_tests.rs"]
mod english_library;

#[path = "ui_english_alarm_tests.rs"]
mod english_alarm;

#[path = "ui_english_settings_tests.rs"]
mod english_settings;

#[path = "ui_cloud_tests.rs"]
mod cloud_tests;
#[path = "ui_unfollow_tests.rs"]
mod unfollow;

#[path = "ui_erase_tests.rs"]
mod erase;

#[path = "ui_reset_tests.rs"]
mod reset;

#[path = "ui_volume_tests.rs"]
mod volume;

#[path = "ui_home_tests.rs"]
mod home;

#[path = "ui_home_pages_tests.rs"]
mod home_pages;

#[path = "ui_english_home_tests.rs"]
mod english_home;

#[path = "ui_ink_collect_tests.rs"]
mod ink_collect;

#[path = "ui_handwriting_tests.rs"]
mod handwriting;

#[path = "ui_episodes_window_tests.rs"]
mod episodes_window;

const SHOW: i32 = 1;

/// Portrait, the default device orientation.
const PORTRAIT: PhysicalSize = PhysicalSize::new(368, 448);
/// Landscape, the device turned a quarter.
const LANDSCAPE: PhysicalSize = PhysicalSize::new(448, 368);

thread_local! {
    /// A test installed its own platform on this thread (the partial
    /// renderer of the device, t-462): `install_backend` leaves it. Never
    /// reset: libtest runs each test on a thread of its own.
    static OWN_PLATFORM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Installs the Slint testing backend with mock time on this thread.
fn install_backend() {
    if OWN_PLATFORM.get() {
        return;
    }
    // The software renderer: `sim.slint` embeds its fonts for it, and the
    // mock renderer cannot read them. `set_platform` holds per thread, and
    // the test harness runs each test on its own thread.
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("install the testing backend");
}

/// Every show's years and months (the same months each year), and the
/// selection asked, resolved like the backend: a single entry selects it.
#[derive(Default)]
struct Periods {
    years: Vec<i32>,
    months: Vec<i32>,
    year: i32,
    month: i32,
}

impl Periods {
    fn resolve(asked: i32, listed: &[i32]) -> i32 {
        match listed {
            _ if asked >= 0 => {
                if listed.contains(&asked) {
                    asked
                } else {
                    -1
                }
            }
            [only] => *only,
            _ => -1,
        }
    }

    /// Pushes the lists and the resolved selection to `pod`.
    fn push(&self, pod: &Pod<'_>) {
        let row = |year, month| Period {
            year,
            month,
            episodes: 1,
            unplayed: 1,
        };
        let year = Self::resolve(self.year, &self.years);
        let month = if year < 0 {
            -1
        } else {
            Self::resolve(self.month, &self.months)
        };
        let years = self.years.iter().map(|&y| row(y, 0)).collect::<Vec<_>>();
        let months = if year < 0 {
            Vec::new()
        } else {
            self.months.iter().map(|&m| row(year, m)).collect()
        };
        pod.set_years(ModelRc::from(Rc::new(VecModel::from(years))));
        pod.set_months(ModelRc::from(Rc::new(VecModel::from(months))));
        pod.set_selected_year(year);
        pod.set_selected_month(month);
    }
}

/// The UI with one show, its episodes and the Pod calls it made.
struct Ui {
    window: MainWindow,
    calls: Rc<RefCell<Vec<String>>>,
    shows: Rc<VecModel<Show>>,
    wake: Rc<VecModel<WakeEpisode>>,
}

fn show(id: i32) -> Show {
    Show {
        id,
        title: SharedString::from(format!("Émission {id}")),
        unplayed: 1,
    }
}

fn episode(id: i32, download: DownloadState) -> Episode {
    Episode {
        id,
        show_id: SHOW,
        title: SharedString::from(format!("Épisode {id}")),
        duration_s: 600,
        position_s: 0,
        played: false,
        download,
        download_percent: if download == DownloadState::Downloaded {
            100
        } else {
            0
        },
    }
}

fn wake_row(id: i32) -> WakeEpisode {
    WakeEpisode {
        id,
        title: SharedString::from(format!("Épisode {id}")),
        show_title: SharedString::from(format!("Émission {SHOW}")),
        played: false,
        download: DownloadState::Queued,
        download_percent: 0,
        next: false,
    }
}

impl Ui {
    /// Pushes the state of a simulator `backend` into the UI, as the sim does.
    fn push_backend(&self, backend: &theo_sim::Backend) {
        let pod = self.window.global::<Pod>();
        let models = crate::bind::PodModels::install(&pod);
        let alarm = crate::bind_alarm::AlarmModels::install(&pod);
        crate::bind::push(backend, &models, &pod);
        crate::bind_alarm::push(backend, &alarm, &pod);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    }

    /// Shows Podcasts (the Library) of one show holding `episodes`, `wake`
    /// in the Wake playlist. The callbacks update the models like the
    /// backend does and are recorded.
    fn new(episodes: Vec<Episode>, wake: &[i32]) -> Self {
        Self::with(episodes, wake, &[SHOW], PORTRAIT)
    }

    /// Like `new`, with the shows `show_ids` (the first one holds the
    /// episodes) and the window `size`; every show has a single month.
    fn with(episodes: Vec<Episode>, wake: &[i32], show_ids: &[i32], size: PhysicalSize) -> Self {
        Self::dated(episodes, wake, show_ids, size, &[2026], &[12])
    }

    /// Like `new`, every show's episodes spread over `years` and the same
    /// `months` each year (t-286).
    fn periods(episodes: Vec<Episode>, years: &[i32], months: &[i32]) -> Self {
        Self::dated(episodes, &[], &[SHOW], PORTRAIT, years, months)
    }

    /// Like `periods`, with `wake`, the shows `show_ids` and the window
    /// `size`: opens Podcasts from the Accueil (t-428), where the tests
    /// written before it start.
    fn dated(
        episodes: Vec<Episode>,
        wake: &[i32],
        show_ids: &[i32],
        size: PhysicalSize,
        years: &[i32],
        months: &[i32],
    ) -> Self {
        let ui = Self::build(episodes, wake, show_ids, size, years, months);
        ui.tap_id("Home::podcasts", 0);
        ui
    }

    /// Stays on the Accueil (t-428), one show holding `episodes`, in `size`.
    fn at_home(episodes: Vec<Episode>, size: PhysicalSize) -> Self {
        Self::build(episodes, &[], &[SHOW], size, &[2026], &[12])
    }

    fn build(
        episodes: Vec<Episode>,
        wake: &[i32],
        show_ids: &[i32],
        size: PhysicalSize,
        years: &[i32],
        months: &[i32],
    ) -> Self {
        install_backend();
        let window = MainWindow::new().expect("create the main window");
        window.window().set_size(size);
        let pod = window.global::<Pod>();
        // A card, the network and a charged battery: no banner, no full
        // screen (t-244 tests set the special states themselves).
        pod.set_storage_ready(true);
        pod.set_network(NetworkState::Online);
        pod.set_battery_percent(80);
        let shows = Rc::new(VecModel::from(
            show_ids.iter().map(|&id| show(id)).collect::<Vec<_>>(),
        ));
        pod.set_shows(ModelRc::from(shows.clone()));
        let episodes = Rc::new(VecModel::from(episodes));
        pod.set_episodes(ModelRc::from(episodes.clone()));
        let wake = Rc::new(VecModel::from(
            wake.iter().map(|&id| wake_row(id)).collect::<Vec<_>>(),
        ));
        pod.set_wake_playlist(ModelRc::from(wake.clone()));
        let calls = Rc::new(RefCell::new(Vec::new()));

        let periods = Rc::new(RefCell::new(Periods {
            years: years.to_vec(),
            months: months.to_vec(),
            ..Periods::default()
        }));
        let log = calls.clone();
        let weak = window.as_weak();
        let p = periods.clone();
        pod.on_select_show(move |id| {
            log.borrow_mut().push(format!("select-show {id}"));
            if let Some(window) = weak.upgrade() {
                let pod = window.global::<Pod>();
                pod.set_selected_show(id);
                let mut p = p.borrow_mut();
                (p.year, p.month) = (-1, -1);
                p.push(&pod);
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        let p = periods.clone();
        pod.on_select_year(move |year| {
            log.borrow_mut().push(format!("select-year {year}"));
            if let Some(window) = weak.upgrade() {
                let mut p = p.borrow_mut();
                (p.year, p.month) = (year, -1);
                p.push(&window.global::<Pod>());
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        pod.on_select_month(move |month| {
            log.borrow_mut().push(format!("select-month {month}"));
            if let Some(window) = weak.upgrade() {
                let mut p = periods.borrow_mut();
                p.month = month;
                p.push(&window.global::<Pod>());
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        let rows = episodes.clone();
        // As the backend does: a downloaded episode plays, an unread one
        // not downloaded starts downloading and waits (t-474).
        pod.on_play(move |id| {
            log.borrow_mut().push(format!("play {id}"));
            let Some(window) = weak.upgrade() else {
                return;
            };
            let pod = window.global::<Pod>();
            let row = (0..rows.row_count()).find(|&r| rows.row_data(r).is_some_and(|e| e.id == id));
            match row.and_then(|r| rows.row_data(r).map(|e| (r, e))) {
                Some((r, mut e)) if e.download != DownloadState::Downloaded => {
                    pod.set_play_pending(id);
                    e.download = DownloadState::Downloading;
                    rows.set_row_data(r, e);
                }
                _ => {
                    pod.set_play_pending(-1);
                    pod.set_now_playing(id);
                    pod.set_playback(PlaybackState::Playing);
                }
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        pod.on_pause(move || {
            log.borrow_mut().push("pause".to_owned());
            if let Some(window) = weak.upgrade() {
                window.global::<Pod>().set_playback(PlaybackState::Paused);
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        pod.on_resume(move || {
            log.borrow_mut().push("resume".to_owned());
            if let Some(window) = weak.upgrade() {
                window.global::<Pod>().set_playback(PlaybackState::Playing);
            }
        });
        let log = calls.clone();
        pod.on_seek_by(move |delta| log.borrow_mut().push(format!("seek-by {delta}")));
        let log = calls.clone();
        pod.on_choose_language(move |language| {
            let name = if language == Language::En { "en" } else { "fr" };
            log.borrow_mut().push(format!("choose-language {name}"));
        });
        let log = calls.clone();
        pod.on_volume_up(move || log.borrow_mut().push("volume-up".to_owned()));
        let log = calls.clone();
        pod.on_volume_down(move || log.borrow_mut().push("volume-down".to_owned()));
        let log = calls.clone();
        pod.on_volume_set(move |percent| log.borrow_mut().push(format!("volume-set {percent}")));
        let log = calls.clone();
        pod.on_download(move |id| log.borrow_mut().push(format!("download {id}")));
        let log = calls.clone();
        pod.on_mark_played(move |id| {
            log.borrow_mut().push(format!("mark-played {id}"));
            if let Some(row) = (0..episodes.row_count())
                .find(|&r| episodes.row_data(r).is_some_and(|e| e.id == id))
                && let Some(mut e) = episodes.row_data(row)
            {
                e.played = true;
                episodes.set_row_data(row, e);
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        // As ui/pod.slint says: a stop ends the ring and pauses its episode.
        pod.on_alarm_stop(move || {
            log.borrow_mut().push("alarm-stop".to_owned());
            if let Some(window) = weak.upgrade() {
                let pod = window.global::<Pod>();
                pod.set_alarm_ring(AlarmRing::Idle);
                if pod.get_now_playing() >= 0 {
                    pod.set_playback(PlaybackState::Paused);
                }
            }
        });
        let log = calls.clone();
        let weak = window.as_weak();
        pod.on_alarm_snooze(move || {
            log.borrow_mut().push("alarm-snooze".to_owned());
            if let Some(window) = weak.upgrade() {
                let pod = window.global::<Pod>();
                if pod.get_alarm_ring() == AlarmRing::Ringing {
                    pod.set_alarm_ring(AlarmRing::Snoozed);
                }
            }
        });
        let log = calls.clone();
        pod.on_alarm_toggle(move || log.borrow_mut().push("alarm-toggle".to_owned()));
        let log = calls.clone();
        pod.on_alarm_toggle_day(move |week, day| {
            log.borrow_mut()
                .push(format!("alarm-toggle-day {week:?} {day}"));
        });
        let log = calls.clone();
        pod.on_alarm_set_day_time(move |week, day, minute| {
            log.borrow_mut()
                .push(format!("alarm-set-day-time {week:?} {day} {minute}"));
        });
        let log = calls.clone();
        pod.on_alarm_set_periodicity(move |periodicity, current| {
            log.borrow_mut()
                .push(format!("alarm-set-periodicity {periodicity:?} {current:?}"));
        });
        let log = calls.clone();
        let rows = wake.clone();
        let wake_rows = wake.clone();
        pod.on_wake_add(move |id| {
            log.borrow_mut().push(format!("wake-add {id}"));
            rows.push(wake_row(id));
        });
        let log = calls.clone();
        pod.on_wake_move(move |id, index| {
            log.borrow_mut().push(format!("wake-move {id} {index}"));
        });
        let log = calls.clone();
        pod.on_wake_remove(move |id| {
            log.borrow_mut().push(format!("wake-remove {id}"));
            if let Some(row) =
                (0..wake.row_count()).find(|&r| wake.row_data(r).is_some_and(|w| w.id == id))
            {
                wake.remove(row);
            }
        });

        let log = calls.clone();
        pod.on_unfollow(move |id| log.borrow_mut().push(format!("unfollow {id}")));
        let log = calls.clone();
        pod.on_erase_all(move || log.borrow_mut().push("erase-all".to_owned()));
        let log = calls.clone();
        pod.on_factory_reset(move || log.borrow_mut().push("factory-reset".to_owned()));
        let log = calls.clone();
        pod.on_power_off(move || log.borrow_mut().push("power-off".to_owned()));

        window.show().expect("show the main window");
        Self {
            window,
            calls,
            shows,
            wake: wake_rows,
        }
    }

    /// A press and release of `key`, as the firmware sends BOOT and PWR.
    fn press(&self, key: Key) {
        self.key_down(key);
        self.key_up(key);
    }

    fn key_down(&self, key: Key) {
        let text: SharedString = key.into();
        self.window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text });
    }

    fn key_up(&self, key: Key) {
        let text: SharedString = key.into();
        self.window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// A mouse wheel turn over the middle of the window, `dy` pixels down.
    fn scroll(&self, dy: f32) {
        self.window
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position: LogicalPosition::new(184.0, 240.0),
                delta_x: 0.0,
                delta_y: -dy,
            });
    }

    /// A tap (press and release) at `x`, `y` logical pixels.
    fn tap(&self, x: f32, y: f32) {
        find::tap_at(self.window.window(), x, y);
    }

    /// A press at `from`, a move through `to`, a release there.
    fn drag(&self, from: (f32, f32), to: &[(f32, f32)]) {
        let window = self.window.window();
        let at = |(x, y): (f32, f32)| LogicalPosition::new(x, y);
        window.dispatch_event(WindowEvent::PointerPressed {
            position: at(from),
            button: PointerEventButton::Left,
        });
        let mut last = from;
        for &point in to {
            window.dispatch_event(WindowEvent::PointerMoved {
                position: at(point),
            });
            last = point;
        }
        window.dispatch_event(WindowEvent::PointerReleased {
            position: at(last),
            button: PointerEventButton::Left,
        });
    }

    fn wake_ids(&self) -> Vec<i32> {
        self.wake.iter().map(|w| w.id).collect()
    }

    fn boot(&self) {
        self.press(Key::Return);
    }

    fn pwr(&self) {
        self.press(Key::Escape);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

// Regression (t-243): after Écouté the focus moved to Réveil, so the next
// BOOT silently removed the episode from the Wake playlist.
#[test]
fn ui_boot_after_mark_played_keeps_the_wake_playlist() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloading)], &[101]);
    ui.boot(); // Library: open the show.
    ui.boot(); // Episodes: expand the focused row.
    ui.tap_id("EpisodeRow::played-button", 0); // Écouté.
    ui.boot(); // The row collapsed: this BOOT re-expands it.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "mark-played 101".to_owned(),
    ]);
    assert_that!(ui.wake_ids()).is_equal_to(vec![101]);
}

// Regression (t-243): with no downloaded, unplayed episode Épisodes had no
// focused row and BOOT did nothing.
#[test]
fn ui_boot_without_ready_episode_expands_the_first_row() {
    let ui = Ui::new(
        vec![
            episode(101, DownloadState::Downloading),
            episode(102, DownloadState::Downloading),
        ],
        &[],
    );
    ui.boot();
    ui.boot(); // Expand row 0; Lire waits for the download (t-474).
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned(), "play 101".to_owned()]);
}

// Regression (t-463): an episode outside the download window could not
// be downloaded: its first button was a disabled Lire.
#[test]
fn ui_boot_on_queued_episode_plays_it() {
    boot_plays_pending(DownloadState::Queued);
}

#[test]
fn ui_boot_on_failed_episode_plays_it() {
    boot_plays_pending(DownloadState::Failed);
}

// Regression (t-474): Lire on an episode off the pod read « Télécharger »
// and only downloaded it.
#[test]
fn ui_boot_on_remote_episode_plays_it() {
    boot_plays_pending(DownloadState::Remote);
}

// Regression (t-463): a second BOOT after Lire fell through to Écouté and
// marked the episode the listener had just asked for played.
fn boot_plays_pending(state: DownloadState) {
    let ui = Ui::new(vec![episode(101, state)], &[]);
    ui.boot(); // Library: open the show.
    ui.boot(); // Expand the row: Lire is its first button.
    ui.boot(); // Lire: the row stays open, downloading, play pending.
    ui.boot(); // Lire again: asks again, never Écouté.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "play 101".to_owned(),
        "play 101".to_owned(),
    ]);
    assert_that!(ui.window.global::<Pod>().get_play_pending()).is_equal_to(101);
}

#[test]
fn ui_played_episode_not_downloaded_offers_no_download() {
    let ui = Ui::new(
        vec![Episode {
            played: true,
            ..episode(101, DownloadState::Queued)
        }],
        &[],
    );
    ui.boot(); // Library: open the show.
    ui.boot(); // Expand: Lire and Déjà écouté are disabled, Réveil is first.
    ui.boot();

    assert_that!(ui.calls())
        .is_equal_to(vec!["select-show 1".to_owned(), "wake-add 101".to_owned()]);
}

#[test]
fn ui_boot_on_ready_episode_plays_it() {
    let ui = Ui::new(
        vec![
            episode(101, DownloadState::Queued),
            episode(102, DownloadState::Downloaded),
        ],
        &[],
    );
    ui.boot();
    ui.boot(); // Default focus: the first unplayed, downloaded episode.
    ui.boot(); // Lire.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned(), "play 102".to_owned()]);
}

// PWR on the root screen blanks it: the Library until t-428, the Accueil
// since, which PWR on Podcasts goes back to.
#[test]
fn ui_pwr_on_the_root_blanks_until_a_button_relights_it() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pwr(); // Podcasts back to the Accueil.
    ui.pwr(); // Screen off.
    ui.boot(); // Relights only: still the Accueil.
    assert_that!(ui.calls()).is_empty();
    assert_that!(ui.home_shown()).is_true();

    ui.boot(); // Podcasts.
    ui.boot();
    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_ringing_alarm_relights_a_blank_screen() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pwr(); // The Accueil (t-428).
    ui.pwr(); // Screen off.
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Ringing);
    ui.boot(); // The screen is lit: BOOT stops the ring.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
}

#[test]
fn ui_pwr_collapses_then_goes_back() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.boot(); // Episodes.
    ui.boot(); // Expand.
    ui.pwr(); // Collapse.
    ui.pwr(); // Back to the Library.
    ui.boot(); // Opens the show again.

    assert_that!(ui.calls())
        .is_equal_to(vec!["select-show 1".to_owned(), "select-show 1".to_owned()]);
}

// Regression (t-243): PWR on the Library blanked the screen over a ringing
// alarm, hiding its controls. Since t-337 PWR snoozes it there; since
// t-428 the Accueil is the screen PWR blanks.
#[test]
fn ui_pwr_while_the_alarm_rings_snoozes_and_keeps_the_screen_lit() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pwr(); // The Accueil.
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Ringing);
    ui.pwr(); // Snoozes (t-337) instead of blanking the screen.
    ui.boot(); // Lit: BOOT acts at once, ending the snooze.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned(), "alarm-stop".to_owned()]);
}

#[test]
fn ui_release_without_press_does_nothing() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.key_up(Key::Return);
    ui.key_up(Key::Escape);
    assert_that!(ui.calls()).is_empty();

    ui.boot(); // Neither blanked nor moved: BOOT opens the show.
    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_press_without_release_does_nothing() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.key_down(Key::Return); // A long BOOT: the firmware sends no release.
    ui.window
        .window()
        .dispatch_event(WindowEvent::KeyPressRepeated {
            text: Key::Return.into(),
        });

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_pwr_on_lecture_goes_back_to_episodes() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.boot(); // Episodes.
    ui.boot(); // Expand.
    ui.boot(); // Lire: Lecture.
    ui.boot(); // Lecture's play/pause.
    ui.pwr(); // Back to Episodes, the row still open on Lire.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "play 101".to_owned(),
        "pause".to_owned(),
        "play 101".to_owned(),
    ]);
}

#[test]
fn ui_landscape_navigation_matches_portrait() {
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        LANDSCAPE,
    );
    ui.boot();
    ui.boot();
    ui.boot();
    ui.pwr(); // Lecture back to Episodes.
    ui.pwr(); // Collapse.
    ui.pwr(); // Library.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "play 101".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

// Regression (t-243): the Library kept a cursor past a shrunk show list, so
// BOOT did nothing and no row showed the focus.
#[test]
fn ui_boot_after_the_show_list_shrinks_opens_the_remaining_show() {
    let ids: Vec<i32> = (1..=8).collect();
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &ids,
        PORTRAIT,
    );
    ui.scroll(600.0); // The cursor follows the first fully visible row.
    ui.boot();
    ui.pwr(); // Back to the Library, the cursor kept.
    let moved = ui.calls();
    assert_that!(moved).has_length(1);
    assert_that!(moved[0].as_str()).is_not_equal_to("select-show 1");

    while ui.shows.row_count() > 1 {
        ui.shows.remove(ui.shows.row_count() - 1);
    }
    ui.boot();

    assert_that!(ui.calls().last().cloned()).is_equal_to(Some("select-show 1".to_owned()));
}

#[test]
fn ui_pwr_on_lecture_from_the_mini_player_goes_back_to_the_library() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    let pod = ui.window.global::<Pod>();
    pod.set_now_playing(101);
    pod.set_now_playing_title("Épisode 101".into());
    pod.set_playback(PlaybackState::Playing);
    ui.tap(250.0, 420.0); // The mini-player band, right of its button.
    ui.boot(); // Lecture's play/pause.
    ui.pwr(); // Back to the Library.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned(), "select-show 1".to_owned()]);
}

/// Lecture of a playing episode, opened from the mini-player, in `size`.
fn lecture(size: PhysicalSize) -> Ui {
    let ui = Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        &[],
        &[SHOW],
        size,
    );
    let pod = ui.window.global::<Pod>();
    pod.set_now_playing(101);
    pod.set_now_playing_title("Épisode 101".into());
    pod.set_playback(PlaybackState::Playing);
    // The mini-player band, right of its button (the rail in landscape).
    if size == PORTRAIT {
        ui.tap(250.0, 420.0);
    } else {
        ui.tap(370.0, 150.0);
    }
    ui
}

// Regression (t-286): 3,418 episodes in one list were hard to scroll; a
// show opens on its years, then a year's months, then a month's episodes,
// and PWR walks back one level at a time.
#[test]
fn ui_show_drills_down_by_year_and_month_and_back() {
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &[2026, 2025],
        &[12, 11],
    );
    ui.boot(); // Library: the show's years.
    ui.boot(); // 2026: its months.
    ui.boot(); // Décembre: its episodes.
    ui.boot(); // Expand.
    ui.pwr(); // Collapse.
    ui.pwr(); // Back to the months.
    ui.pwr(); // Back to the years.
    ui.pwr(); // Back to the Library.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-year 2026".to_owned(),
        "select-month 12".to_owned(),
        "select-month -1".to_owned(),
        "select-year -1".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

// Regression (t-286): a level with a single entry is skipped both ways.
#[test]
fn ui_show_of_one_year_skips_the_years_both_ways() {
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &[2026],
        &[12, 11],
    );
    ui.boot(); // Library: the single year is selected, its months show.
    ui.boot(); // Décembre.
    ui.pwr(); // Back to the months.
    ui.pwr(); // Back to the Library: the years are skipped.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-month 12".to_owned(),
        "select-month -1".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

#[test]
fn ui_years_open_the_tapped_year() {
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &[2026, 2025],
        &[12, 11],
    );
    ui.boot();
    // The second row's middle: status bar, header, pad, first row and gap.
    ui.tap(184.0, 36.0 + 56.0 + 8.0 + 88.0 + 40.0);

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-year 2025".to_owned(),
    ]);
}

// Regression (t-312): the 56 px back disc alone was too small a target;
// the whole header goes back.
#[test]
fn ui_header_title_tap_goes_back() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.boot(); // Library: open the show, straight to its single month.
    ui.tap(250.0, 64.0); // The header's title, right of the back disc.
    ui.boot(); // The Library again: open the show.

    assert_that!(ui.calls())
        .is_equal_to(vec!["select-show 1".to_owned(), "select-show 1".to_owned()]);
}

// Regression (t-312): the seek bar's 48 px zone was too thin; a tap on
// the times below it seeks too.
#[test]
fn ui_seek_tap_on_the_times_seeks_in_portrait() {
    seek_tap(PORTRAIT, 256.0, "seek-by 179");
}

// Regression (t-312): the same in landscape.
#[test]
fn ui_seek_tap_on_the_times_seeks_in_landscape() {
    seek_tap(LANDSCAPE, 204.0, "seek-by 144");
}

// Regression (t-312): the seek zone overflows onto the times only, never
// onto the transport: the −15 button's top edge still goes back 15 s.
#[test]
fn ui_seek_reach_stops_above_the_transport_in_portrait() {
    seek_tap(PORTRAIT, 285.0, "seek-by -15");
}

// Regression (t-312): the same bound in landscape (2 px of gap there).
#[test]
fn ui_seek_reach_stops_above_the_transport_in_landscape() {
    seek_tap(LANDSCAPE, 219.0, "seek-by -15");
}

/// Taps Lecture (1000 s long) at y, in the −15 button's column.
fn seek_tap(size: PhysicalSize, y: f32, expected: &str) {
    let ui = lecture(size);
    ui.window.global::<Pod>().set_duration_s(1000);
    ui.tap(76.0, y);

    assert_that!(ui.calls()).is_equal_to(vec![expected.to_owned()]);
}

// Regression (t-312): the mini-player's 56 px button missed taps at the
// band's edges; it now takes them down to the screen edge.
#[test]
fn ui_mini_player_button_takes_taps_at_the_band_corner() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    let pod = ui.window.global::<Pod>();
    pod.set_now_playing(101);
    pod.set_playback(PlaybackState::Playing);
    ui.tap(1.0, 447.0);

    assert_that!(ui.calls()).is_equal_to(vec!["pause".to_owned()]);
}

// Regression (t-312): in landscape the reduce chevron had no header around
// it; its whole row (cover and title) now reduces.
#[test]
fn ui_landscape_lecture_cover_tap_reduces() {
    let ui = lecture(LANDSCAPE);
    ui.tap(120.0, 90.0); // The cover.
    ui.boot(); // The Library: open the show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}
