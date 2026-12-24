//! The Accueil's two pages (t-495): a horizontal swipe apart, the second
//! with the Wi-Fi switch and Éteindre.

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

use super::*;
use crate::{EraseState, NetworkState};

const PODCASTS: &str = "Home::podcasts";
const WIFI: &str = "Home::wifi";
const POWER: &str = "Home::power";

fn home(size: PhysicalSize) -> Ui {
    Ui::at_home(vec![episode(101, DownloadState::Downloaded)], size)
}

/// Lets the page settle.
fn settled() {
    mock_elapsed_time(std::time::Duration::from_millis(300));
}

/// A drag of `dx` px (and `dy`) from the middle of the grid, in steps.
fn swipe(ui: &Ui, size: PhysicalSize, dx: f32, dy: f32) {
    let (x, y) = (size.width as f32 / 2.0, size.height as f32 / 2.0);
    let steps: Vec<_> = (1..=4)
        .map(|i| i as f32 / 4.0)
        .map(|part| (x + dx * part, y + dy * part))
        .collect();
    ui.drag((x, y), &steps);
    settled();
}

/// Whether the whole of `id` lies inside the window; the finder skips an
/// element clipped away.
fn on_screen(ui: &Ui, size: PhysicalSize, id: &str) -> bool {
    let Some(element) = ElementHandle::find_by_element_id(&ui.window, id).next() else {
        return false;
    };
    let (at, extent) = (element.absolute_position(), element.size());
    at.x >= 0.0
        && at.y >= 0.0
        && at.x + extent.width <= size.width as f32
        && at.y + extent.height <= size.height as f32
}

fn swipes_between_pages(size: PhysicalSize) {
    let ui = home(size);
    assert_that!(on_screen(&ui, size, PODCASTS)).is_true();
    assert_that!(on_screen(&ui, size, WIFI)).is_false();

    swipe(&ui, size, -120.0, 10.0);
    assert_that!(on_screen(&ui, size, PODCASTS)).is_false();
    assert_that!(on_screen(&ui, size, WIFI)).is_true();
    assert_that!(on_screen(&ui, size, POWER)).is_true();

    swipe(&ui, size, 120.0, 10.0);
    assert_that!(on_screen(&ui, size, PODCASTS)).is_true();
    assert_that!(ui.home_shown()).is_true();
    assert_that!(ui.calls()).is_empty();
}

#[test]
fn ui_home_swipe_changes_page_in_portrait() {
    swipes_between_pages(PORTRAIT);
}

#[test]
fn ui_home_swipe_changes_page_in_landscape() {
    swipes_between_pages(LANDSCAPE);
}

// The tiles keep the 8 px under the status bar; the dots stay below them.
#[test]
fn ui_home_pages_start_under_the_status_bar() {
    let ui = home(PORTRAIT);
    let top = |id: &str| ui.element(id, 0).absolute_position().y;
    assert_that!(top(PODCASTS)).is_equal_to(36.0 + 8.0);
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    assert_that!(top(WIFI)).is_equal_to(36.0 + 8.0);
}

#[test]
fn ui_home_short_swipe_springs_back() {
    let ui = home(PORTRAIT);
    swipe(&ui, PORTRAIT, -30.0, 0.0);

    assert_that!(on_screen(&ui, PORTRAIT, PODCASTS)).is_true();
    assert_that!(ui.home_shown()).is_true();
}

#[test]
fn ui_home_swipe_past_the_last_page_stays() {
    let ui = home(PORTRAIT);
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    swipe(&ui, PORTRAIT, -120.0, 0.0);

    assert_that!(on_screen(&ui, PORTRAIT, WIFI)).is_true();
    assert_that!(ui.calls()).is_empty();
}

// A swipe that starts on a tile must not press it.
#[test]
fn ui_home_swipe_on_the_power_tile_does_not_power_off() {
    let ui = home(PORTRAIT);
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    let tile = ui.element(POWER, 0);
    let (at, extent) = (tile.absolute_position(), tile.size());
    let (x, y) = (at.x + extent.width - 10.0, at.y + extent.height / 2.0);
    ui.drag((x, y), &[(x - 20.0, y), (x - 40.0, y), (x - 100.0, y)]);
    ui.drag((x, y), &[(x - 20.0, y), (x - 100.0, y), (x - 10.0, y)]);
    settled();
    ui.drag((x - 100.0, y), &[(x - 60.0, y), (x, y)]);
    settled();

    assert_that!(ui.calls()).is_empty();
    assert_that!(on_screen(&ui, PORTRAIT, PODCASTS)).is_true();
}

