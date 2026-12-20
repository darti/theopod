//! Single mapping from a typed key to a simulator action.

/// What a simulator key press asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Switch to scenario `1..=6`.
    Scenario(i32),
    /// Toggle speed 1 / 30.
    ToggleSpeed,
    /// Rotate the panel.
    Rotate,
    /// Volume up.
    VolumeUp,
    /// Volume down.
    VolumeDown,
    /// Toggle Wi-Fi.
    Wifi,
    /// Toggle the charging cable.
    Charge,
    /// BOOT key down (Return).
    BootPress,
    /// BOOT key up (Return).
    BootRelease,
    /// Save a PNG of the device window (and of the gallery, if shown).
    Snapshot,
    /// Move the clock to the next alarm and ring it.
    JumpToAlarm,
    /// Ring the alarm now.
    RingNow,
    /// Show or hide the design-system gallery.
    Gallery,
    /// Short PWR press (Escape): "back" in the UI.
    Pwr,
}

/// Text of Return in Slint and winit key events.
pub const RETURN: &str = "\n";

/// Text of Escape in Slint and winit key events (`Key::Escape`, U+001B).
pub const ESCAPE: &str = "\u{1b}";

/// Maps the text of a key event to an action.
///
/// Letters match in either case (Caps Lock, Shift). Return is BOOT: this is
/// its press; see [`release_for`] for its release.
#[must_use]
pub fn action_for(text: &str) -> Option<Action> {
    match text.to_ascii_lowercase().as_str() {
        "1" => Some(Action::Scenario(1)),
        "2" => Some(Action::Scenario(2)),
        "3" => Some(Action::Scenario(3)),
        "4" => Some(Action::Scenario(4)),
        "5" => Some(Action::Scenario(5)),
        "6" => Some(Action::Scenario(6)),
        "f" => Some(Action::ToggleSpeed),
        "r" => Some(Action::Rotate),
        "+" | "=" => Some(Action::VolumeUp),
        "-" => Some(Action::VolumeDown),
        "w" => Some(Action::Wifi),
        "c" => Some(Action::Charge),
        "s" => Some(Action::Snapshot),
        "a" => Some(Action::JumpToAlarm),
        "n" => Some(Action::RingNow),
        "g" => Some(Action::Gallery),
        RETURN => Some(Action::BootPress),
        ESCAPE => Some(Action::Pwr),
        _ => None,
    }
}

/// Maps the text of a key release to an action (only Return has one).
#[must_use]
pub fn release_for(text: &str) -> Option<Action> {
    (text == RETURN).then_some(Action::BootRelease)
}

/// Whether `action` may run while the device is asleep.
///
/// Asleep, only BOOT (which wakes the device), snapshots, the alarm controls
/// (a ring wakes the device) and the gallery (a simulator window, not the
/// device) act; the Wake button and closing the window bypass actions and
/// always work.
#[must_use]
pub fn allowed_while_asleep(action: Action) -> bool {
    matches!(
        action,
        Action::BootPress
            | Action::BootRelease
            | Action::Snapshot
            | Action::JumpToAlarm
            | Action::RingNow
            | Action::Gallery
    )
}

/// The gallery's « Clavier » page (0-based): `GalleryWindow.keyboard-page`.
///
/// Only this page takes BOOT and PWR; the Wi-Fi pages after it are a view.
pub const KEYBOARD_PAGE: i32 = 3;

/// The gallery's Écriture page (`handwriting-page` in `gallery.slint`).
pub const HANDWRITING_PAGE: i32 = 4;

/// Who receives the BOOT and PWR buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonTarget {
    /// The device window (the firmware UI).
    Device,
    /// The gallery's keyboard page (t-341): BOOT is Entrée, PWR is Retour.
    Gallery,
}

/// The gallery takes the buttons only while it shows its keyboard page and
/// the device is awake (asleep, BOOT wakes the device).
pub fn button_target(awake: bool, gallery_shown: bool, gallery_page: i32) -> ButtonTarget {
    if awake && gallery_shown && (gallery_page == KEYBOARD_PAGE || gallery_page == HANDWRITING_PAGE)
    {
        ButtonTarget::Gallery
    } else {
        ButtonTarget::Device
    }
}

/// Sends a BOOT release where its press went, whatever shows meanwhile.
#[derive(Debug, Default)]
pub struct BootRouter {
    pressed: Option<ButtonTarget>,
}

impl BootRouter {
    /// Remembers the press's target and returns it.
    pub fn press(&mut self, target: ButtonTarget) -> ButtonTarget {
        self.pressed = Some(target);
        target
    }

    /// The press's target, or `current` without a press.
    pub fn release(&mut self, current: ButtonTarget) -> ButtonTarget {
        self.pressed.take().unwrap_or(current)
    }

    /// Forgets the press (the window lost focus: no release will come).
    pub fn clear(&mut self) {
        self.pressed = None;
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod keys_tests;
