//! Playlist Réveil of the firmware UI (t-336), opened from Réveil: the Wake
//! playlist, reordered and trimmed in its edit mode.
//!
//! Like the other UI tests, these check what the UI asks of `Pod`.

use i_slint_backend_testing::ElementHandle;

use super::*;
use crate::Lookup;

impl Ui {
    /// The id `name` of `component` in the orientation of the window:
    /// landscape ids end in `-wide`.
    fn wide_id(&self, component: &str, name: &str) -> String {
        let size = self.window.window().size();
        let suffix = if size.width > size.height {
            "-wide"
        } else {
            ""
        };
        format!("{component}::{name}{suffix}")
    }

    /// The `nth` element with the qualified id `id`, if any.
    fn find(&self, id: &str, nth: usize) -> Option<ElementHandle> {
        ElementHandle::find_by_element_id(&self.window, id).nth(nth)
    }

    /// A tap on the centre of the `nth` element with the qualified id `id`.
    fn tap_wake(&self, id: &str, nth: usize) {
        let element = self
            .find(id, nth)
            .unwrap_or_else(|| panic!("no element {id} #{nth}"));
        let at = element.absolute_position();
        let size = element.size();
        self.tap(at.x + size.width / 2.0, at.y + size.height / 2.0);
    }

    /// Opens Playlist Réveil from the Accueil, through Réveil.
    pub(super) fn open_playlist(&self) {
        self.open_alarm();
        self.open_playlist_row();
    }

    /// A tap on Réveil's Playlist row, scrolled into view in portrait (it
    /// sits under the day tiles).
    pub(super) fn open_playlist_row(&self) {
        let size = self.window.window().size();
        if size.height > size.width {
            self.scroll(400.0);
        }
        self.tap_wake(&self.wide_id("AlarmOverview", "playlist-row"), 0);
    }

    /// Whether the playlist is in its edit mode: "Ajouter" shows only out
    /// of it, rows or not.
    fn editing(&self) -> bool {
        self.find("AlarmPlaylist::add", 0).is_none()
    }

    /// Marks row `index` alone as the next ring's episode.
    pub(super) fn set_next(&self, index: usize) {
        for i in 0..self.wake.row_count() {
            let mut row = self.wake.row_data(i).expect("a playlist row");
            row.next = i == index;
            self.wake.set_row_data(i, row);
        }
    }

    /// The subtitle of Réveil's Playlist row, narrow (landscape) or not.
    fn playlist_subtitle(&self, wide: bool) -> String {
        self.window
            .global::<Lookup>()
            .invoke_wake_summary(wide)
            .to_string()
    }
}

/// The centre of a header's back button, under the 36 px status bar.
const BACK: (f32, f32) = (32.0, 64.0);

/// The UI with `wake` in the Wake playlist, in `size`.
fn wake_ui(wake: &[i32], size: PhysicalSize) -> Ui {
    Ui::with(
        vec![episode(101, DownloadState::Downloaded)],
        wake,
        &[SHOW],
        size,
    )
}

#[test]
fn ui_wake_boot_enters_and_leaves_the_edit_mode() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.open_playlist();
    let before = ui.editing();
    ui.boot();
    let entered = ui.editing();
    ui.boot();

    assert_that!(before).is_false();
    assert_that!(entered).is_true();
    assert_that!(ui.editing()).is_false();
}

#[test]
fn ui_wake_tapping_modifier_enters_the_edit_mode() {
    let ui = wake_ui(&[101], LANDSCAPE);
    ui.open_playlist();
    ui.tap_wake("AlarmPlaylist::edit", 0);

    assert_that!(ui.editing()).is_true();
}

#[test]
fn ui_wake_pwr_leaves_the_edit_mode_then_goes_back() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.pwr();
    let left = !ui.editing();
    ui.pwr();

    assert_that!(left).is_true();
    // Back on Réveil: its master switch answers.
    ui.tap_wake("AlarmOverview::master", 0);
    assert_that!(ui.calls()).is_equal_to(vec!["alarm-toggle".to_owned()]);
}

#[test]
fn ui_wake_reopening_leaves_the_edit_mode() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap(BACK.0, BACK.1);
    ui.open_playlist_row();

    assert_that!(ui.editing()).is_false();
}

#[test]
fn ui_wake_arrows_move_by_one() {
    let ui = wake_ui(&[101, 102, 103], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap_wake("WakeRow::down", 0);
    ui.tap_wake("WakeRow::up", 2);

    assert_that!(ui.calls()).is_equal_to(vec![
        "wake-move 101 1".to_owned(),
        "wake-move 103 1".to_owned(),
    ]);
}

#[test]
fn ui_wake_arrows_move_a_middle_row_both_ways() {
    let ui = wake_ui(&[101, 102, 103], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap_wake("WakeRow::up", 1);
    ui.tap_wake("WakeRow::down", 1);

    assert_that!(ui.calls()).is_equal_to(vec![
        "wake-move 102 0".to_owned(),
        "wake-move 102 2".to_owned(),
    ]);
}

#[test]
fn ui_wake_arrows_stop_at_the_ends() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap_wake("WakeRow::up", 0);
    ui.tap_wake("WakeRow::down", 1);

    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_wake_cross_removes_the_episode() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap_wake("WakeRow::remove", 1);

    assert_that!(ui.calls()).is_equal_to(vec!["wake-remove 102".to_owned()]);
    assert_that!(ui.wake_ids()).is_equal_to(vec![101]);
}

#[test]
fn ui_wake_removing_the_last_episode_leaves_the_edit_mode() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.open_playlist();
    ui.boot();
    ui.tap_wake("WakeRow::remove", 0);
    let after_remove = ui.editing();
    ui.boot();

    assert_that!(after_remove).is_false();
    // Nothing to edit: BOOT stays out of the edit mode.
    assert_that!(ui.editing()).is_false();
}