// Nor does a vertical or a steep one that stays inside the tile; a mostly
// vertical one turns no page either.
#[test]
fn ui_home_vertical_drag_on_the_power_tile_does_not_power_off() {
    let ui = home(PORTRAIT);
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    let tile = ui.element(POWER, 0);
    let (at, extent) = (tile.absolute_position(), tile.size());
    let x = at.x + extent.width / 2.0;
    let (top, bottom) = (at.y + 20.0, at.y + extent.height - 20.0);
    for (from, to) in [
        ((x, top), (x, bottom)),
        ((x, bottom), (x, top)),
        ((x + 30.0, top), (x - 20.0, bottom)),
        ((x - 30.0, top), (x + 25.0, bottom)),
    ] {
        let at = |part: f32| {
            (
                from.0 + (to.0 - from.0) * part,
                from.1 + (to.1 - from.1) * part,
            )
        };
        ui.drag(from, &[at(0.25), at(0.5), at(0.75), at(1.0)]);
        settled();
        assert_that!(ui.calls()).is_empty();
        assert_that!(on_screen(&ui, PORTRAIT, POWER)).is_true();
    }
}

#[test]
fn ui_home_power_tile_powers_off() {
    let ui = home(LANDSCAPE);
    swipe(&ui, LANDSCAPE, -120.0, 0.0);
    ui.tap_id(POWER, 0);

    assert_that!(ui.calls()).is_equal_to(vec!["power-off".to_owned()]);
}

#[test]
fn ui_home_wifi_tile_flips_the_switch() {
    let ui = home(PORTRAIT);
    let log = ui.calls.clone();
    let window = ui.window.as_weak();
    ui.pod().on_wifi_power(move |on| {
        log.borrow_mut().push(format!("wifi-power {on}"));
        window
            .upgrade()
            .expect("the window lives")
            .global::<Pod>()
            .set_wifi_on(on);
    });
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    ui.tap_id(WIFI, 0);
    ui.tap_id(WIFI, 0);

    assert_that!(ui.calls()).is_equal_to(vec![
        "wifi-power false".to_owned(),
        "wifi-power true".to_owned(),
    ]);
}

// BOOT never opens a tile out of sight: it brings the first page back.
#[test]
fn ui_home_boot_on_the_second_page_returns_to_the_first() {
    let ui = home(PORTRAIT);
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    ui.boot();
    settled();
    assert_that!(ui.home_shown()).is_true();
    assert_that!(on_screen(&ui, PORTRAIT, PODCASTS)).is_true();
    ui.boot(); // Podcasts.
    ui.boot(); // The show.

    assert_that!(ui.calls()).is_equal_to(vec!["select-show 1".to_owned()]);
}

// A ring's Arrêter leaves the second page for Lecture; back lands on the
// first.
#[test]
fn ui_home_visit_starts_on_the_first_page() {
    let ui = home(PORTRAIT);
    let pod = ui.pod();
    pod.set_now_playing(101);
    pod.set_playback(PlaybackState::Playing);
    ui.settle();
    swipe(&ui, PORTRAIT, -120.0, 0.0);
    ui.pod().set_alarm_ring(AlarmRing::Ringing);
    ui.boot(); // Arrêter: Lecture.
    assert_that!(ui.home_shown()).is_false();
    ui.pwr();
    settled();

    assert_that!(on_screen(&ui, PORTRAIT, PODCASTS)).is_true();
}

/// Shows each notice kind in turn, with its name.
fn each_notice(ui: &Ui, mut check: impl FnMut(&str)) {
    let pod = ui.pod();
    let mut show = |name: &str| {
        ui.settle();
        assert_that!(ui.count("NoticeChip")).is_equal_to(1);
        check(name);
    };
    pod.set_charging(false);
    pod.set_battery_percent(80);
    pod.set_network(NetworkState::Connecting);
    show("connecting");
    pod.set_network(NetworkState::Offline);
    show("offline");
    pod.set_erase_state(EraseState::Erasing);
    show("erasing");
    pod.set_erase_state(EraseState::Failed);
    show("erase failed");
    pod.set_erase_state(EraseState::Idle);
    pod.set_battery_known(true);
    pod.set_battery_percent(8);
    show("battery");
    // Plugging in counts only past the first second.
    mock_elapsed_time(std::time::Duration::from_secs(1));
    pod.set_charging(true);
    show("charging");
}

