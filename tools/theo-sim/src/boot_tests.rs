use super::*;
use speculoos::prelude::*;

const HOLD: u32 = 2000;

fn boot() -> Boot {
    Boot::new(HOLD)
}

#[test]
fn boot_short_press_forwards_press_then_release() {
    let mut boot = boot();
    assert_that!(boot.pressed(0)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Pressed)));
    assert_that!(boot.released(100)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Released)));
}

#[test]
fn boot_repeated_press_forwards_once_and_keeps_deadline() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    assert_that!(boot.pressed(500)).is_none();
    assert_that!(boot.poll(1999)).is_none();
    assert_that!(boot.poll(2000)).is_equal_to(Some(BootAction::Stop));
}

#[test]
fn boot_release_without_press_is_ignored() {
    assert_that!(boot().released(10)).is_none();
}

#[test]
fn boot_poll_one_ms_before_deadline_does_nothing() {
    let mut boot = boot();
    let _ = boot.pressed(1000);
    assert_that!(boot.poll(2999)).is_none();
}

#[test]
fn boot_poll_at_deadline_stops() {
    let mut boot = boot();
    let _ = boot.pressed(1000);
    assert_that!(boot.poll(3000)).is_equal_to(Some(BootAction::Stop));
}

#[test]
fn boot_poll_after_stop_does_not_stop_twice() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    assert_that!(boot.poll(2250)).is_none();
}

#[test]
fn boot_repeat_after_stop_is_ignored() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    assert_that!(boot.pressed(2100)).is_none();
    assert_that!(boot.poll(5000)).is_none();
}

#[test]
fn boot_release_after_stop_is_not_forwarded() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    assert_that!(boot.released(2300)).is_none();
}

#[test]
fn boot_press_after_stop_and_release_is_forwarded() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    let _ = boot.released(2300);
    boot.wake();
    assert_that!(boot.pressed(3000)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Pressed)));
}

#[test]
fn boot_reset_while_down_forwards_release() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    assert_that!(boot.reset()).is_equal_to(Some(BootAction::Forward(ButtonEvent::Released)));
    assert_that!(boot.poll(5000)).is_none();
    assert_that!(boot.pressed(6000)).is_some();
}

#[test]
fn boot_reset_after_stop_forwards_nothing() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    assert_that!(boot.reset()).is_none();
    assert_that!(boot.pressed(3000)).is_some();
}

#[test]
fn boot_reset_when_idle_forwards_nothing() {
    assert_that!(boot().reset()).is_none();
}

// Regression (t-209): a long press stops the pod, and BOOT then wakes it
// instead of clicking the hidden window.
#[test]
fn boot_stop_puts_the_device_to_sleep() {
    let mut boot = boot();
    assert_that!(boot.is_awake()).is_true();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    assert_that!(boot.is_awake()).is_false();
}

#[test]
fn boot_press_while_asleep_wakes_and_swallows_release() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    let _ = boot.released(2100);
    assert_that!(boot.pressed(3000)).is_equal_to(Some(BootAction::Wake));
    assert_that!(boot.is_awake()).is_true();
    assert_that!(boot.released(3100)).is_none();
}

#[test]
fn boot_press_after_wake_forwards_normally() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    let _ = boot.released(2100);
    let _ = boot.pressed(3000);
    let _ = boot.released(3100);
    assert_that!(boot.pressed(4000)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Pressed)));
    assert_that!(boot.released(4100)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Released)));
}

#[test]
fn boot_repeat_while_asleep_wakes_once() {
    let mut boot = boot();
    boot.sleep();
    assert_that!(boot.pressed(0)).is_equal_to(Some(BootAction::Wake));
    assert_that!(boot.pressed(500)).is_none();
    assert_that!(boot.poll(5000)).is_none();
}

#[test]
fn boot_wake_by_button_while_key_held_swallows_nothing_new() {
    // Long press, then the control window's Wake button: the key-up of the
    // long press is still not forwarded.
    let mut boot = boot();
    let _ = boot.pressed(0);
    let _ = boot.poll(2000);
    boot.wake();
    assert_that!(boot.released(2300)).is_none();
    assert_that!(boot.pressed(3000)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Pressed)));
}

#[test]
fn boot_reset_after_wake_press_swallows_release_state() {
    let mut boot = boot();
    boot.sleep();
    let _ = boot.pressed(0);
    assert_that!(boot.reset()).is_none();
    assert_that!(boot.pressed(100)).is_equal_to(Some(BootAction::Forward(ButtonEvent::Pressed)));
}

// Regression (t-209): sleeping with a press held kept its long-press deadline
// (a spurious `Stop` later) and forwarded its release to the hidden window.
#[test]
fn boot_sleep_while_pressed_cancels_long_press_and_release() {
    let mut boot = boot();
    let _ = boot.pressed(0);
    boot.sleep();
    assert_that!(boot.poll(2000)).is_none();
    assert_that!(boot.released(2100)).is_none();
    assert_that!(boot.pressed(3000)).is_equal_to(Some(BootAction::Wake));
    assert_that!(boot.released(3100)).is_none();
}
