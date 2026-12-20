//! Handwriting (t-408, ADR-0057) on the gallery's Écriture page: its box,
//! controls and candidates drive an `InkSession` through `bind_ink`, with a
//! fixed classifier (always `a`, then `o`, then `d`) and a controlled clock.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize, SharedString, Timer};
use speculoos::prelude::*;
use theo_ink::{CLASS_COUNT, Class, Raster, Scores};

use super::find::{centre, element, tap_at};
use super::{LANDSCAPE, PORTRAIT, install_backend};
use crate::keys::{ButtonTarget, HANDWRITING_PAGE, KEYBOARD_PAGE, button_target};
use crate::{GalleryWindow, Pod, bind_ink};
use slint::platform::{PointerEventButton, WindowEvent};

/// `a` first, `o` second, `d` third, whatever the ink.
fn fixed(_: &Raster) -> Scores {
    let mut scores = [0.0; CLASS_COUNT];
    for (name, score) in [("a", 3.0), ("o", 2.0), ("d", 1.0)] {
        let class = Class::ALL.iter().find(|c| c.name() == name).expect("class");
        scores[class.index()] = score;
    }
    scores
}

/// The gallery on its Écriture page, fed by `bind_ink`.
struct Bench {
    window: GalleryWindow,
    clock: Rc<Cell<u64>>,
    _poll: Timer,
}

impl Bench {
    fn new(size: PhysicalSize) -> Self {
        install_backend();
        let window = GalleryWindow::new().expect("create the gallery");
        window.window().set_size(size);
        let clock = Rc::new(Cell::new(0));
        let now = clock.clone();
        let poll = bind_ink::connect(&window, fixed, move || now.get());
        window.show().expect("show the gallery");
        // Entering the page focuses the field, as from the header button.
        window.set_page(HANDWRITING_PAGE - 1);
        window.invoke_next_page();
        let bench = Self {
            window,
            clock,
            _poll: poll,
        };
        bench.wait(30);
        bench
    }

    fn element(&self, id: &str, nth: usize) -> ElementHandle {
        element(&self.window, id, nth)
    }

    fn count(&self, id: &str) -> usize {
        ElementHandle::find_by_element_id(&self.window, id).count()
    }

    /// Advances the mock clock and the session's by `ms`, in 10 ms steps.
    fn wait(&self, ms: u64) {
        for _ in 0..ms / 10 {
            mock_elapsed_time(Duration::from_millis(10));
            self.clock.set(self.clock.get() + 10);
        }
    }

    fn tap(&self, id: &str, nth: usize) {
        let (x, y) = centre(&self.element(id, nth));
        tap_at(self.window.window(), x, y);
        self.wait(30);
    }

    fn pointer(&self, event: WindowEvent) {
        self.window.window().dispatch_event(event);
    }

    /// A diagonal stroke across the box, without the pause after it.
    fn stroke(&self) {
        let touch = self.element("InkBox::touch", 0);
        let (at, size) = (touch.absolute_position(), touch.size());
        let point = |f: f32| LogicalPosition::new(at.x + f * size.width, at.y + f * size.height);
        let button = PointerEventButton::Left;
        self.pointer(WindowEvent::PointerPressed {
            position: point(0.3),
            button,
        });
        for step in 1..=8u8 {
            self.wait(10);
            self.pointer(WindowEvent::PointerMoved {
                position: point(0.3 + 0.05 * f32::from(step)),
            });
        }
        self.pointer(WindowEvent::PointerReleased {
            position: point(0.7),
            button,
        });
    }

    /// A stroke, then the pause that ends the character.
    fn write(&self) {
        self.stroke();
        self.wait(700);
    }

    /// Holds the `nth` `id` for `ms`.
    fn hold(&self, id: &str, nth: usize, ms: u64) {
        let (x, y) = centre(&self.element(id, nth));
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.pointer(WindowEvent::PointerPressed { position, button });
        self.wait(ms);
        self.pointer(WindowEvent::PointerReleased { position, button });
        self.wait(30);
    }

