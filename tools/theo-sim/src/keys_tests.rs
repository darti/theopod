use super::*;
use speculoos::prelude::*;

#[test]
fn keys_action_for_lowercase_letters_maps_actions() {
    assert_that!(action_for("f")).is_equal_to(Some(Action::ToggleSpeed));
    assert_that!(action_for("r")).is_equal_to(Some(Action::Rotate));
    assert_that!(action_for("w")).is_equal_to(Some(Action::Wifi));
    assert_that!(action_for("c")).is_equal_to(Some(Action::Charge));
    assert_that!(action_for("s")).is_equal_to(Some(Action::Snapshot));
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
fn keys_unmapped_text_maps_nothing() {
    assert_that!(action_for("x")).is_none();
    assert_that!(action_for("")).is_none();
    assert_that!(action_for("ff")).is_none();
    assert_that!(release_for("f")).is_none();
}

// Regression (t-209): while asleep, scenario and other keys still mutated the
// backend (a scenario switch even reset it to awake behind a hidden window).
#[test]
fn keys_allowed_while_asleep_only_boot_snapshot_and_alarm() {
    let allowed = [
        Action::BootPress,
        Action::BootRelease,
        Action::Snapshot,
        Action::JumpToAlarm,
        Action::RingNow,
    ];
    let refused = [
        Action::Scenario(1),
        Action::ToggleSpeed,
        Action::Rotate,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::Wifi,
        Action::Charge,
    ];
    for action in allowed {
        assert_that!(allowed_while_asleep(action)).is_true();
    }
    for action in refused {
        assert_that!(allowed_while_asleep(action)).is_false();
    }
}

#[test]
fn keys_alarm_controls_map_a_and_n() {
    assert_that!(action_for("a")).is_equal_to(Some(Action::JumpToAlarm));
    assert_that!(action_for("N")).is_equal_to(Some(Action::RingNow));
}
