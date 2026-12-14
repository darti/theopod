//! The on-screen keyboard (t-341) on the gallery's Clavier page, edited
//! through `bind_keyboard` like the firmware will (ADR-0049).

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use speculoos::prelude::*;

use super::find::{centre, element, tap_at};
use super::{LANDSCAPE, PORTRAIT, install_backend};
use crate::keys::KEYBOARD_PAGE;
use crate::{GalleryWindow, bind_keyboard};

const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGITS: [&str; 26] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", ".", ",", "-", "_", "@", "!", "?", "'", "#",
    "&", "*", "+", "/", ":", ";", "=",
];
const SYMBOLS: [&str; 24] = [
    "$", "%", "(", ")", "~", "^", "\\", "|", "[", "]", "{", "}", "<", ">", "\"", "`", "é", "è",
    "ê", "à", "ç", "ù", "ô", "î",
];

/// The gallery on its Clavier page, its text edited by `bind_keyboard`.
struct Gallery {
    window: GalleryWindow,
}

impl Gallery {
    fn new(size: PhysicalSize) -> Self {
        install_backend();
        let window = GalleryWindow::new().expect("create the gallery");
        window.window().set_size(size);
        bind_keyboard::connect(&window);
        window.set_page(KEYBOARD_PAGE);
        window.show().expect("show the gallery");
        Self { window }
    }

    fn element(&self, id: &str, nth: usize) -> ElementHandle {
        element(&self.window, &format!("Keyboard::{id}"), nth)
    }

    fn count(&self, id: &str) -> usize {
        ElementHandle::find_by_element_id(&self.window, &format!("Keyboard::{id}")).count()
    }

    fn tap(&self, id: &str, nth: usize) {
        let (x, y) = centre(&self.element(id, nth));
        tap_at(self.window.window(), x, y);
    }

    /// Taps the character key `nth` of the current page.
    fn key(&self, nth: usize) {
        self.tap("key", nth);
    }

    /// Taps the letter `letter` (letters page).
    fn letter(&self, letter: char) {
        let nth = LETTERS.find(letter).expect("a letter");
        self.key(nth);
    }

    fn text(&self) -> String {
        self.window.get_keyboard_text().to_string()
    }

    /// Advances the mock clock by `ms` in 10 ms steps.
    fn hold(&self, ms: u64) {
        for _ in 0..ms / 10 {
            mock_elapsed_time(Duration::from_millis(10));
        }
    }

    fn rect(&self, id: &str, nth: usize) -> (f32, f32, f32, f32) {
        rect(&self.element(id, nth))
    }
}

/// Left, top, right, bottom of `element`.
fn rect(element: &ElementHandle) -> (f32, f32, f32, f32) {
    let at = element.absolute_position();
    let size = element.size();
    (at.x, at.y, at.x + size.width, at.y + size.height)
}

fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Every key of the current page and the controls: at least 48x48, in the
/// window, apart.
fn keys_fit(gallery: &Gallery, size: PhysicalSize, count: usize) {
    assert_that!(gallery.count("key")).is_equal_to(count);
    let mut rects: Vec<_> = (0..count).map(|i| gallery.rect("key", i)).collect();
    for id in ["shift", "page", "space", "ok", "backspace", "eye"] {
        rects.push(gallery.rect(id, 0));
    }
    let (width, height) = (size.width as f32, size.height as f32);
    for (i, r) in rects.iter().enumerate() {
        assert_that!(r.2 - r.0).is_greater_than_or_equal_to(48.0);
        assert_that!(r.3 - r.1).is_greater_than_or_equal_to(48.0);
        assert_that!(r.0 >= 0.0 && r.1 >= 0.0 && r.2 <= width && r.3 <= height).is_true();
        for other in &rects[i + 1..] {
            assert_that!(overlap(*r, *other)).is_false();
        }
    }
}