    /// Shows the password (the hidden Clavier page is not searched).
    fn unmask(&self) {
        self.tap("TextField::eye", 0);
    }

    fn text(&self) -> SharedString {
        self.window.get_handwriting_text()
    }

    fn rect(&self, id: &str) -> (f32, f32, f32, f32) {
        let e = self.element(id, 0);
        let (at, size) = (e.absolute_position(), e.size());
        (at.x, at.y, size.width, size.height)
    }
}

#[test]
fn handwriting_stroke_then_pause_types_one_character() {
    let bench = Bench::new(PORTRAIT);
    bench.write();

    assert_that!(bench.text()).is_equal_to(SharedString::from("a"));
}

#[test]
fn handwriting_candidate_tap_replaces_last_character() {
    let bench = Bench::new(PORTRAIT);
    bench.unmask();
    bench.write();
    bench.tap("Handwriting::candidate", 1);

    assert_that!(bench.text()).is_equal_to(SharedString::from("o"));
}

#[test]
fn handwriting_candidates_hidden_while_masked() {
    let bench = Bench::new(PORTRAIT);
    bench.write();
    assert_that!(bench.count("Handwriting::candidate")).is_equal_to(0);

    bench.unmask();
    assert_that!(bench.count("Handwriting::candidate")).is_equal_to(3);
}

#[test]
fn handwriting_shift_capitalises_next_letter() {
    let bench = Bench::new(PORTRAIT);
    bench.tap("Handwriting::shift", 0);
    bench.write();
    bench.write();

    assert_that!(bench.text()).is_equal_to(SharedString::from("Aa"));
}

#[test]
fn handwriting_shift_double_tap_locks() {
    let bench = Bench::new(PORTRAIT);
    bench.tap("Handwriting::shift", 0);
    bench.tap("Handwriting::shift", 0);
    bench.write();
    bench.write();

    assert_that!(bench.window.global::<Pod>().get_ink_shift()).is_equal_to(2);
    assert_that!(bench.text()).is_equal_to(SharedString::from("AA"));
}

#[test]
fn handwriting_erase_hold_clears_field() {
    let bench = Bench::new(PORTRAIT);
    bench.write();
    bench.write();
    bench.hold("Handwriting::erase", 0, 600);

    assert_that!(bench.text()).is_equal_to(SharedString::new());
}

#[test]
fn handwriting_erase_tap_erases_one_character() {
    let bench = Bench::new(PORTRAIT);
    bench.write();
    bench.write();
    bench.tap("Handwriting::erase", 0);

    assert_that!(bench.text()).is_equal_to(SharedString::from("a"));
}

#[test]
fn handwriting_space_types_a_space() {
    let bench = Bench::new(PORTRAIT);
    bench.write();
    bench.tap("Handwriting::space", 0);

    assert_that!(bench.text()).is_equal_to(SharedString::from("a "));
}

#[test]
fn handwriting_accept_with_pending_character_includes_it() {
    let bench = Bench::new(PORTRAIT);
    bench.stroke();
    bench.tap("Handwriting::ok", 0);

    assert_that!(bench.text()).is_equal_to(SharedString::from("a"));
    assert_that!(bench.window.get_accepted_count()).is_equal_to(1);
}

#[test]
fn handwriting_accept_dimmed_until_ready() {
    let bench = Bench::new(PORTRAIT);
    bench.window.set_handwriting_ready(false);
    bench.write();
    bench.tap("Handwriting::ok", 0);
    assert_that!(bench.window.get_accepted_count()).is_equal_to(0);

    bench.window.set_handwriting_ready(true);
    bench.tap("Handwriting::ok", 0);
    assert_that!(bench.window.get_accepted_count()).is_equal_to(1);
}

