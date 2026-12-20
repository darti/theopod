//! The two-level on-screen keyboard (t-390, ADR-0056) on the gallery's
//! Clavier page, its keys relayed as window key events by `bind_keyboard`
//! like the firmware does.

use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use speculoos::prelude::*;

use super::find::{centre, element, tap_at};
use super::{LANDSCAPE, PORTRAIT, install_backend};
use crate::keys::KEYBOARD_PAGE;
use crate::{GalleryWindow, Pod, bind_keyboard};

#[path = "ui_keyboard_touch_tests.rs"]
mod touch;

/// The nine groups of level 1, as the keyboard lays them out; the ninth is
/// the space bar.
const GROUPS: [&str; 9] = [
    "abcdefghi",
    "jklmnopqr",
    "stuvwxyz",
    "1234567890",
    "@#&_-+=*",
    ".,;:!?'",
    "()[]{}<>/",
    "$%^~|`\"\\",
    " ",
];

/// The gallery on its Clavier page, fed by `bind_keyboard`.
struct Gallery {
    window: GalleryWindow,
}

impl Gallery {
    fn new(size: PhysicalSize) -> Self {
        install_backend();
        let window = GalleryWindow::new().expect("create the gallery");
        window.window().set_size(size);
        bind_keyboard::connect_keys(&window.global::<Pod>(), &window);
        window.set_page(KEYBOARD_PAGE);
        window.show().expect("show the gallery");
        Self { window }
    }

    fn element(&self, id: &str, nth: usize) -> ElementHandle {
        // The field and its eye live in `TextField` (t-407).
        let owner = if matches!(id, "input" | "eye") {
            "TextField"
        } else {
            "Keyboard"
        };
        element(&self.window, &format!("{owner}::{id}"), nth)
    }

    fn rect(&self, id: &str, nth: usize) -> (f32, f32, f32, f32) {
        rect(&self.element(id, nth))
    }

    /// Advances the mock clock by `ms` in 10 ms steps.
    fn wait(&self, ms: u64) {
        for _ in 0..ms / 10 {
            mock_elapsed_time(Duration::from_millis(10));
        }
    }

    /// A tap on the centre of the element, then a pause past the debounce.
    fn tap(&self, id: &str, nth: usize) {
        let (x, y) = centre(&self.element(id, nth));
        self.tap_xy(x, y);
    }

    fn tap_xy(&self, x: f32, y: f32) {
        tap_at(self.window.window(), x, y);
        self.wait(30);
    }

    /// Types `c` from level 1: its group, then its key; capitals with ⇧.
    fn type_char(&self, c: char) {
        if c == ' ' {
            self.tap("cell", 8);
            return;
        }
        let lower = c.to_ascii_lowercase();
        let (group, nth) = GROUPS
            .iter()
            .enumerate()
            .find_map(|(g, keys)| keys.chars().position(|k| k == lower).map(|n| (g, n)))
            .unwrap_or_else(|| panic!("no key for {c:?}"));
        if c.is_ascii_uppercase() {
            self.tap("first", 0);
        }
        self.tap("cell", group);
        if group == 3 && nth == 9 {
            self.tap("second", 0);
        } else {
            self.tap("cell", nth);
        }
    }

    fn type_str(&self, text: &str) {
        text.chars().for_each(|c| self.type_char(c));
    }

    fn text(&self) -> String {
        self.window.get_keyboard_text().to_string()
    }
}

/// Left, top, right, bottom of `element`.
fn rect(element: &ElementHandle) -> (f32, f32, f32, f32) {
    let at = element.absolute_position();
    let size = element.size();
    (at.x, at.y, at.x + size.width, at.y + size.height)
}

#[test]
fn keyboard_types_a_20_character_mixed_password() {
    let gallery = Gallery::new(PORTRAIT);
    let password = "Ab3-x9.Zk_q+M7e!Tp2$";
    assert_that!(password.chars().count()).is_equal_to(20);
    gallery.type_str(password);
    assert_that!(gallery.text()).is_equal_to(password.to_owned());
}

#[test]
fn keyboard_types_a_space_and_every_group() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_max(100);
    let all: String = GROUPS[..8].concat();
    gallery.type_str(&all);
    gallery.type_char(' ');
    assert_that!(gallery.text()).is_equal_to(format!("{all} "));
}

/// At least 110 px wide and `min_height` high. The gallery's header leaves
/// the landscape keyboard less room than the device's Wi-Fi screen, which
/// `wifi_landscape_refused_password_says_so_in_the_header` holds to 55.
fn keys_are_big_enough(size: PhysicalSize, min_height: f32) {
    let gallery = Gallery::new(size);
    let mut keys: Vec<_> = (0..9).map(|i| gallery.rect("cell", i)).collect();
    keys.extend(["first", "second", "ok"].map(|id| gallery.rect(id, 0)));
    for (i, r) in keys.iter().enumerate() {
        assert_that!(r.2 - r.0)
            .named(&format!("key {i} width"))
            .is_greater_than_or_equal_to(110.0);
        assert_that!(r.3 - r.1)
            .named(&format!("key {i} height"))
            .is_greater_than_or_equal_to(min_height);
    }
}

#[test]
fn keyboard_keys_are_big_enough_portrait() {
    keys_are_big_enough(PORTRAIT, 55.0);
}

