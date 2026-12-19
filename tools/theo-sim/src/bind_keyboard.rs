//! The keyboard's bridge, as the firmware does it (ADR-0056).
//!
//! The keyboard reports `Pod.keyboard-key` and `Pod.keyboard-erase`; this
//! turns them into window key events for the focused `TextInput`, queued
//! and dispatched once the current event handler has returned (a handler
//! must not dispatch into its own window). Nothing is logged: the text may
//! be a password.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString, Timer};
use theo_wifi::Passphrase;

use crate::{Pod, TextEdit};

/// What the keyboard asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEdit {
    /// Type this character (or a space).
    Type(String),
    /// Erase the character before the cursor.
    Erase,
}

impl KeyEdit {
    /// The key text a window takes for this edit.
    #[must_use]
    pub fn text(&self) -> SharedString {
        match self {
            Self::Type(text) => SharedString::from(text.as_str()),
            Self::Erase => Key::Backspace.into(),
        }
    }

    /// The press and the release the window gets.
    #[must_use]
    pub fn events(&self) -> [WindowEvent; 2] {
        let text = self.text();
        [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ]
    }
}

/// Binds the `TextEdit` global.
pub fn connect_edit(edit: &TextEdit<'_>) {
    // Nothing logged: `text` is a password.
    edit.on_passphrase_valid(|text| Passphrase::new(&text).is_ok());
    edit.on_query_ready(|text| theo_podcasts::search::query_url(&text).is_ok());
}

/// Relays the keyboard's keys of `pod` to `window`, after the handler that
/// asked returns.
pub fn connect_keys<W: ComponentHandle + 'static>(pod: &Pod<'_>, window: &W) {
    let queue: Rc<RefCell<VecDeque<KeyEdit>>> = Rc::default();
    let timer = Rc::new(Timer::default());
    let push = {
        let (queue, timer, weak) = (queue, timer.clone(), window.as_weak());
        move |edit: KeyEdit| {
            queue.borrow_mut().push_back(edit);
            let (queue, weak) = (queue.clone(), weak.clone());
            // Once the handler is out: a zero delay.
            timer.start(slint::TimerMode::SingleShot, Duration::ZERO, move || {
                let Some(window) = weak.upgrade() else {
                    return;
                };
                loop {
                    let Some(edit) = queue.borrow_mut().pop_front() else {
                        break;
                    };
                    for event in edit.events() {
                        window.window().dispatch_event(event);
                    }
                }
            });
        }
    };
    let on_key = push.clone();
    pod.on_keyboard_key(move |key| on_key(KeyEdit::Type(key.to_string())));
    pod.on_keyboard_erase(move || push(KeyEdit::Erase));
}
