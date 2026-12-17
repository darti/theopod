//! The on-screen keyboard (t-341) on the gallery's Clavier page, edited
//! through `bind_keyboard` like the firmware will (ADR-0049).

use std::cell::Cell;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use speculoos::prelude::*;

use super::find::{centre, element, tap_at};
use super::{LANDSCAPE, PORTRAIT, install_backend};
use crate::keys::KEYBOARD_PAGE;
use crate::{GalleryWindow, bind_keyboard};

#[path = "ui_keyboard_touch_tests.rs"]
mod touch;

/// The letter sheets (t-380): a–m, n–z.
const HALVES: [&str; 2] = ["abcdefghijklm", "nopqrstuvwxyz"];
/// The symbol sheets 2 to 4, in key order.
const SYMBOL_PAGES: [&[&str]; 3] = [
    &[
        "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", ".", ",", "-", "_", "@", "!", "?",
    ],
    &[
        "'", "#", "&", "*", "+", "/", ":", ";", "=", "$", "%", "(", ")", "~", "^", "\\", "|",
    ],
    &[
        "[", "]", "{", "}", "<", ">", "\"", "`", "é", "è", "ê", "à", "ç", "ù", "ô", "î",
    ],
];

/// The gallery on its Clavier page, its text edited by `bind_keyboard`.
/// The sheet is tracked here (the build has no accessible labels to read,
/// ADR-0039): taps on `half` and `page` go through `half` and `page`.
struct Gallery {
    window: GalleryWindow,
    sheet: Cell<usize>,
    last_half: Cell<usize>,
}

impl Gallery {
    fn new(size: PhysicalSize) -> Self {
        install_backend();
        let window = GalleryWindow::new().expect("create the gallery");
        window.window().set_size(size);
        bind_keyboard::connect(&window);
        window.set_page(KEYBOARD_PAGE);
        window.show().expect("show the gallery");
        Self {
            window,
            sheet: Cell::new(0),
            last_half: Cell::new(0),
        }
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

    /// Taps the character key `nth` of the current sheet.
    fn key(&self, nth: usize) {
        self.tap("key", nth);
    }

    /// The half key: the other letters, or the next symbol sheet.
    fn half(&self) {
        self.tap("half", 0);
        let sheet = self.sheet.get();
        if sheet <= 1 {
            self.sheet.set(1 - sheet);
            self.last_half.set(1 - sheet);
        } else {
            self.sheet.set(2 + (sheet - 1) % 3);
        }
    }

    /// The page key: `123` from the letters, `abc` back to the last half.
    fn page(&self) {
        self.tap("page", 0);
        let next = if self.sheet.get() <= 1 {
            2
        } else {
            self.last_half.get()
        };
        self.sheet.set(next);
    }

    /// Leaves the Clavier page and comes back: the keyboard is reset.
    fn reenter(&self) {
        self.window.invoke_next_page();
        while self.window.get_page() != KEYBOARD_PAGE {
            self.window.invoke_next_page();
        }
        self.sheet.set(0);
        self.last_half.set(0);
    }

    /// Goes to `sheet` with the half and page keys.
    fn go(&self, sheet: usize) {
        if self.sheet.get() == sheet {
            return;
        }
        let letters = |s: usize| s <= 1;
        match (letters(self.sheet.get()), letters(sheet)) {
            (true, true) => self.half(),
            (true, false) | (false, true) => self.page(),
            (false, false) => {}
        }
        while self.sheet.get() != sheet {
            self.half();
        }
    }

    /// Taps the lowercase letter `letter`, from any sheet.
    fn letter(&self, letter: char) {
        let half = usize::from(letter >= 'n');
        let nth = HALVES[half].find(letter).expect("a lowercase letter");
        self.go(half);
        self.key(nth);
    }

    /// Types `c`, from any sheet: capitals with ⇧, symbols on their sheet.
    fn type_char(&self, c: char) {
        if c == ' ' {
            if !matches!(self.sheet.get(), 0 | 1 | 4) {
                self.go(0);
            }
            self.tap("space", 0);
        } else if c.is_ascii_uppercase() {
            self.letter(c.to_ascii_lowercase());
            // Typed lowercase: replace it by the capital.
            self.tap("backspace", 0);
            self.tap("shift", 0);
            self.letter(c.to_ascii_lowercase());
        } else if c.is_ascii_lowercase() {
            self.letter(c);
        } else {
            let key = c.to_string();
            let (page, nth) = SYMBOL_PAGES
                .iter()
                .enumerate()
                .find_map(|(p, keys)| keys.iter().position(|k| *k == key).map(|n| (p, n)))
                .unwrap_or_else(|| panic!("no key for {c:?}"));
            self.go(2 + page);
            self.key(nth);
        }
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

/// The controls of `sheet`, beside its character keys.
fn controls(sheet: usize) -> &'static [&'static str] {
    match sheet {
        0 | 1 => &["shift", "half", "page", "space", "ok", "backspace", "eye"],
        4 => &["half", "page", "space", "ok", "backspace", "eye"],
        _ => &["half", "page", "ok", "backspace", "eye"],
    }
}

/// The character keys of `sheet`.
fn sheet_keys(sheet: usize) -> Vec<String> {
    match sheet {
        0 | 1 => HALVES[sheet].chars().map(String::from).collect(),
        _ => SYMBOL_PAGES[sheet - 2]
            .iter()
            .map(|k| (*k).to_owned())
            .collect(),
    }
}

/// Every key of the current sheet and its controls: at least 48x48, in the
/// window, apart.
fn keys_fit(gallery: &Gallery, size: PhysicalSize) {
    let sheet = gallery.sheet.get();
    let count = sheet_keys(sheet).len();
    assert_that!(gallery.count("key")).is_equal_to(count);
    let mut rects: Vec<_> = (0..count).map(|i| gallery.rect("key", i)).collect();
    for id in controls(sheet) {
        assert_that!(gallery.count(id)).named(id).is_equal_to(1);
        rects.push(gallery.rect(id, 0));
    }
    if sheet >= 2 {
        assert_that!(gallery.count("shift")).is_equal_to(0);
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
    for sheet in 0..5 {
        gallery.go(sheet);
        keys_fit(&gallery, size);
    }
    gallery.go(0);
    gallery.tap("shift", 0);
    keys_fit(&gallery, size);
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
    let mut expected = String::new();
    for sheet in 0..5 {
        gallery.go(sheet);
        let keys = sheet_keys(sheet);
        for i in 0..keys.len() {
            gallery.key(i);
        }
        expected.push_str(&keys.concat());
    }
    assert_that!(gallery.text()).is_equal_to(expected);
}

// Regression (t-341): `~ ^ \ | [ ] { } < > "` and the backtick had no key,
// so a Wi-Fi password using one could not be typed.
#[test]
fn keyboard_types_every_printable_ascii_character() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_max(128);
    let expected: String = (' '..='~').chain("éèêàçùôî".chars()).collect();
    for c in expected.chars() {
        gallery.type_char(c);
    }
    assert_that!(gallery.text()).is_equal_to(expected);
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
    gallery.page();
    gallery.page();
    gallery.letter('a');
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_backspace_removes_an_accent_whole() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_char('é');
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

/// Left on the third symbol sheet, from n–z with ⇧ locked, the page comes
/// back on lowercase a–m.
#[test]
fn keyboard_reset_on_entry_returns_to_lowercase_letters() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.half();
    gallery.tap("shift", 0);
    gallery.tap("shift", 0);
    gallery.page();
    gallery.half();
    gallery.reenter();
    gallery.key(0);
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_reset_returns_to_the_first_half() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.half();
    gallery.page();
    gallery.reenter();
    gallery.page();
    gallery.page();
    gallery.key(0);
    assert_that!(gallery.text()).is_equal_to("a".to_string());
}

#[test]
fn keyboard_half_key_types_the_other_half() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.half();
    gallery.key(0);
    gallery.half();
    gallery.key(0);
    assert_that!(gallery.text()).is_equal_to("na".to_string());
}

#[test]
fn keyboard_shift_survives_a_half_change_then_lifts() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.half();
    gallery.letter('n');
    gallery.letter('o');
    assert_that!(gallery.text()).is_equal_to("No".to_string());
}

