//! The finger collection screen (t-403): its writing box forwards
//! box-relative points to `Pod.ink-down` / `ink-move` / `ink-up`.

use std::cell::RefCell;
use std::rc::Rc;

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use speculoos::prelude::*;

use super::find::element;
use super::{LANDSCAPE, PORTRAIT, install_backend};
use crate::{MainWindow, Pod};

/// The main window on the collection screen, recording the ink calls.
fn collecting(size: PhysicalSize) -> (MainWindow, Rc<RefCell<Vec<String>>>) {
    install_backend();
    let window = MainWindow::new().expect("create the main window");
    window.window().set_size(size);
    let pod = window.global::<Pod>();
    pod.set_storage_ready(true);
    pod.set_ink_target("a".into());
    pod.set_ink_progress("1 / 340".into());
    let calls = Rc::new(RefCell::new(Vec::new()));
    let c = calls.clone();
    pod.on_ink_down(move |x, y| c.borrow_mut().push(format!("down {x:.2} {y:.2}")));
    let c = calls.clone();
    pod.on_ink_move(move |x, y| c.borrow_mut().push(format!("move {x:.2} {y:.2}")));
    let c = calls.clone();
    pod.on_ink_up(move || c.borrow_mut().push("up".into()));
    window.show().expect("show the main window");
    (window, calls)
}

fn pointer(window: &MainWindow, event: &str, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    window.window().dispatch_event(match event {
        "press" => WindowEvent::PointerPressed { position, button },
        "move" => WindowEvent::PointerMoved { position },
        _ => WindowEvent::PointerReleased { position, button },
    });
}

/// Draws from (0.25, 0.8) to (0.5, 0.4) of the box and returns the calls.
fn draw(size: PhysicalSize) -> Vec<String> {
    let (window, calls) = collecting(size);
    let touch = element(&window, "InkBox::touch", 0);
    let at = touch.absolute_position();
    let box_size = touch.size();
    assert_that!(box_size.width).is_greater_than(100.0);
    let px = |fx: f32, fy: f32| (at.x + fx * box_size.width, at.y + fy * box_size.height);
    let (x0, y0) = px(0.25, 0.8);
    let (x1, y1) = px(0.5, 0.4);
    pointer(&window, "press", x0, y0);
    pointer(&window, "move", x1, y1);
    pointer(&window, "release", x1, y1);
    calls.take()
}

// Regression (t-403): x and y are not swapped nor scaled by the wrong side.
#[test]
fn ink_box_forwards_asymmetric_point() {
    assert_that!(draw(PORTRAIT)).is_equal_to(vec![
        "down 0.25 0.80".to_string(),
        "move 0.50 0.40".to_string(),
        "up".to_string(),
    ]);
}

#[test]
fn ink_box_forwards_in_landscape() {
    assert_that!(draw(LANDSCAPE)).is_equal_to(vec![
        "down 0.25 0.80".to_string(),
        "move 0.50 0.40".to_string(),
        "up".to_string(),
    ]);
}

// The firmware paints live ink into the frame itself (t-430): it needs the
// box's place in the window, not only its size.
#[test]
fn ink_box_reports_its_place_in_the_window() {
    let (window, _) = collecting(LANDSCAPE);
    let reported = Rc::new(RefCell::new(None));
    let r = reported.clone();
    window
        .global::<Pod>()
        .on_ink_box(move |x, y, w, h| *r.borrow_mut() = Some((x, y, w, h)));
    let touch = element(&window, "InkBox::touch", 0);
    let (at, size) = (touch.absolute_position(), touch.size());
    pointer(&window, "press", at.x + 10.0, at.y + 10.0);
    assert_that!(reported.take()).is_equal_to(Some((at.x, at.y, size.width, size.height)));
}

// Regression (t-457): the panel senses its top and bottom edges poorly; in
// portrait the box takes the middle half of the height, centred.
#[test]
fn ink_box_takes_the_middle_half_in_portrait() {
    let (window, _) = collecting(PORTRAIT);
    let touch = element(&window, "InkBox::touch", 0);
    let (at, size) = (touch.absolute_position(), touch.size());
    let height = PORTRAIT.height as f32;
    assert_that!((at.y, size.height)).is_equal_to((height / 4.0, height / 2.0));
}

// Regression (t-457): in portrait the character to write sits centred in
// the bottom quarter, under the box.
#[test]
fn ink_target_is_centred_in_the_bottom_quarter_in_portrait() {
    let (window, _) = collecting(PORTRAIT);
    let target = element(&window, "InkCollect::target", 0);
    let (at, size) = (target.absolute_position(), target.size());
    let (width, height) = (PORTRAIT.width as f32, PORTRAIT.height as f32);
    assert_that!((at.x + size.width / 2.0, at.y)).is_equal_to((width / 2.0, height * 3.0 / 4.0));
}

/// Counts the labels of what the model read, in either orientation.
fn seen_count(window: &MainWindow) -> usize {
    ["InkCollect::seen", "InkCollect::seen-wide"]
        .iter()
        .map(|id| i_slint_backend_testing::ElementHandle::find_by_element_id(window, id).count())
        .sum()
}

/// Whether the label shows once `ink-seen` is set, and goes once emptied.
fn seen_follows_the_property(size: PhysicalSize) -> (usize, usize) {
    let (window, _) = collecting(size);
    let pod = window.global::<Pod>();
    pod.set_ink_seen("l : reconnu i".into());
    let shown = seen_count(&window);
    pod.set_ink_seen("".into());
    (shown, seen_count(&window))
}

// `just ink-confusions` (t-457) shows what the model read for the last
// character; `ink-collect` leaves it empty and shows nothing.
#[test]
fn collect_shows_the_recognised_character_only_when_set() {
    assert_that!(seen_follows_the_property(PORTRAIT)).is_equal_to((1, 0));
}

#[test]
fn collect_shows_the_recognised_character_in_landscape() {
    assert_that!(seen_follows_the_property(LANDSCAPE)).is_equal_to((1, 0));
}
