//! Ça sonne and the snooze screen of the firmware UI (t-337): shown over
//! every screen while the alarm rings or is snoozed.
//!
//! Like the other UI tests, these check what the UI asks of `Pod`.

use i_slint_backend_testing::ElementHandle;

use super::*;
use crate::{Lookup, RingClock};

/// The Wake episode the rings play.
const WAKE: i32 = 101;

impl Ui {
    /// The UI ringing: `episode` playing (-1: the tone), in `size`.
    pub(super) fn ringing(episode: i32, size: PhysicalSize) -> Self {
        let ui = Self::with(
            vec![super::episode(WAKE, DownloadState::Downloaded)],
            &[WAKE],
            &[SHOW],
            size,
        );
        let pod = ui.window.global::<Pod>();
        if episode >= 0 {
            pod.set_now_playing(episode);
            pod.set_now_playing_title("Toutânkhamon".into());
            pod.set_playback(PlaybackState::Playing);
        }
        pod.set_alarm_ring(AlarmRing::Ringing);
        ui
    }

    /// The ring screen's element `name`, `-wide` in landscape.
    fn ring_element(&self, name: &str) -> ElementHandle {
        let size = self.window.window().size();
        let suffix = if size.width > size.height {
            "-wide"
        } else {
            ""
        };
        let id = format!("AlarmRinging::{name}{suffix}");
        ElementHandle::find_by_element_id(&self.window, &id)
            .next()
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    /// The track's disc centre at rest, and where it stops at the end.
    fn ring_track(&self) -> ((f32, f32), (f32, f32)) {
        let track = self.ring_element("track");
        let at = track.absolute_position();
        let size = track.size();
        let y = at.y + size.height / 2.0;
        // The disc sits centred in the track's height, its padding equal on
        // every side: its centre is half the height from either end.
        let half = size.height / 2.0;
        ((at.x + half, y), (at.x + size.width - half, y))
    }

    /// Slides the track's disc by `dx` from its rest, in four moves.
    fn ring_slide(&self, dx: f32) {
        let ((x, y), _) = self.ring_track();
        let moves: Vec<(f32, f32)> = (1..=4).map(|i| (x + dx * i as f32 / 4.0, y)).collect();
        self.drag((x, y), &moves);
    }

    /// The length the disc travels to the end of the track.
    fn ring_travel(&self) -> f32 {
        let ((from, _), (to, _)) = self.ring_track();
        to - from
    }

    /// Taps the centre of the ring screen's element `name`.
    fn ring_tap(&self, name: &str) {
        let element = self.ring_element(name);
        let at = element.absolute_position();
        let size = element.size();
        self.tap(at.x + size.width / 2.0, at.y + size.height / 2.0);
    }

    /// The alarm's ring state.
    fn ring_state(&self) -> AlarmRing {
        self.window.global::<Pod>().get_alarm_ring()
    }

    /// The ring's time and date as the screen shows them, "" unknown.
    fn ring_face(&self) -> (String, String) {
        let face = self.window.global::<RingClock>();
        (face.invoke_time().into(), face.invoke_date().into())
    }

    /// Sets the wall clock (`clock-day`, `clock-minute`).
    fn set_clock(&self, day: i32, minute: i32) {
        let pod = self.window.global::<Pod>();
        pod.set_clock_day(day);
        pod.set_clock_minute(minute);
    }
}

#[test]
fn ui_ring_boot_stops_and_opens_lecture_paused() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.boot(); // Arrêter.
    assert_that!(ui.window.global::<Pod>().get_playback()).is_equal_to(PlaybackState::Paused);
    ui.boot(); // Lecture, focus on play/pause: resumes.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned(), "resume".to_owned()]);
}

#[test]
fn ui_ring_lecture_after_arreter_goes_home() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.boot(); // Arrêter: Lecture.
    ui.pwr(); // Back to the Accueil (t-428), its tile there to tap.
    ui.tap_id("Home::podcasts", 0); // BOOT would open Lecture: it is paused.
    ui.boot(); // Opens its show.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned(), "select-show 1".to_owned()]);
}

#[test]
fn ui_ring_boot_on_the_tone_stays_on_the_screen_below() {
    let ui = Ui::ringing(-1, PORTRAIT);
    ui.boot(); // Arrêter.
    ui.boot(); // The Library again: opens its show.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned(), "select-show 1".to_owned()]);
}

#[test]
fn ui_ring_pwr_snoozes() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.pwr();

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned()]);
    assert_that!(ui.ring_state()).is_equal_to(AlarmRing::Snoozed);
}

#[test]
fn ui_ring_boot_while_snoozed_stops() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.pwr(); // Snoozed.
    ui.boot(); // Arrêter.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned(), "alarm-stop".to_owned()]);
    assert_that!(ui.ring_state()).is_equal_to(AlarmRing::Idle);
}

#[test]
fn ui_ring_pwr_while_snoozed_blanks_until_a_button_relights_it() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.pwr(); // Snoozed.
    ui.pwr(); // Screen off.
    ui.boot(); // Relights only.
    ui.boot(); // Arrêter.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned(), "alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_snooze_end_relights_a_blank_screen() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.pwr(); // Snoozed.
    ui.pwr(); // Screen off.
    ui.window.global::<Pod>().set_alarm_ring(AlarmRing::Ringing);
    ui.boot(); // Lit: Arrêter at once.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned(), "alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_tapping_encore_snoozes_in_portrait() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.ring_tap("snooze");

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned()]);
}

#[test]
fn ui_ring_tapping_encore_snoozes_in_landscape() {
    let ui = Ui::ringing(WAKE, LANDSCAPE);
    ui.ring_tap("snooze");

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned()]);
}

