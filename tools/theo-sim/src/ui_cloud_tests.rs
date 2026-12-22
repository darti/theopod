//! The cloud of a remote episode (t-486): a tap downloads it only.

use i_slint_backend_testing::ElementHandle;
use speculoos::prelude::*;

use super::{DownloadState, Ui, episode};

const CLOUD: &str = "EpisodeState::cloud-touch";
const PLAYED: &str = "EpisodeRow::played-button";

fn count(ui: &Ui, id: &str) -> usize {
    ElementHandle::find_by_element_id(&ui.window, id).count()
}

// Regression (t-486): tapping the cloud of an episode off the pod expanded
// its row instead of downloading it.
#[test]
fn cloud_tap_downloads_without_opening_the_row() {
    let ui = Ui::new(vec![episode(101, DownloadState::Remote)], &[]);
    ui.boot(); // Library: open the show.
    ui.tap_id(CLOUD, 0);

    assert_that!(ui.calls())
        .is_equal_to(vec!["select-show 1".to_owned(), "download 101".to_owned()]);
    assert_that!(count(&ui, PLAYED)).is_equal_to(0);
}

#[test]
fn cloud_is_only_on_remote_episodes() {
    let ui = Ui::new(
        vec![
            episode(101, DownloadState::Queued),
            episode(102, DownloadState::Downloaded),
            episode(103, DownloadState::Remote),
        ],
        &[],
    );
    ui.boot();

    assert_that!(count(&ui, CLOUD)).is_equal_to(1);
}