#[test]
fn keyboard_keys_are_big_enough_landscape() {
    keys_are_big_enough(LANDSCAPE, 48.0);
}

// Regression (t-390): the cursor could not be moved in the field; a tap in
// it now places the cursor, and the next key inserts there.
#[test]
fn keyboard_cursor_moves_in_the_field() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_str("abcd");
    let input = gallery.rect("input", 0);
    gallery.tap_xy(input.0 + 1.0, (input.1 + input.3) / 2.0);
    gallery.type_char('x');
    assert_that!(gallery.text()).is_equal_to("xabcd".to_owned());
    gallery.tap("second", 0);
    assert_that!(gallery.text()).is_equal_to("abcd".to_owned());
}

#[test]
fn keyboard_shift_capitalises_one_letter() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("first", 0);
    gallery.type_char('a');
    gallery.type_char('b');
    assert_that!(gallery.text()).is_equal_to("Ab".to_owned());
}

#[test]
fn keyboard_shift_double_tap_locks_and_a_tap_lifts() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("first", 0);
    gallery.tap("first", 0); // within 400 ms (30 ms each): locked
    gallery.type_char('a');
    gallery.type_char('b');
    gallery.tap("first", 0); // lifts
    gallery.type_char('c');
    // `type_char` lowercase taps: the lock shows capitals.
    assert_that!(gallery.text()).is_equal_to("ABc".to_owned());
}

#[test]
fn keyboard_shift_slow_second_tap_lifts() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("first", 0);
    gallery.wait(500);
    gallery.tap("first", 0);
    gallery.type_char('a');
    assert_that!(gallery.text()).is_equal_to("a".to_owned());
}

#[test]
fn keyboard_ignores_a_press_right_after_a_release() {
    let gallery = Gallery::new(PORTRAIT);
    let (x, y) = centre(&gallery.element("cell", 0));
    tap_at(gallery.window.window(), x, y); // enters the group
    tap_at(gallery.window.window(), x, y); // within 25 ms: bounce
    gallery.wait(30);
    assert_that!(gallery.text()).is_equal_to(String::new());
    gallery.tap("cell", 0);
    assert_that!(gallery.text()).is_equal_to("a".to_owned());
}

#[test]
fn keyboard_backspace_erases_and_a_hold_clears() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_str("abc");
    gallery.tap("second", 0);
    assert_that!(gallery.text()).is_equal_to("ab".to_owned());

    let (x, y) = centre(&gallery.element("second", 0));
    let position = LogicalPosition::new(x, y);
    let window = gallery.window.window();
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    gallery.wait(600);
    assert_that!(gallery.text()).is_equal_to(String::new());
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    gallery.wait(30);
    // The release did not erase on top of the clear: type to prove the
    // field is usable and empty.
    gallery.type_char('z');
    assert_that!(gallery.text()).is_equal_to("z".to_owned());
}

#[test]
fn keyboard_empty_cell_of_level_two_goes_back() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("cell", 2); // s-z: eight keys, the ninth is empty
    gallery.tap("cell", 8);
    assert_that!(gallery.text()).is_equal_to(String::new());
    gallery.tap("cell", 2); // group again, not the key `u`
    gallery.tap("cell", 0);
    assert_that!(gallery.text()).is_equal_to("s".to_owned());
}

#[test]
fn keyboard_digit_group_has_the_zero_on_the_backspace_cell() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_char('0');
    assert_that!(gallery.text()).is_equal_to("0".to_owned());
}

#[test]
fn keyboard_clears_the_field_after_a_minute_idle() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_str("ab");
    mock_elapsed_time(Duration::from_secs(61));
    assert_that!(gallery.text()).is_equal_to(String::new());
}

#[test]
fn keyboard_max_length_stops_typing() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_keyboard_max(3);
    gallery.type_str("abcde");
    assert_that!(gallery.text()).is_equal_to("abc".to_owned());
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
fn keyboard_ok_key_accepts() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.tap("ok", 0);
    assert_that!(gallery.window.get_accepted_count()).is_equal_to(1);
}

// Regression (t-390): the brief asks for dots; the field opened in clear.
#[test]
fn keyboard_password_starts_masked_and_the_eye_shows_it() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_str("ab");
    assert_that!(gallery.window.get_keyboard_masked()).is_true();
    gallery.tap("eye", 0);
    assert_that!(gallery.window.get_keyboard_masked()).is_false();
    gallery.tap("eye", 0);
    assert_that!(gallery.window.get_keyboard_masked()).is_true();
}

#[test]
fn keyboard_eye_is_there_for_a_password() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.type_str("ab");
    gallery.tap("eye", 0);
    gallery.tap("eye", 0);
    assert_that!(gallery.text()).is_equal_to("ab".to_owned());
}

// Entering the page by the header button resets the keyboard and gives the
// field the focus, whatever page had it before.
#[test]
fn keyboard_entering_the_page_focuses_the_field() {
    let gallery = Gallery::new(PORTRAIT);
    gallery.window.set_page(KEYBOARD_PAGE - 1);
    gallery.window.invoke_next_page();
    assert_that!(gallery.window.get_page()).is_equal_to(KEYBOARD_PAGE);
    gallery.type_char('a');
    assert_that!(gallery.text()).is_equal_to("a".to_owned());
}
