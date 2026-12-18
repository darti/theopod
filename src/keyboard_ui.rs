//! The keyboard's keys, as window key events (ADR-0056, t-390).
//!
//! The keyboard emits `Pod.keyboard-key` / `Pod.keyboard-erase` from inside
//! a Slint callback, which runs inside `dispatch_event`: dispatching again
//! there would re-enter the window. The callbacks only queue the edit; the
//! UI loop drains the queue once per pass, after `update_timers_and_
//! animations` and before rendering, so a key is in the field before the
//! frame is drawn. Nothing is logged: the text may be a password.
use alloc::{collections::VecDeque, rc::Rc, string::String};
use core::cell::RefCell;

use slint::{
    SharedString,
    platform::{Key, WindowEvent, software_renderer::MinimalSoftwareWindow},
};

use crate::Pod;

/// What the keyboard asked for.
enum Edit {
    /// Type this character (or a space) at the cursor.
    Type(String),
    /// Erase the character before the cursor.
    Erase,
}

/// The edits waiting for the UI loop.
#[derive(Clone, Default)]
pub struct Queue {
    edits: Rc<RefCell<VecDeque<Edit>>>,
}

impl Queue {
    /// Queues the keyboard's callbacks of `pod`.
    pub fn connect(&self, pod: &Pod<'_>) {
        let edits = self.edits.clone();
        pod.on_keyboard_key(move |key| edits.borrow_mut().push_back(Edit::Type(key.into())));
        let edits = self.edits.clone();
        pod.on_keyboard_erase(move || edits.borrow_mut().push_back(Edit::Erase));
    }

    /// Dispatches every queued edit to `window` as a key press and release.
    /// Call it from the UI loop, never from a Slint callback.
    pub fn drain(&self, window: &MinimalSoftwareWindow) {
        loop {
            // Released before dispatching: a callback may queue again.
            let Some(edit) = self.edits.borrow_mut().pop_front() else {
                break;
            };
            let text: SharedString = match edit {
                Edit::Type(key) => key.into(),
                Edit::Erase => Key::Backspace.into(),
            };
            for event in [
                WindowEvent::KeyPressed { text: text.clone() },
                WindowEvent::KeyReleased { text },
            ] {
                if let Err(error) =
                    slint::platform::WindowAdapter::window(window).dispatch_event_with_result(event)
                {
                    log::error!("key event dropped: {error}");
                }
            }
        }
    }
}
