//! The wall clock in the status bar (t-351, docs/design/README.md §2):
//! "7h05" once synced, "--h--" in corail before. The status bar's text has
//! no accessible label in the testing backend, so the text is checked
//! through `Format.status-clock`, which `ui/main.slint` binds to it.

use std::time::Duration;

use super::*;
use crate::Format;

impl Ui {
    /// The status bar's clock text for these `Pod` clock members.
    fn status_clock(&self, synced: bool, minute: i32) -> String {
        self.window
            .global::<Format>()
            .invoke_status_clock(synced, minute)
            .to_string()
    }
}

#[test]
fn ui_status_clock_shows_the_synced_time() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, 7 * 60 + 5)).is_equal_to("7h05".to_owned());
    assert_that!(ui.status_clock(true, 0)).is_equal_to("0h00".to_owned());
    assert_that!(ui.status_clock(true, 23 * 60 + 59)).is_equal_to("23h59".to_owned());
}

#[test]
fn ui_status_clock_is_unknown_until_synced() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(false, -1)).is_equal_to("--h--".to_owned());
    assert_that!(ui.status_clock(false, 7 * 60)).is_equal_to("--h--".to_owned());
}

#[test]
fn ui_status_clock_is_empty_without_a_time() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, -1)).is_equal_to(String::new());
}

#[test]
fn ui_status_clock_is_empty_out_of_range() {
    let ui = Ui::new(vec![], &[]);

    assert_that!(ui.status_clock(true, 24 * 60)).is_equal_to(String::new());
    assert_that!(ui.status_clock(true, -2)).is_equal_to(String::new());
}

#[test]
fn ui_clock_backend_time_reaches_pod() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::Normal);
    // Monday 16:00 (`alarm::START`, day 20 794) + 61 s.
    backend.tick(Duration::from_secs(61));
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();

    assert_that!(pod.get_clock_synced()).is_true();
    assert_that!(pod.get_clock_day()).is_equal_to(20_794);
    assert_that!(pod.get_clock_minute()).is_equal_to(16 * 60 + 1);
}

#[test]
fn ui_clock_backend_unsynced_is_unknown_until_online() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::NoWifi);
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();
    let unsynced = (pod.get_clock_day(), pod.get_clock_minute());
    backend.set_wifi(true);
    backend.tick(Duration::from_secs(3));
    ui.push_backend(&backend);

    assert_that!(unsynced).is_equal_to((-1, -1));
    assert_that!(pod.get_clock_synced()).is_true();
    assert_that!((pod.get_clock_day(), pod.get_clock_minute())).is_equal_to((20_794, 16 * 60));
}

#[test]
fn ui_clock_backend_reset_drops_the_time() {
    let ui = Ui::new(vec![], &[]);
    let mut backend = theo_sim::Backend::new(theo_sim::Scenario::Normal);
    ui.push_backend(&backend);
    backend.set_scenario(theo_sim::Scenario::NoWifi);
    ui.push_backend(&backend);
    let pod = ui.window.global::<Pod>();

    assert_that!((pod.get_clock_day(), pod.get_clock_minute())).is_equal_to((-1, -1));
}