fn keys_are_at_least_48_px(size: PhysicalSize) {
    let gallery = Gallery::new(size);
    keys_fit(&gallery, size, 26);
    gallery.tap("shift", 0);
    keys_fit(&gallery, size, 26);
    gallery.tap("page", 0);
    keys_fit(&gallery, size, DIGITS.len());
    gallery.tap("shift", 0);
    keys_fit(&gallery, size, SYMBOLS.len());
}

#[test]
fn keyboard_keys_are_at_least_48_px_portrait() {
    keys_are_at_least_48_px(PORTRAIT);
}

#[test]
fn keyboard_keys_are_at_least_48_px_landscape() {
    keys_are_at_least_48_px(LANDSCAPE);
}

fn key_order(size: PhysicalSize) {
    let gallery = Gallery::new(size);
    gallery.window.set_keyboard_max(80);
    for i in 0..26 {
        gallery.key(i);
    }
    gallery.tap("page", 0);
    for i in 0..DIGITS.len() {
        gallery.key(i);
    }
    gallery.tap("shift", 0);
    for i in 0..SYMBOLS.len() {
        gallery.key(i);
    }
    let expected = format!("{LETTERS}{}{}", DIGITS.concat(), SYMBOLS.concat());
    assert_that!(gallery.text()).is_equal_to(expected);
}

// Regression (t-341): `~ ^ \ | [ ] { } < > "` and the backtick had no key,
// so a Wi-Fi password using one could not be typed.
#[test]
fn keyboard_types_every_printable_ascii_character() {
    let keys: String = format!(
        "{LETTERS}{}{} {}{}",
        LETTERS.to_uppercase(),
        DIGITS.concat(),
        DIGITS.concat(),
        SYMBOLS.concat()
    );
    let missing: String = (' '..='~').filter(|c| !keys.contains(*c)).collect();
    assert_that!(missing).is_equal_to(String::new());
}

#[test]
fn keyboard_key_order_portrait() {
    key_order(PORTRAIT);
}

#[test]
fn keyboard_key_order_landscape() {
    key_order(LANDSCAPE);
}

#[test]
fn keyboard_typing_fills_the_field() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.letter('h');
    gallery.letter('i');
    assert_that!(gallery.text()).is_equal_to("hi".to_string());
}

#[test]
fn keyboard_shift_capitalises_one_letter() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.letter('a');
    gallery.letter('b');
    assert_that!(gallery.text()).is_equal_to("Ab".to_string());
}

#[test]
fn keyboard_triple_shift_unlocks() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.tap("shift", 0);
    gallery.letter('a');
    gallery.letter('b');
    gallery.tap("shift", 0);
    gallery.letter('c');
    assert_that!(gallery.text()).is_equal_to("ABc".to_string());
}

#[test]
fn keyboard_shift_drops_on_page_change() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.tap("page", 0);
    gallery.tap("page", 0);
    gallery.letter('a');
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_backspace_removes_an_accent_whole() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("page", 0);
    gallery.tap("shift", 0);
    gallery.key(SYMBOLS.iter().position(|k| *k == "é").expect("é"));
    assert_that!(gallery.text()).is_equal_to("é".to_string());
    gallery.tap("backspace", 0);
    assert_that!(gallery.text()).is_equal_to(String::new());
}

#[test]
fn keyboard_backspace_on_empty_keeps_empty() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("backspace", 0);
    assert_that!(gallery.text()).is_equal_to(String::new());
}

#[test]
fn keyboard_held_backspace_repeats() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_text("abcdef".into());
    let (x, y) = centre(&gallery.element("backspace", 0));
    let position = LogicalPosition::new(x, y);
    let window = gallery.window.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    // 4 repeats in 1 s (one every 250 ms), none more on release.
    gallery.hold(1000);
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    assert_that!(gallery.text()).is_equal_to("ab".to_string());
}

