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
    AlarmRing, DownloadState, Episode, MainWindow, NetworkState, Period, PlaybackState, Pod, Show,
    WakeEpisode,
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

#[path = "ui_edge_tests.rs"]
mod edge;

#[path = "ui_settings_tests.rs"]
mod settings;

#[path = "ui_keyboard_tests.rs"]
mod keyboard;

#[path = "ui_wifi_tests.rs"]
mod wifi;

#[path = "ui_clock_tests.rs"]
mod clock;

#[path = "ui_unfollow_tests.rs"]
mod unfollow;

const SHOW: i32 = 1;

/// Portrait, the default device orientation.
const PORTRAIT: PhysicalSize = PhysicalSize::new(368, 448);
/// Landscape, the device turned a quarter.
const LANDSCAPE: PhysicalSize = PhysicalSize::new(448, 368);

/// Installs the Slint testing backend with mock time on this thread.
fn install_backend() {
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

    /// Shows the Library of one show holding `episodes`, `wake` in the Wake
    /// playlist. The callbacks update the models like the backend does and
    /// are recorded.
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

    fn dated(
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
        pod.on_play(move |id| {
            log.borrow_mut().push(format!("play {id}"));
            if let Some(window) = weak.upgrade() {
                let pod = window.global::<Pod>();
                pod.set_now_playing(id);
                pod.set_playback(PlaybackState::Playing);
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
        pod.on_volume_up(move || log.borrow_mut().push("volume-up".to_owned()));
        let log = calls.clone();
        pod.on_volume_down(move || log.borrow_mut().push("volume-down".to_owned()));
        let log = calls.clone();
        pod.on_volume_set(move |percent| log.borrow_mut().push(format!("volume-set {percent}")));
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
    let ui = Ui::new(vec![episode(101, DownloadState::Queued)], &[101]);
    ui.boot(); // Library: open the show.
    ui.boot(); // Episodes: expand the focused row.
    ui.boot(); // Écouté (Lire is disabled: not downloaded).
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
            episode(101, DownloadState::Queued),
            episode(102, DownloadState::Queued),
        ],
        &[],
    );
    ui.boot();
    ui.boot(); // Expand row 0; Écouté is its first enabled button.
    ui.boot();

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "mark-played 101".to_owned(),
    ]);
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

#[test]
fn ui_pwr_on_library_blanks_until_a_button_relights_it() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pwr(); // Screen off.
    ui.boot(); // Relights only.
    assert_that!(ui.calls()).is_empty();

    ui.boot();
    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_ringing_alarm_relights_a_blank_screen() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.pwr();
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
// alarm, hiding its controls. Since t-337 PWR snoozes it there.
#[test]
fn ui_pwr_while_the_alarm_rings_snoozes_and_keeps_the_screen_lit() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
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

/// The volume buttons end this far above the bottom edge.
const VOLUME_BOTTOM: f32 = 12.0;
/// The volume buttons' size.
const VOLUME_SIZE: f32 = 64.0;

// Regression (t-288): taps between the volume buttons and the bottom edge
// missed them, and the user read the missed taps as seconds of lag.
#[test]
fn ui_volume_taps_below_and_beside_the_buttons_reach_them_in_portrait() {
    volume_taps_reach_the_buttons(PORTRAIT);
}

#[test]
fn ui_volume_taps_below_and_beside_the_buttons_reach_them_in_landscape() {
    volume_taps_reach_the_buttons(LANDSCAPE);
}

fn volume_taps_reach_the_buttons(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    let middle = height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0;
    ui.tap(44.0, height - 1.0); // Below −, on the last row.
    ui.tap(width - 44.0, height - 1.0); // Below +.
    ui.tap(1.0, middle); // Left of −.
    ui.tap(width - 1.0, middle); // Right of +.

    assert_that!(ui.calls()).is_equal_to(vec![
        "volume-down".to_owned(),
        "volume-up".to_owned(),
        "volume-down".to_owned(),
        "volume-up".to_owned(),
    ]);
}

#[test]
fn ui_volume_reach_stops_above_the_buttons_and_the_bar_in_portrait() {
    volume_reach_is_bounded(PORTRAIT);
}

#[test]
fn ui_volume_reach_stops_above_the_buttons_and_the_bar_in_landscape() {
    volume_reach_is_bounded(LANDSCAPE);
}

fn volume_reach_is_bounded(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    // 2 px above the row, where the transport row may sit: above −, then
    // above the bar (a transport button may take that one).
    let above = height - VOLUME_BOTTOM - VOLUME_SIZE - 2.0;
    ui.tap(44.0, above);
    ui.tap(width / 2.0, above);

    let calls = ui.calls();
    assert_that!(calls.iter().any(|c| c.starts_with("volume"))).is_false();
}

/// `Theme.screen-margin`, also how far the volume buttons reach sideways.
const MARGIN: f32 = 16.0;
/// `Theme.s2`, the spacing of the volume row.
const GAP: f32 = 8.0;

// Regression (t-329): the volume bar was hard to hit; its touch zone now
// covers the icon, the value and the strip below it, down to the edge.
#[test]
fn ui_volume_bar_zone_covers_icon_value_and_below_in_portrait() {
    volume_bar_zone_is_wide(PORTRAIT);
}

#[test]
fn ui_volume_bar_zone_covers_icon_value_and_below_in_landscape() {
    volume_bar_zone_is_wide(LANDSCAPE);
}

fn volume_bar_zone_is_wide(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    let middle = height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0;
    // The centres of the 24 px icon and of the value (28 px at least).
    ui.tap(MARGIN + VOLUME_SIZE + GAP + 12.0, middle);
    ui.tap(width - MARGIN - VOLUME_SIZE - GAP - 14.0, middle);
    ui.tap(width / 2.0, height - 1.0);

    let sets = volume_sets(&ui.calls());
    assert_that!(sets.len()).is_equal_to(3);
    assert_that!(sets[0]).is_equal_to(0);
    assert_that!(sets[1]).is_equal_to(100);
    // Icon and value differ in width: the bar's centre is off the screen's.
    assert_that!((45..=55).contains(&sets[2])).is_true();
}

// Regression (t-329): the bar's zone starts where the buttons' reach ends,
// with no overlap and no dead gap between them.
#[test]
fn ui_volume_buttons_and_bar_zones_meet_without_overlap_in_portrait() {
    volume_zones_meet(PORTRAIT);
}

#[test]
fn ui_volume_buttons_and_bar_zones_meet_without_overlap_in_landscape() {
    volume_zones_meet(LANDSCAPE);
}

fn volume_zones_meet(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    let middle = height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0;
    let edge = MARGIN + VOLUME_SIZE + MARGIN;
    ui.tap(edge - 1.0, middle);
    ui.tap(edge + 1.0, middle);
    ui.tap(width - edge + 1.0, middle);
    ui.tap(width - edge - 1.0, middle);

    assert_that!(ui.calls()).is_equal_to(vec![
        "volume-down".to_owned(),
        "volume-set 0".to_owned(),
        "volume-up".to_owned(),
        "volume-set 100".to_owned(),
    ]);
}

// Regression (t-287): the volume changed only by the − and + buttons; a
// touch on the bar now sets it, and a drag follows the finger.
#[test]
fn ui_volume_bar_tap_sets_the_volume_in_portrait() {
    volume_bar_tap_sets_it(PORTRAIT);
}

#[test]
fn ui_volume_bar_tap_sets_the_volume_in_landscape() {
    volume_bar_tap_sets_it(LANDSCAPE);
}

fn volume_bar_tap_sets_it(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    ui.tap(width / 2.0, height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0);

    // The bar sits near the middle of the row, a few pixels off centre.
    let sets = volume_sets(&ui.calls());
    assert_that!(sets.len()).is_equal_to(1);
    assert_that!((45..=55).contains(&sets[0])).is_true();
}

/// The values of the `volume-set` calls, failing on any other call.
fn volume_sets(calls: &[String]) -> Vec<i32> {
    calls
        .iter()
        .map(|c| {
            c.strip_prefix("volume-set ")
                .and_then(|p| p.parse().ok())
                .unwrap_or_else(|| panic!("not a volume-set call: {c}"))
        })
        .collect()
}

// Regression (t-287): a drag follows the finger, off the bar too, and
// clamps at the ends.
#[test]
fn ui_volume_bar_drag_follows_the_finger_and_clamps_in_portrait() {
    volume_bar_drag_clamps(PORTRAIT);
}

#[test]
fn ui_volume_bar_drag_follows_the_finger_and_clamps_in_landscape() {
    volume_bar_drag_clamps(LANDSCAPE);
}

fn volume_bar_drag_clamps(size: PhysicalSize) {
    let ui = lecture(size);
    let (width, height) = (size.width as f32, size.height as f32);
    let y = height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0;
    ui.drag((width / 2.0, y), &[(width - 1.0, y), (1.0, y - 40.0)]);

    let sets = volume_sets(&ui.calls());
    assert_that!(sets.len()).is_equal_to(3);
    assert_that!((45..=55).contains(&sets[0])).is_true();
    assert_that!(sets[1..].to_vec()).is_equal_to(vec![100, 0]);
}

// Regression (t-287): a press sends each value once; the next press sends
// again, even the same value.
#[test]
fn ui_volume_bar_sends_each_value_once_per_press() {
    let ui = lecture(PORTRAIT);
    let (width, height) = (PORTRAIT.width as f32, PORTRAIT.height as f32);
    let y = height - VOLUME_BOTTOM - VOLUME_SIZE / 2.0;
    let x = width / 2.0;
    ui.drag((x, y), &[(x, y), (x + 0.4, y - 10.0), (x, y)]);
    ui.tap(x, y);

    let sets = volume_sets(&ui.calls());
    assert_that!(sets.len()).is_equal_to(2);
    assert_that!(sets[1]).is_equal_to(sets[0]);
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
