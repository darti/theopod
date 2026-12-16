//! Edits keyboard text with `theo_text`, as the firmware does (ADR-0049).
//!
//! The keyboard reports keys; its owner keeps the text and its maximum
//! length: the gallery's Clavier page (t-341) through its own callbacks,
//! the Wi-Fi screen (t-342) through the `TextEdit` global.

use slint::{ComponentHandle, SharedString};
use theo_wifi::Passphrase;

use crate::{GalleryWindow, TextEdit};

/// `text` with `key` appended, or unchanged past either maximum.
#[must_use]
pub fn append(text: &str, key: &str, max_chars: usize, max_bytes: usize) -> String {
    let mut edited = text.to_owned();
    edited.push_str(theo_text::fitting_key(text, key, max_chars, max_bytes));
    edited
}

/// `text` without its last character.
#[must_use]
pub fn erase(text: &str) -> String {
    theo_text::erased(text).to_owned()
}

/// Binds the `TextEdit` global of a window.
pub fn connect_edit(edit: &TextEdit<'_>) {
    // `max_chars` reads any Slint `int` maximum, a negative one as zero.
    edit.on_append(|text, key, max_chars, max_bytes| {
        let (chars, bytes) = (
            theo_text::max_chars(max_chars),
            theo_text::max_chars(max_bytes),
        );
        SharedString::from(append(&text, &key, chars, bytes))
    });
    edit.on_erase(|text| SharedString::from(erase(&text)));
    // Nothing logged: `text` is a password.
    edit.on_passphrase_valid(|text| Passphrase::new(&text).is_ok());
}

/// Applies the gallery keyboard's typed and erased keys to `keyboard-text`.
pub fn connect(gallery: &GalleryWindow) {
    connect_edit(&gallery.global::<TextEdit>());
    let weak = gallery.as_weak();
    gallery.on_keyboard_typed(move |key| {
        let Some(gallery) = weak.upgrade() else {
            return;
        };
        let text = gallery.get_keyboard_text();
        let max = theo_text::max_chars(gallery.get_keyboard_max());
        // A growable `String`: no byte capacity.
        gallery.set_keyboard_text(append(&text, &key, max, usize::MAX).into());
    });
    let weak = gallery.as_weak();
    gallery.on_keyboard_erased(move || {
        let Some(gallery) = weak.upgrade() else {
            return;
        };
        let text = gallery.get_keyboard_text();
        gallery.set_keyboard_text(erase(&text).into());
    });
}