#[test]
fn keyboard_max_length_stops_typing() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_max(2);
    for letter in ['a', 'b', 'c'] {
        gallery.letter(letter);
    }
    assert_that!(gallery.text()).is_equal_to("ab".to_string());
    gallery.tap("backspace", 0);
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_space_types_a_space() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.letter('a');
    gallery.tap("space", 0);
    gallery.letter('b');
    assert_that!(gallery.text()).is_equal_to("a b".to_string());
}

#[test]
fn keyboard_placeholder_shows_when_empty() {
    let gallery = Gallery::new(PORTRAIT);
    assert_that!(gallery.count("placeholder")).is_equal_to(1);
    gallery.letter('a');
    assert_that!(gallery.count("placeholder")).is_equal_to(0);
}

#[test]
fn keyboard_long_text_shows_its_end() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_max(64);
    for _ in 0..40 {
        gallery.letter('m');
    }
    let shown = gallery.rect("shown", 0);
    let viewport = gallery.rect("viewport", 0);
    assert_that!(shown.2).is_less_than_or_equal_to(viewport.2 + 0.5);
    assert_that!(shown.2).is_greater_than_or_equal_to(viewport.2 - 0.5);
    assert_that!(shown.0).is_less_than(viewport.0);
}

#[test]
fn keyboard_eye_masks_and_unmasks() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.letter('a');
    gallery.letter('b');
    let shown_width = |g: &Gallery| g.element("shown", 0).size().width;
    assert_that!(shown_width(&gallery)).is_greater_than(0.0);
    assert_that!(gallery.count("dot")).is_equal_to(0);
    gallery.tap("eye", 0);
    // Hidden, the text is in no Text: the field's is empty, only dots show.
    assert_that!(shown_width(&gallery)).is_equal_to(0.0);
    assert_that!(gallery.count("dot")).is_equal_to(2);
    gallery.tap("eye", 0);
    assert_that!(shown_width(&gallery)).is_greater_than(0.0);
    assert_that!(gallery.count("dot")).is_equal_to(0);
}

#[test]
fn keyboard_reset_on_entry_unmasks() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.letter('a');
    gallery.tap("eye", 0);
    assert_that!(gallery.count("dot")).is_equal_to(1);
    gallery.window.set_page(0);
    gallery.window.invoke_next_page();
    gallery.window.invoke_next_page();
    gallery.window.invoke_next_page();
    assert_that!(gallery.window.get_page()).is_equal_to(KEYBOARD_PAGE);
    assert_that!(gallery.count("dot")).is_equal_to(0);
}

#[test]
fn keyboard_key_types_on_release() {
    let gallery = Gallery::new(PORTRAIT);
    let (x, y) = centre(&gallery.element("key", 0));
    let position = LogicalPosition::new(x, y);
    let window = gallery.window.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    assert_that!(gallery.text()).is_equal_to(String::new());
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_boot_accepts_and_pwr_cancels() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.invoke_boot();
    assert_that!(gallery.window.get_accepted_count()).is_equal_to(1);
    gallery.window.invoke_pwr();
    assert_that!(gallery.window.get_cancelled_count()).is_equal_to(1);
}

#[test]
fn keyboard_page_is_the_one_the_simulator_routes() {
    let gallery = Gallery::new(PORTRAIT);
    assert_that!(gallery.window.get_keyboard_page()).is_equal_to(KEYBOARD_PAGE);
}

#[test]
fn keyboard_ok_key_accepts() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("ok", 0);
    assert_that!(gallery.window.get_accepted_count()).is_equal_to(1);
    assert_that!(gallery.window.get_cancelled_count()).is_equal_to(0);
}

/// Left on `#+=` with ⇧ locked, the page comes back on lowercase letters.
#[test]
fn keyboard_reset_on_entry_returns_to_lowercase_letters() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.tap("shift", 0);
    gallery.tap("page", 0);
    gallery.tap("shift", 0);
    gallery.window.invoke_next_page();
    while gallery.window.get_page() != KEYBOARD_PAGE {
        gallery.window.invoke_next_page();
    }
    gallery.letter('a');
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}
