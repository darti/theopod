//! Edits the gallery keyboard's text (t-341) with `theo_text`, as the
//! firmware will edit its fields (ADR-0049): the keyboard reports keys, the
//! owner keeps the text and its maximum length.

use slint::ComponentHandle;

use crate::GalleryWindow;

/// Applies the gallery keyboard's typed and erased keys to `keyboard-text`.
pub fn connect(gallery: &GalleryWindow) {
    let weak = gallery.as_weak();
    gallery.on_keyboard_typed(move |key| {
        let Some(gallery) = weak.upgrade() else {
            return;
        };
        let text = gallery.get_keyboard_text();
        let max = theo_text::max_chars(gallery.get_keyboard_max());
        // A growable `String`: no byte capacity.
        if theo_text::accepts(&text, &key, max, usize::MAX) {
            let mut edited = text.to_string();
            edited.push_str(&key);
            gallery.set_keyboard_text(edited.into());
        }
    });
    let weak = gallery.as_weak();
    gallery.on_keyboard_erased(move || {
        let Some(gallery) = weak.upgrade() else {
            return;
        };
        let mut text = gallery.get_keyboard_text().to_string();
        text.truncate(theo_text::erase_point(&text));
        gallery.set_keyboard_text(text.into());
    });
}