/// No notice is cut short by « … », beside the widest clock (22h22) and
/// « --h-- »: the text ends before its slot does.
fn notice_chips_fit(size: PhysicalSize) {
    let ui = home(size);
    for synced in [true, false] {
        for language in [Language::Fr, Language::En] {
            ui.set_language(language);
            ui.pod().set_clock_synced(synced);
            ui.pod().set_clock_minute(22 * 60 + 22);
            each_notice(&ui, |name| {
                let chip = ElementHandle::find_by_element_type_name(&ui.window, "NoticeChip")
                    .next()
                    .expect("the chip");
                let text = ui.element("NoticeChip::label", 0);
                let end = text.absolute_position().x + text.size().width;
                let slot = chip.absolute_position().x + chip.size().width;
                assert!(text.size().width > 0.0, "{name}: no text");
                assert!(end < slot, "{name} ({language:?}): {end} of {slot}");
            });
        }
    }
}

#[test]
fn ui_home_notice_chip_is_never_cut_short_in_portrait() {
    notice_chips_fit(PORTRAIT);
}

#[test]
fn ui_home_notice_chip_is_never_cut_short_in_landscape() {
    notice_chips_fit(LANDSCAPE);
}

/// The tiles' bounds: left, top, width, height.
fn tiles(ui: &Ui, ids: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    ids.iter()
        .map(|id| {
            let tile = ui.element(id, 0);
            let (at, extent) = (tile.absolute_position(), tile.size());
            (at.x, at.y, extent.width, extent.height)
        })
        .collect()
}

/// Every notice in turn, on both pages: the tiles stay where they are, and
/// the chip fits between the screen's edge and the clock.
fn notices_leave_the_tiles_in_place(size: PhysicalSize) {
    let first = [PODCASTS, "Home::alarm", "Home::player", "Home::settings"];
    let second = [WIFI, POWER];
    let ui = home(size);
    ui.pod().set_clock_synced(true);
    ui.pod().set_clock_minute(20 * 60 + 48);
    ui.settle();
    let before = tiles(&ui, &first);
    for (step, page) in [&first[..], &second[..]].into_iter().enumerate() {
        if step == 1 {
            swipe(&ui, size, -120.0, 0.0);
        }
        ui.pod().set_network(NetworkState::Online);
        ui.settle();
        assert_that!(ui.banner()).is_none();
        let quiet = tiles(&ui, page);
        for network in [NetworkState::Offline, NetworkState::Connecting] {
            ui.pod().set_network(network);
            ui.settle();
            assert_that!(ui.banner()).is_some();
            assert_that!(tiles(&ui, page)).is_equal_to(quiet.clone());

            let chip = ElementHandle::find_by_element_type_name(&ui.window, "NoticeChip")
                .next()
                .expect("the chip");
            let clock = ui.element("StatusBar::clock-text", 0);
            let right = chip.absolute_position().x + chip.size().width;
            assert_that!(chip.absolute_position().x).is_greater_than_or_equal_to(0.0);
            assert_that!(right).is_less_than_or_equal_to(clock.absolute_position().x);
            assert_that!(chip.size().height).is_less_than_or_equal_to(36.0);
        }
    }
    swipe(&ui, size, 120.0, 0.0);
    assert_that!(tiles(&ui, &first)).is_equal_to(before);
}

#[test]
fn ui_home_notice_leaves_the_tiles_in_place_in_portrait() {
    notices_leave_the_tiles_in_place(PORTRAIT);
}

#[test]
fn ui_home_notice_leaves_the_tiles_in_place_in_landscape() {
    notices_leave_the_tiles_in_place(LANDSCAPE);
}

// The other screens keep the whole banner, and the house at the left.
#[test]
fn ui_home_notice_chip_shows_on_the_accueil_only() {
    let ui = home(PORTRAIT);
    ui.pod().set_network(NetworkState::Offline);
    ui.settle();
    assert_that!(ui.count("NoticeChip")).is_equal_to(1);
    assert_that!(ui.count("Notice")).is_equal_to(0);
    ui.boot(); // Podcasts.
    ui.settle();

    assert_that!(ui.count("NoticeChip")).is_equal_to(0);
    assert_that!(ui.count("Notice")).is_equal_to(1);
}