#[test]
fn ui_ring_sliding_to_the_end_stops_in_portrait() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.ring_slide(ui.ring_travel() + 20.0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_sliding_to_the_end_stops_in_landscape() {
    let ui = Ui::ringing(WAKE, LANDSCAPE);
    ui.ring_slide(ui.ring_travel() + 20.0);

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_released_near_the_end_stops() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.ring_slide(ui.ring_travel() - 4.0); // Within the 8 px slack.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_released_before_the_end_springs_back() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    let travel = ui.ring_travel();
    ui.ring_slide(travel - 16.0); // Short of the slack: nothing.
    assert_that!(ui.calls()).is_empty();

    // Back at rest: a slide half the way from the rest does nothing either.
    ui.ring_slide(travel / 2.0 + 8.0);
    assert_that!(ui.calls()).is_empty();

    // A full slide from the rest stops.
    ui.ring_slide(travel + 20.0);
    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned()]);
}

#[test]
fn ui_ring_slide_starting_off_the_disc_does_nothing() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    let ((x, y), (end, _)) = ui.ring_track();
    let height = ui.ring_element("track").size().height;
    // From the label just past the disc, past the end.
    ui.drag((x + height, y), &[(end + 40.0, y)]);
    // A tap on the disc.
    ui.tap(x, y);

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_ring_covers_the_screen_below_until_it_stops() {
    // Where the Library's first show row sits.
    let row = (184.0, 140.0);
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.tap(row.0, row.1); // Covered: nothing.
    ui.boot(); // Arrêter: Lecture.
    ui.pwr(); // Back to the Accueil (t-428), uncovered.
    ui.tap_id("Home::podcasts", 0);
    ui.tap(row.0, row.1); // Opens the show.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-stop".to_owned(), "select-show 1".to_owned()]);
}

#[test]
fn ui_ring_face_is_the_wall_clock() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.set_clock(20_802, 7 * 60 + 5);

    assert_that!(ui.ring_face()).is_equal_to(("7h05".to_owned(), "mardi 15 décembre".to_owned()));
}

#[test]
fn ui_ring_face_follows_the_clock_while_ringing() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.set_clock(20_802, 23 * 60 + 59);
    ui.set_clock(20_803, 0);

    assert_that!(ui.ring_face())
        .is_equal_to(("0h00".to_owned(), "mercredi 16 décembre".to_owned()));
}

#[test]
fn ui_ring_face_without_a_clock_is_unknown() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    let unknown = (String::new(), String::new());

    for (day, minute) in [(-1, -1), (20_802, -1), (-1, 7 * 60 + 5), (20_802, 1440)] {
        ui.set_clock(20_802, 7 * 60 + 5);
        ui.set_clock(day, minute);

        assert_that!(ui.ring_face())
            .named(&format!("{day} {minute}"))
            .is_equal_to(&unknown);
    }
}

#[test]
fn ui_ring_place_is_the_episode_rank_in_the_playlist() {
    let ids: Vec<i32> = (1..=50).collect();
    let ui = Ui::new(vec![], &ids);
    let lookup = ui.window.global::<Lookup>();
    let indexes: Vec<i32> = [1, 10, 11, 26, 50, 51]
        .into_iter()
        .map(|id| lookup.invoke_wake_index(id))
        .collect();

    assert_that!(indexes).is_equal_to(vec![0, 9, 10, 25, 49, -1]);
    assert_that!(lookup.invoke_wake_place(2).to_string())
        .is_equal_to("Émission 1 · n°2 de la playlist".to_owned());
    assert_that!(lookup.invoke_wake_place(51).to_string()).is_empty();
    assert_that!(lookup.invoke_in_wake(50)).is_true();
    assert_that!(lookup.invoke_in_wake(51)).is_false();
}

#[test]
fn ui_ring_snoozed_covers_the_screen_below() {
    let ui = Ui::ringing(WAKE, PORTRAIT);
    ui.pwr(); // Snoozed.
    ui.tap(184.0, 140.0); // The Library's first show row: covered.

    assert_that!(ui.calls()).is_equal_to(vec!["alarm-snooze".to_owned()]);
    assert_that!(ui.ring_state()).is_equal_to(AlarmRing::Snoozed);
}

// Regression (t-338): the tone's card says why no episode plays.
#[test]
fn ui_ring_tone_card_says_no_episode_is_ready() {
    let ui = Ui::ringing(-1, PORTRAIT);

    assert_that!(ElementHandle::find_by_element_id(&ui.window, "RingCard::reason").count())
        .is_equal_to(1);
}

#[test]
fn ui_ring_episode_card_has_no_tone_reason() {
    let ui = Ui::ringing(WAKE, LANDSCAPE);

    assert_that!(ElementHandle::find_by_element_id(&ui.window, "RingCard::reason").count())
        .is_equal_to(0);
}

#[test]
fn ui_ring_tone_card_fits_the_landscape_column() {
    let ui = Ui::ringing(-1, LANDSCAPE);
    let reason = ElementHandle::find_by_element_id(&ui.window, "RingCard::reason")
        .next()
        .expect("the tone's reason");

    // The two lines end inside the screen.
    assert_that!(reason.size().height).is_equal_to(2.0 * 27.0);
    assert_that!(reason.absolute_position().y + reason.size().height)
        .is_less_than_or_equal_to(LANDSCAPE.height as f32);
}

#[test]
fn ui_ring_place_without_a_show_is_the_rank_alone() {
    let ui = Ui::new(vec![], &[1, 2]);
    ui.wake.set_row_data(
        1,
        WakeEpisode {
            show_title: SharedString::new(),
            ..wake_row(2)
        },
    );

    assert_that!(
        ui.window
            .global::<Lookup>()
            .invoke_wake_place(2)
            .to_string()
    )
    .is_equal_to("n°2 de la playlist".to_owned());
}