#[test]
fn keyboard_locked_shift_survives_halves_and_symbols() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("shift", 0);
    gallery.tap("shift", 0);
    gallery.letter('n');
    gallery.type_char('1');
    gallery.letter('o');
    gallery.letter('a');
    assert_that!(gallery.text()).is_equal_to("N1OA".to_string());
}

#[test]
fn keyboard_symbol_half_cycles_three_sheets() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.page();
    gallery.key(0);
    for _ in 0..3 {
        gallery.half();
        gallery.key(0);
    }
    assert_that!(gallery.text()).is_equal_to("1'[1".to_string());
}

#[test]
fn keyboard_abc_returns_to_the_last_half() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.page();
    gallery.page();
    gallery.key(0);
    gallery.half();
    gallery.page();
    gallery.half();
    gallery.page();
    gallery.key(0);
    assert_that!(gallery.text()).is_equal_to("an".to_string());
}

#[test]
fn keyboard_third_symbol_sheet_has_a_space() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.go(4);
    gallery.key(0);
    gallery.tap("space", 0);
    gallery.key(1);
    assert_that!(gallery.text()).is_equal_to("[ ]".to_string());
}

/// Rows and columns of the character keys: cell `i` of a 5 × 4 grid.
fn grid_is_five_by_four(size: PhysicalSize) -> Gallery {
    let gallery = Gallery::new(size);
    let top = |i: usize| gallery.rect("key", i).1;
    let left = |i: usize| gallery.rect("key", i).0;
    for i in 1..5 {
        assert_that!(top(i)).is_equal_to(top(0));
    }
    assert_that!(top(5)).is_greater_than(top(0));
    assert_that!(left(5)).is_equal_to(left(0));
    assert_that!(top(10)).is_greater_than(top(5));
    assert_that!(top(10)).is_equal_to(top(12));
    // The bottom row: page (cell 15) under key 10, OK (cell 19) beside it.
    assert_that!(gallery.rect("page", 0).1).is_greater_than(top(10));
    assert_that!(gallery.rect("page", 0).0).is_equal_to(left(0));
    assert_that!(gallery.rect("ok", 0).1).is_equal_to(gallery.rect("page", 0).1);
    assert_that!(gallery.rect("key", 0).1).is_greater_than(gallery.rect("backspace", 0).3);
    gallery
}

#[test]
fn keyboard_portrait_grid_has_five_columns_and_four_rows() {
    let gallery = grid_is_five_by_four(PORTRAIT);
    let key = gallery.rect("key", 0);
    assert_that!(key.2 - key.0).is_greater_than_or_equal_to(64.0);
    assert_that!((key.3 - key.1 - 64.0).abs()).is_less_than(0.5);
}

#[test]
fn keyboard_landscape_grid_has_five_columns_and_four_rows() {
    let gallery = grid_is_five_by_four(LANDSCAPE);
    let key = gallery.rect("key", 0);
    assert_that!(key.2 - key.0).is_greater_than_or_equal_to(64.0);
    assert_that!(key.3 - key.1).is_greater_than_or_equal_to(48.0);
}
