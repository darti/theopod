//! Ne plus suivre (t-375): the button ending a show's first level and its
//! confirmation.

use slint::ComponentHandle;
use speculoos::prelude::*;

use super::{DownloadState, Ui, episode};
use crate::{Lookup, UnfollowText};

const FOOTER: &str = "Periods::unfollow-button";
const CONFIRM: &str = "Unfollow::confirm-button";
const CANCEL: &str = "Unfollow::cancel-button";

/// A show of two years, each of two months, opened on its years.
fn opened() -> Ui {
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &[2026, 2025],
        &[12, 11],
    );
    ui.boot(); // Library: the show's years.
    ui
}

/// The episode count the confirmation states (0: none given).
fn episodes(ui: &Ui) -> i32 {
    ui.window.global::<Lookup>().invoke_show_episodes()
}

fn count(ui: &Ui, id: &str) -> usize {
    i_slint_backend_testing::ElementHandle::find_by_element_id(&ui.window, id).count()
}

#[test]
fn unfollow_confirmed_unfollows_the_show_and_goes_to_the_library() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    ui.tap_id(CONFIRM, 0);
    ui.boot(); // The Library: open the show again.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "unfollow 1".to_owned(),
        "select-show 1".to_owned(),
    ]);
}

#[test]
fn unfollow_cancelled_goes_back_to_the_years() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    ui.tap_id(CANCEL, 0);
    ui.boot(); // The years again: open 2026.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-year 2026".to_owned(),
    ]);
}

#[test]
fn unfollow_boot_cancels_never_deletes() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    ui.boot(); // Annuler holds the focus.
    ui.boot(); // The years again: open 2026.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-year 2026".to_owned(),
    ]);
}

#[test]
fn unfollow_pwr_goes_back_to_the_years() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    ui.pwr();
    ui.boot(); // The years again: open 2026.

    assert_that!(ui.calls()).is_equal_to(vec![
        "select-show 1".to_owned(),
        "select-year 2026".to_owned(),
    ]);
}

#[test]
fn unfollow_button_skips_the_deeper_levels() {
    let ui = opened();
    assert_that!(count(&ui, FOOTER)).is_equal_to(1);
    ui.boot(); // 2026: its months.
    assert_that!(count(&ui, FOOTER)).is_equal_to(0);
    ui.boot(); // Décembre: its episodes.

    // Années only: Mois and Épisodes are not the first level (the finder
    // sees the shown screen only).
    assert_that!(count(&ui, FOOTER)).is_equal_to(0);
    assert_that!(count(&ui, "Episodes::unfollow-button")).is_equal_to(0);
}

#[test]
fn unfollow_button_ends_the_months_of_a_single_year_show() {
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &[2026],
        &[12, 11],
    );
    ui.boot(); // Library: the single year is skipped, its months show.
    ui.tap_id(FOOTER, 0); // The months' footer: Années is hidden.
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned(), "unfollow 1".to_owned()]);
}

#[test]
fn unfollow_button_ends_the_episodes_of_a_single_month_show() {
    let ui = Ui::new(vec![episode(101, DownloadState::Downloaded)], &[]);
    ui.boot(); // Library: straight to the single month's episodes.
    ui.tap_id("Episodes::unfollow-button", 0);
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned(), "unfollow 1".to_owned()]);
}

#[test]
fn unfollow_counts_the_episodes_of_every_year() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);

    // Two years of one episode each (the test backend's rows).
    assert_that!(episodes(&ui)).is_equal_to(2);
}

#[test]
fn unfollow_text_counts_one_many_or_none() {
    let ui = opened();
    let text = ui.window.global::<UnfollowText>();

    assert_that!(text.invoke_episodes(1).to_string())
        .is_equal_to("Son épisode sera effacé de la carte.".to_owned());
    assert_that!(text.invoke_episodes(12).to_string())
        .is_equal_to("Ses 12 épisodes seront effacés de la carte.".to_owned());
    assert_that!(text.invoke_episodes(0).to_string())
        .is_equal_to("Ses épisodes seront effacés de la carte.".to_owned());
}

#[test]
fn unfollow_past_32_years_gives_no_count() {
    let years = (1990..2023).rev().collect::<Vec<_>>();
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &years,
        &[12, 11],
    );
    ui.boot();
    ui.scroll(10_000.0); // The footer ends the long list.
    ui.tap_id(FOOTER, 0);

    assert_that!(episodes(&ui)).is_equal_to(0);
}

#[test]
fn unfollow_counts_the_years_past_the_first_block() {
    let years = (2000..2010).rev().collect::<Vec<_>>();
    let ui = Ui::periods(
        vec![episode(101, DownloadState::Downloaded)],
        &years,
        &[12, 11],
    );
    ui.boot();
    ui.scroll(10_000.0); // The footer ends the long list.
    ui.tap_id(FOOTER, 0);

    assert_that!(episodes(&ui)).is_equal_to(10);
}

#[test]
fn unfollow_waits_for_the_backend_to_hold_the_show() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    // The backend moved to another show: Supprimer does nothing.
    ui.window.global::<super::Pod>().set_selected_show(99);
    ui.tap_id(CONFIRM, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
    assert_that!(count(&ui, CONFIRM)).is_equal_to(1);
}

#[test]
fn unfollow_header_back_goes_back_to_the_years() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    ui.tap_id("Header::back-zone", 0);

    assert_that!(count(&ui, CONFIRM)).is_equal_to(0);
    assert_that!(count(&ui, FOOTER)).is_equal_to(1);
}

#[test]
fn unfollow_card_removed_leaves_the_confirmation() {
    let ui = opened();
    ui.tap_id(FOOTER, 0);
    let pod = ui.window.global::<super::Pod>();
    pod.set_storage_ready(false);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);
    pod.set_storage_ready(true);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::ZERO);

    assert_that!(count(&ui, CONFIRM)).is_equal_to(0);
}