#[test]
fn handwriting_max_length_stops_emitting() {
    let bench = Bench::new(PORTRAIT);
    bench.window.set_handwriting_max(2);
    bench.wait(30);
    for _ in 0..3 {
        bench.write();
    }

    assert_that!(bench.text()).is_equal_to(SharedString::from("aa"));
}

#[test]
fn handwriting_mode_key_cycles_modes() {
    let bench = Bench::new(PORTRAIT);
    let pod = bench.window.global::<Pod>();
    bench.tap("Handwriting::mode", 0);
    assert_that!(pod.get_ink_mode()).is_equal_to(1);
    bench.tap("Handwriting::mode", 0);
    bench.tap("Handwriting::mode", 0);
    assert_that!(pod.get_ink_mode()).is_equal_to(0);
}

#[test]
fn handwriting_landscape_box_left_of_controls() {
    let bench = Bench::new(LANDSCAPE);
    let (bx, _, bw, _) = bench.rect("InkBox::touch");
    for id in [
        "Handwriting::shift",
        "Handwriting::mode",
        "Handwriting::space",
        "Handwriting::erase",
        "Handwriting::ok",
    ] {
        let (x, _, w, h) = bench.rect(id);
        assert_that!(x).is_greater_than_or_equal_to(bx + bw);
        assert_that!(w.min(h)).is_greater_than_or_equal_to(48.0);
    }
    assert_that!(bw).is_greater_than(200.0);
}

#[test]
fn handwriting_portrait_controls_below_box() {
    let bench = Bench::new(PORTRAIT);
    let (_, by, _, bh) = bench.rect("InkBox::touch");
    for id in [
        "Handwriting::shift",
        "Handwriting::mode",
        "Handwriting::space",
        "Handwriting::erase",
        "Handwriting::ok",
    ] {
        let (_, y, w, h) = bench.rect(id);
        assert_that!(y).is_greater_than_or_equal_to(by + bh);
        assert_that!(w.min(h)).is_greater_than_or_equal_to(48.0);
    }
    assert_that!(bh).is_greater_than(150.0);
}

#[test]
fn handwriting_boot_pwr_route_on_gallery_page() {
    assert_that!(button_target(true, true, HANDWRITING_PAGE)).is_equal_to(ButtonTarget::Gallery);

    let bench = Bench::new(PORTRAIT);
    bench.write();
    bench.window.invoke_boot();
    bench.wait(30);
    assert_that!(bench.window.get_accepted_count()).is_equal_to(1);
    bench.window.invoke_pwr();
    bench.wait(30);
    assert_that!(bench.window.get_cancelled_count()).is_equal_to(1);
}

#[test]
fn wifi_uses_keyboard_while_handwriting_false() {
    let bench = Bench::new(PORTRAIT);
    bench.window.set_page(bench.window.get_wifi_page() - 1);
    bench.window.invoke_next_page();
    bench.window.invoke_next_page();
    bench.wait(30);
    // The Wi-Fi screen's (the hidden Clavier page is not searched).
    assert_that!(bench.count("Keyboard::ok")).is_equal_to(1);
    assert_that!(bench.count("Handwriting::ok")).is_equal_to(0);

    bench.window.global::<Pod>().set_handwriting(true);
    bench.wait(30);
    assert_that!(bench.count("Keyboard::ok")).is_equal_to(0);
    assert_that!(bench.count("Handwriting::ok")).is_equal_to(1);
}

#[test]
fn gallery_keyboard_page_unchanged() {
    let bench = Bench::new(PORTRAIT);
    assert_that!(bench.window.get_keyboard_page()).is_equal_to(KEYBOARD_PAGE);
    assert_that!(KEYBOARD_PAGE).is_equal_to(3);
    assert_that!(bench.window.get_handwriting_page()).is_equal_to(HANDWRITING_PAGE);
    assert_that!(bench.window.get_wifi_page()).is_equal_to(HANDWRITING_PAGE + 1);
    assert_that!(button_target(true, true, KEYBOARD_PAGE)).is_equal_to(ButtonTarget::Gallery);
}
