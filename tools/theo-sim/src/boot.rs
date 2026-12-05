//! BOOT button as the firmware sees it: every press is forwarded at once, a
//! press held for the long-press delay stops the device instead of clicking.

use theo_drivers::{ButtonEvent, LongPress};

/// Long-press delay; mirrors `src/input.rs` (ADR-0008).
pub const LONG_PRESS_MS: u32 = 2000;

/// What the simulator must do about a BOOT change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootAction {
    /// Deliver this change to the firmware UI.
    Forward(ButtonEvent),
    /// The press became a long press: put the device to sleep.
    Stop,
    /// BOOT was pressed while asleep: wake the device. The matching release
    /// is not forwarded.
    Wake,
}

/// Turns host key events (with auto-repeat) into the firmware's BOOT changes.
#[derive(Debug)]
pub struct Boot {
    press: LongPress,
    /// The key is physically down, whether or not the press was forwarded.
    down: bool,
    /// The device is awake; asleep, a press wakes instead of clicking.
    awake: bool,
    /// The press in progress woke the device: its release is swallowed.
    swallow_release: bool,
}

impl Boot {
    /// Detects long presses of `hold_ms` milliseconds.
    #[must_use]
    pub fn new(hold_ms: u32) -> Self {
        Self {
            press: LongPress::new(hold_ms),
            down: false,
            awake: true,
            swallow_release: false,
        }
    }

    /// Whether the device is awake.
    #[must_use]
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    /// The device went to sleep (a long press already does this).
    ///
    /// A press in progress ends like a long press: no later `Stop`, and its
    /// release is not forwarded.
    pub fn sleep(&mut self) {
        self.awake = false;
        self.press.held();
    }

    /// The device woke up (by the control window or a BOOT press).
    pub fn wake(&mut self) {
        self.awake = true;
    }

    /// Key down at `now_ms`; auto-repeat while down is ignored. Asleep, the
    /// press wakes the device and is not forwarded.
    pub fn pressed(&mut self, now_ms: u64) -> Option<BootAction> {
        if self.down {
            return None;
        }
        self.down = true;
        if !self.awake {
            self.awake = true;
            self.swallow_release = true;
            return Some(BootAction::Wake);
        }
        self.press
            .changed(ButtonEvent::Pressed, now_ms)
            .map(BootAction::Forward)
    }

    /// Key up at `now_ms`; not forwarded after a long press.
    pub fn released(&mut self, now_ms: u64) -> Option<BootAction> {
        if !self.down {
            return None;
        }
        self.down = false;
        if std::mem::take(&mut self.swallow_release) {
            return None;
        }
        self.press
            .changed(ButtonEvent::Released, now_ms)
            .map(BootAction::Forward)
    }

    /// `Stop` once, when the press in progress reaches its deadline.
    pub fn poll(&mut self, now_ms: u64) -> Option<BootAction> {
        let deadline = self.press.deadline_ms()?;
        if now_ms < deadline {
            return None;
        }
        self.press.held();
        self.awake = false;
        Some(BootAction::Stop)
    }

    /// Focus lost: the key-up will never arrive. Closes a forwarded press.
    pub fn reset(&mut self) -> Option<BootAction> {
        // `now_ms` only matters for presses.
        self.released(0)
    }
}

#[cfg(test)]
#[path = "boot_tests.rs"]
mod boot_tests;
