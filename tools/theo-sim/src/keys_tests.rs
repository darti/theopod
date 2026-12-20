use super::*;
use speculoos::prelude::*;

#[test]
fn keys_action_for_lowercase_letters_maps_actions() {
    assert_that!(action_for("f")).is_equal_to(Some(Action::ToggleSpeed));
    assert_that!(action_for("r")).is_equal_to(Some(Action::Rotate));
    assert_that!(action_for("w")).is_equal_to(Some(Action::Wifi));
    assert_that!(action_for("c")).is_equal_to(Some(Action::Charge));
    assert_that!(action_for("s")).is_equal_to(Some(Action::Snapshot));
    assert_that!(action_for("g")).is_equal_to(Some(Action::Gallery));
}

// Regression (t-209): with Caps Lock (or Shift) the letters were unmapped and
// reached the firmware UI.
#[test]
fn keys_action_for_uppercase_letters_maps_same_actions() {
    assert_that!(action_for("F")).is_equal_to(Some(Action::ToggleSpeed));
    assert_that!(action_for("R")).is_equal_to(Some(Action::Rotate));
    assert_that!(action_for("W")).is_equal_to(Some(Action::Wifi));
    assert_that!(action_for("C")).is_equal_to(Some(Action::Charge));
    assert_that!(action_for("S")).is_equal_to(Some(Action::Snapshot));
    assert_that!(action_for("G")).is_equal_to(Some(Action::Gallery));
}

#[test]
fn keys_action_for_plus_and_equals_raise_volume() {
    assert_that!(action_for("+")).is_equal_to(Some(Action::VolumeUp));
    assert_that!(action_for("=")).is_equal_to(Some(Action::VolumeUp));
    assert_that!(action_for("-")).is_equal_to(Some(Action::VolumeDown));
}

#[test]
fn keys_action_for_digits_map_scenarios() {
    assert_that!(action_for("1")).is_equal_to(Some(Action::Scenario(1)));
    assert_that!(action_for("6")).is_equal_to(Some(Action::Scenario(6)));
    assert_that!(action_for("7")).is_none();
}

#[test]
fn keys_return_press_and_release_map_boot() {
    assert_that!(action_for(RETURN)).is_equal_to(Some(Action::BootPress));
    assert_that!(release_for(RETURN)).is_equal_to(Some(Action::BootRelease));
}

#[test]
fn keys_escape_maps_pwr_on_press_only() {
    assert_that!(action_for(ESCAPE)).is_equal_to(Some(Action::Pwr));
    assert_that!(release_for(ESCAPE)).is_none();
}

#[test]
fn keys_unmapped_text_maps_nothing() {
    assert_that!(action_for("x")).is_none();
    assert_that!(action_for("")).is_none();
    assert_that!(action_for("ff")).is_none();
    assert_that!(release_for("f")).is_none();
}

/// Whether `action` should run asleep. Exhaustive: a new `Action` variant
/// fails to compile here until it is classified.
fn expected_while_asleep(action: Action) -> bool {
    match action {
        // The gallery is a simulator window, not the device (t-242).
        Action::BootPress
        | Action::BootRelease
        | Action::Snapshot
        | Action::JumpToAlarm
        | Action::RingNow
        | Action::Gallery => true,
        Action::Scenario(_)
        | Action::ToggleSpeed
        | Action::Rotate
        | Action::VolumeUp
        | Action::VolumeDown
        | Action::Wifi
        | Action::Charge
        // The AXP2101 key cannot wake the chip (ADR-0035).
        | Action::Pwr => false,
    }
}

// Regression (t-209): while asleep, scenario and other keys still mutated the
// backend (a scenario switch even reset it to awake behind a hidden window).
#[test]
fn keys_allowed_while_asleep_matches_the_classification() {
    let every = [
        Action::BootPress,
        Action::BootRelease,
        Action::Snapshot,
        Action::JumpToAlarm,
        Action::RingNow,
        Action::Gallery,
        Action::Scenario(1),
        Action::ToggleSpeed,
        Action::Rotate,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::Wifi,
        Action::Charge,
        Action::Pwr,
    ];
    for action in every {
        assert_that!(allowed_while_asleep(action)).is_equal_to(expected_while_asleep(action));
    }
}

#[test]
fn keys_alarm_controls_map_a_and_n() {
    assert_that!(action_for("a")).is_equal_to(Some(Action::JumpToAlarm));
    assert_that!(action_for("N")).is_equal_to(Some(Action::RingNow));
}

#[test]
fn keys_return_and_escape_match_slint_key_text() {
    let ret: slint::SharedString = slint::platform::Key::Return.into();
    let esc: slint::SharedString = slint::platform::Key::Escape.into();
    assert_that!(ret.as_str()).is_equal_to(RETURN);
    assert_that!(esc.as_str()).is_equal_to(ESCAPE);
}

#[test]
fn button_target_is_the_gallery_on_its_keyboard_page() {
    assert_that!(button_target(true, true, KEYBOARD_PAGE)).is_equal_to(ButtonTarget::Gallery);
}

#[test]
fn button_target_is_the_gallery_on_its_handwriting_page() {
    assert_that!(button_target(true, true, HANDWRITING_PAGE)).is_equal_to(ButtonTarget::Gallery);
    assert_that!(button_target(true, true, HANDWRITING_PAGE + 1)).is_equal_to(ButtonTarget::Device);
}

#[test]
fn button_target_is_the_device_when_the_gallery_is_hidden() {
    assert_that!(button_target(true, false, KEYBOARD_PAGE)).is_equal_to(ButtonTarget::Device);
}

#[test]
fn button_target_is_the_device_on_other_gallery_pages() {
    assert_that!(button_target(true, true, 0)).is_equal_to(ButtonTarget::Device);
    assert_that!(button_target(true, true, 2)).is_equal_to(ButtonTarget::Device);
}

// Regression (t-341): asleep, BOOT must reach the device to wake it, even
// with the gallery on its keyboard page.
#[test]
fn button_target_is_the_device_while_asleep() {
    assert_that!(button_target(false, true, KEYBOARD_PAGE)).is_equal_to(ButtonTarget::Device);
}

// Regression (t-341): a BOOT press on the device released after the
// gallery's keyboard page appeared must still be released on the device.
#[test]
fn boot_release_goes_where_the_press_went() {
    let mut router = BootRouter::default();
    assert_that!(router.press(ButtonTarget::Device)).is_equal_to(ButtonTarget::Device);
    assert_that!(router.release(ButtonTarget::Gallery)).is_equal_to(ButtonTarget::Device);
}

#[test]
fn boot_release_without_a_press_goes_to_the_current_target() {
    let mut router = BootRouter::default();
    assert_that!(router.release(ButtonTarget::Gallery)).is_equal_to(ButtonTarget::Gallery);
}

#[test]
fn boot_router_forgets_the_press_after_its_release() {
    let mut router = BootRouter::default();
    router.press(ButtonTarget::Gallery);
    router.release(ButtonTarget::Device);
    assert_that!(router.release(ButtonTarget::Device)).is_equal_to(ButtonTarget::Device);
}

#[test]
fn boot_release_of_a_gallery_press_stays_on_the_gallery() {
    let mut router = BootRouter::default();
    router.press(ButtonTarget::Gallery);
    assert_that!(router.release(ButtonTarget::Device)).is_equal_to(ButtonTarget::Gallery);
}

#[test]
fn boot_router_clear_forgets_the_press() {
    let mut router = BootRouter::default();
    router.press(ButtonTarget::Gallery);
    router.clear();
    assert_that!(router.release(ButtonTarget::Device)).is_equal_to(ButtonTarget::Device);
}
