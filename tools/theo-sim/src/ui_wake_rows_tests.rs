//! The line under a Playlist Réveil title (t-345, mockup 10): the row's
//! state, then its show ("Prêt · Bestioles", "40 % · Encore une histoire").

use super::*;
use crate::Format;

impl Ui {
    /// The state a Playlist Réveil row shows, as `WakeState` computes it.
    fn wake_meta(&self, row: WakeEpisode, offline: bool) -> String {
        self.window
            .global::<Format>()
            .invoke_wake_meta(row, offline)
            .to_string()
    }

    /// How many `WakeState::name` elements the window holds (the testing
    /// backend gives a `Text` no accessible label to read).
    fn wake_count(&self, name: &str) -> usize {
        self.wake_elements(name).len()
    }

    /// The `WakeState::name` elements, in row order.
    fn wake_elements(&self, name: &str) -> Vec<ElementHandle> {
        ElementHandle::find_by_element_id(&self.window, &format!("WakeState::{name}")).collect()
    }

    /// The (x, right edge, width) of the first row's `WakeState::name`.
    fn wake_span(&self, name: &str) -> (f32, f32, f32) {
        let element = &self.wake_elements(name)[0];
        let (at, size) = (element.absolute_position(), element.size());
        (at.x, at.x + size.width, size.width)
    }
}

/// A playlist row in `download` at `percent`.
fn row(download: DownloadState, percent: i32) -> WakeEpisode {
    WakeEpisode {
        download,
        download_percent: percent,
        ..wake_row(101)
    }
}

#[test]
fn ui_wake_meta_names_each_state() {
    let ui = wake_ui(&[], PORTRAIT);
    let cases = [
        (row(DownloadState::Downloaded, 100), "Prêt"),
        (row(DownloadState::Downloading, 40), "40 %"),
        (row(DownloadState::Queued, 0), "En attente"),
        (row(DownloadState::Failed, 0), "Échec"),
        (
            WakeEpisode {
                played: true,
                ..row(DownloadState::Downloaded, 100)
            },
            "Écouté",
        ),
        (
            WakeEpisode {
                next: true,
                ..row(DownloadState::Downloaded, 100)
            },
            "prochain",
        ),
        // Next, then played, come before the download.
        (
            WakeEpisode {
                next: true,
                ..row(DownloadState::Failed, 0)
            },
            "prochain",
        ),
        (
            WakeEpisode {
                played: true,
                ..row(DownloadState::Failed, 0)
            },
            "Écouté",
        ),
        (
            WakeEpisode {
                played: true,
                ..row(DownloadState::Downloading, 40)
            },
            "Écouté",
        ),
    ];

    for (episode, expected) in cases {
        let case = format!("{:?} {} %", episode.download, episode.download_percent);
        assert_that!(ui.wake_meta(episode, false))
            .named(&case)
            .is_equal_to(expected.to_owned());
    }
}

#[test]
fn ui_wake_meta_offline_waits_for_the_network() {
    let ui = wake_ui(&[], PORTRAIT);

    assert_that!(ui.wake_meta(row(DownloadState::Queued, 0), true))
        .is_equal_to("Attend le réseau".to_owned());
    assert_that!(ui.wake_meta(row(DownloadState::Downloading, 40), true))
        .is_equal_to("Attend le réseau · 40 %".to_owned());
    assert_that!(ui.wake_meta(row(DownloadState::Downloaded, 100), true))
        .is_equal_to("Prêt".to_owned());
    assert_that!(ui.wake_meta(row(DownloadState::Failed, 0), true)).is_equal_to("Échec".to_owned());
}

#[test]
fn ui_wake_row_shows_its_state_then_its_show() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.open_playlist();

    assert_that!(ui.wake_count("state")).is_equal_to(2);
    assert_that!(ui.wake_count("show")).is_equal_to(2);
    let (_, state_end, _) = ui.wake_span("state");
    let (show_x, _, _) = ui.wake_span("show");
    assert_that!(show_x).is_greater_than_or_equal_to(state_end);
}

#[test]
fn ui_wake_row_long_show_elides_before_the_state() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.window.global::<Pod>().set_network(NetworkState::Offline);
    ui.wake.set_row_data(0, row(DownloadState::Downloading, 40));
    ui.open_playlist();
    let (_, _, short_width) = ui.wake_span("state");

    ui.wake.set_row_data(
        0,
        WakeEpisode {
            show_title: "Une émission au titre beaucoup trop long pour sa ligne".into(),
            ..row(DownloadState::Downloading, 40)
        },
    );
    let (_, state_end, width) = ui.wake_span("state");
    let (show_x, show_end, _) = ui.wake_span("show");

    assert_that!(width).is_equal_to(short_width);
    assert_that!(show_x).is_greater_than_or_equal_to(state_end);
    assert_that!(show_end).is_less_than_or_equal_to(PORTRAIT.width as f32);
}

#[test]
fn ui_wake_row_without_a_show_shows_its_state_alone() {
    let ui = wake_ui(&[101, 102], PORTRAIT);
    ui.wake.set_row_data(
        0,
        WakeEpisode {
            show_title: SharedString::new(),
            ..wake_row(101)
        },
    );
    ui.open_playlist();

    assert_that!(ui.wake_count("state")).is_equal_to(2);
    assert_that!(ui.wake_count("show")).is_equal_to(1);
}
