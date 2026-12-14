//! Finding and tapping elements by qualified id (`Component::id`), shared
//! by the benches of the device window and of the gallery. The software
//! renderer build drops the `accessible-*` properties (ADR-0039): tests
//! check geometry and behaviour instead.

use i_slint_backend_testing::{ElementHandle, ElementRoot};
use slint::LogicalPosition;
use slint::platform::{PointerEventButton, WindowEvent};

use super::Ui;

/// The `nth` element of `root` with the qualified id `id`.
pub(super) fn element(root: &impl ElementRoot, id: &str, nth: usize) -> ElementHandle {
    ElementHandle::find_by_element_id(root, id)
        .nth(nth)
        .unwrap_or_else(|| panic!("no element {id} #{nth}"))
}

/// The centre of `element`, in logical pixels.
pub(super) fn centre(element: &ElementHandle) -> (f32, f32) {
    let at = element.absolute_position();
    let size = element.size();
    (at.x + size.width / 2.0, at.y + size.height / 2.0)
}

/// A press then a release at `x`, `y` logical pixels of `window`.
pub(super) fn tap_at(window: &slint::Window, x: f32, y: f32) {
    let position = LogicalPosition::new(x, y);
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

impl Ui {
    /// The `nth` element with the qualified id `id` (`Component::id`).
    pub(super) fn element(&self, id: &str, nth: usize) -> ElementHandle {
        element(&self.window, id, nth)
    }

    /// The centre of the `nth` element with the qualified id `id`.
    pub(super) fn centre(&self, id: &str, nth: usize) -> (f32, f32) {
        centre(&self.element(id, nth))
    }

    /// A tap on the centre of the `nth` element with the qualified id `id`.
    pub(super) fn tap_id(&self, id: &str, nth: usize) {
        let (x, y) = self.centre(id, nth);
        self.tap(x, y);
    }
}