#[test]
fn ui_wake_empty_playlist_keeps_boot_out_of_the_edit_mode() {
    let ui = wake_ui(&[], PORTRAIT);
    ui.open_playlist();
    let opened = ui.find("AlarmPlaylist::edit", 0).is_some();
    ui.boot();

    assert_that!(opened).is_true();
    assert_that!(ui.editing()).is_false();
}

#[test]
fn ui_wake_full_playlist_disables_add() {
    let ids: Vec<i32> = (1..=50).collect();
    let ui = wake_ui(&ids, PORTRAIT);
    ui.open_playlist();
    ui.scroll(10_000.0);
    ui.tap_wake("AlarmPlaylist::add", 0);
    ui.boot(); // Still on the playlist: enters the edit mode.

    assert_that!(ui.editing()).is_true();
    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_wake_shorter_list_leaves_no_blank_at_the_end() {
    let ids: Vec<i32> = (1..=12).collect();
    let ui = wake_ui(&ids, PORTRAIT);
    ui.open_playlist();
    ui.scroll(10_000.0);
    ui.boot(); // "Ajouter" and the caption go: the list shortens.
    let last = ElementHandle::find_by_element_id(&ui.window, "WakeRow::remove")
        .last()
        .expect("the last row");
    let bottom = last.absolute_position().y + last.size().height;

    // Its 48 px button ends near the window's bottom, not mid-screen.
    assert_that!(bottom).is_greater_than(PORTRAIT.height as f32 - 60.0);
}

#[test]
fn ui_wake_add_opens_the_library() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.open_playlist();
    ui.tap_wake("AlarmPlaylist::add", 0);
    ui.boot(); // The Library: opens its first show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

#[test]
fn ui_wake_lookup_finds_the_next_episode_in_every_block() {
    let ids: Vec<i32> = (1..=50).collect();
    let ui = wake_ui(&ids, PORTRAIT);
    let lookup = ui.window.global::<Lookup>();
    let none = lookup.invoke_wake_next_index();
    let found: Vec<i32> = [0, 9, 10, 25, 49]
        .into_iter()
        .map(|index| {
            ui.set_next(index);
            lookup.invoke_wake_next_index()
        })
        .collect();

    assert_that!(none).is_equal_to(-1);
    assert_that!(found).is_equal_to(vec![0, 9, 10, 25, 49]);
}

#[test]
fn ui_wake_overview_names_the_next_episode_in_portrait() {
    let ui = wake_ui(&[101, 102, 103], PORTRAIT);
    let without = ui.playlist_subtitle(false);
    ui.set_next(1);

    assert_that!(without.as_str()).is_equal_to("Rien de prêt : son intégré");
    assert_that!(ui.playlist_subtitle(false).as_str()).is_equal_to("3 épisodes · prochain : n°2");
}

#[test]
fn ui_wake_overview_names_only_the_next_episode_when_narrow() {
    let ui = wake_ui(&[101, 102, 103], LANDSCAPE);
    ui.set_next(2);

    assert_that!(ui.playlist_subtitle(true).as_str()).is_equal_to("prochain n°3");
}

#[test]
fn ui_wake_overview_counts_one_episode_in_the_singular() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.set_next(0);

    assert_that!(ui.playlist_subtitle(false).as_str()).is_equal_to("1 épisode · prochain : n°1");
}

// Regression (t-338): the overview warns ahead that a ring plays the tone.
#[test]
fn ui_wake_overview_without_a_ready_episode_warns_of_the_tone() {
    let ui = wake_ui(&[101], PORTRAIT);
    let lookup = ui.window.global::<Lookup>();

    assert_that!(lookup.invoke_wake_tone()).is_true();
    assert_that!(ui.playlist_subtitle(false).as_str()).is_equal_to("Rien de prêt : son intégré");
    assert_that!(ui.playlist_subtitle(true).as_str()).is_equal_to("Sonnerie");
}

#[test]
fn ui_wake_overview_with_a_ready_episode_has_no_tone_warning() {
    let ui = wake_ui(&[101], PORTRAIT);
    ui.set_next(0);

    assert_that!(ui.window.global::<Lookup>().invoke_wake_tone()).is_false();
}

#[test]
fn ui_wake_overview_of_an_empty_playlist_warns_of_the_tone() {
    let ui = wake_ui(&[], PORTRAIT);

    assert_that!(ui.window.global::<Lookup>().invoke_wake_tone()).is_true();
    assert_that!(ui.playlist_subtitle(false).as_str()).is_equal_to("Vide : son intégré");
}

#[path = "ui_wake_rows_tests.rs"]
mod rows;
