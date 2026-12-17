//! The Lecture volume controls' touch zones: the − and + buttons and the
//! bar (t-287, t-288, t-329).

use super::*;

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
