//! Handwriting on the board (t-409, ADR-0057), in the `handwriting` image.
//!
//! The `Pod.ink-*` callbacks only queue what the finger and the controls
//! did, stamped with the time; [`InkBinding::poll`] applies them from the
//! UI loop, so the classifier never runs inside a Slint callback (the
//! deepest stack chain). The session's edits go to the keyboard's queue as
//! window key events; Clear, Accept and Cancel bump `ink-cleared`,
//! `ink-done` and `ink-cancelled` once the keys before them landed.
//! When the finger lifts, the character's raster goes to
//! [`ink_classifier`], which scores it during the pause (t-417); the
//! session's classifier reads those scores. The ink is painted straight
//! into the frame ([`InkBinding::paint`], t-430); `ink-path` only changes
//! to clear the box. Nothing is logged but, under `ink-bench`, the time per
//! character.

use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use core::cell::{Cell, OnceCell, RefCell};
use core::ops::Range;

use embassy_time::Instant;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use theo_ink::overlay::{InkOverlay, InkRect, Panel};
use theo_ink::{Control, Edit, InkSession, Point, Raster, Scores};

use crate::{MainWindow, Pod, ink_classifier, ink_overlay, keyboard_ui};

type Classify = fn(&Raster) -> Scores;

/// Longest the loop holds a finished character for [`ink_classifier`]:
/// past it, the session scores it itself.
const AHEAD_WAIT_MS: u64 = 400;

/// What the finger or a control did, in order.
enum Input {
    Box(InkRect),
    Down(Point),
    Move(Point),
    Up,
    Control(Control),
}

/// The session, what waits for it, and where its edits go.
pub struct InkBinding {
    session: RefCell<InkSession<Classify>>,
    inputs: RefCell<VecDeque<(Input, u64)>>,
    /// Keys queued since `ink-room` last changed, and that room.
    typed: Cell<(i32, i32)>,
    keys: OnceCell<keyboard_ui::Queue>,
    window: OnceCell<Weak<MainWindow>>,
    /// When the last raster went to [`ink_classifier`].
    requested_ms: Cell<u64>,
    overlay: RefCell<InkOverlay>,
    /// Between a finger's down and up, as applied.
    drawing: Cell<bool>,
}

/// Creates the binding on the heap, for good: its 12 KB of strokes would
/// otherwise come out of `.bss`, which is the main stack's (the linker gives
/// it what is left). Never inlined: the session is built on the stack before
/// it moves, and inlined into `main` that frame would sit under the UI's
/// deepest chain (`MainWindow::new`) for good.
#[inline(never)]
pub fn binding() -> &'static InkBinding {
    Box::leak(Box::new(InkBinding {
        session: RefCell::new(InkSession::new(timed as Classify)),
        inputs: RefCell::default(),
        typed: Cell::new((0, i32::MIN)),
        keys: OnceCell::new(),
        window: OnceCell::new(),
        requested_ms: Cell::new(0),
        overlay: RefCell::new(ink_overlay::new()),
        drawing: Cell::new(false),
    }))
}

impl InkBinding {
    /// Queues `ui`'s ink callbacks; edits go to `keys`.
    pub fn connect(&'static self, ui: &MainWindow, keys: &keyboard_ui::Queue) {
        let _ = self.keys.set(keys.clone());
        let _ = self.window.set(ui.as_weak());
        let pod = ui.global::<Pod>();
        pod.set_handwriting(true);
        pod.on_ink_box(move |x, y, width, height| {
            self.queue(Input::Box(InkRect {
                x,
                y,
                width,
                height,
            }));
        });
        pod.on_ink_down(move |x, y| self.queue(Input::Down(Point { x, y })));
        pod.on_ink_move(move |x, y| self.queue(Input::Move(Point { x, y })));
        pod.on_ink_up(move || self.queue(Input::Up));
        pod.on_ink_control(move |kind, arg| {
            if let Some(control) = Control::from_raw(kind, arg) {
                self.queue(Input::Control(control));
            }
        });
    }

    fn queue(&self, input: Input) {
        self.inputs.borrow_mut().push_back((input, now_ms()));
    }

    /// Whether the loop must call [`poll`](Self::poll) again soon.
    pub fn is_pending(&self) -> bool {
        !self.inputs.borrow().is_empty() || self.session.borrow().is_pending()
    }

    /// Applies the queued input, then recognises a finished character.
    pub fn poll(&self, now_ms: u64) {
        let (Some(keys), Some(ui)) = (self.keys.get(), self.window.get().and_then(Weak::upgrade))
        else {
            return;
        };
        let pod = ui.global::<Pod>();
        let mut out = |edit| self.edit(&pod, keys, edit);
        let mut session = self.session.borrow_mut();
        let mut changed = false;
        loop {
            // Released before applying: the queue stays usable meanwhile.
            let Some((input, at)) = self.inputs.borrow_mut().pop_front() else {
                break;
            };
            changed = true;
            match input {
                Input::Box(rect) => {
                    session.set_box(rect.width, rect.height);
                    self.overlay.borrow_mut().set_box(rect);
                }
                Input::Down(p) => {
                    session.down(p, at);
                    self.drawing.set(true);
                }
                Input::Move(p) => session.moved(p, at),
                Input::Up => {
                    session.up(at);
                    self.drawing.set(false);
                    if let Some(raster) = session.raster() {
                        ink_classifier::request(raster);
                        self.requested_ms.set(now_ms);
                    }
                }
                Input::Control(c) => session.control(c, at, &mut out),
            }
        }
        // Bounded: a stalled classifier only costs the time to score here.
        let waiting = ink_classifier::is_busy()
            && now_ms.saturating_sub(self.requested_ms.get()) < AHEAD_WAIT_MS;
        if !waiting {
            changed |= session.poll(now_ms, &mut out);
        }
        if changed {
            let drawing = self.drawing.get();
            if self
                .overlay
                .borrow_mut()
                .sync(session.ink(), session.character(), drawing)
            {
                pod.set_ink_path(SharedString::from(session.path()));
            }
            let candidates: Vec<SharedString> = session
                .candidates()
                .iter()
                .map(|c| SharedString::from(*c))
                .collect();
            pod.set_ink_candidates(ModelRc::new(VecModel::from(candidates)));
            pod.set_ink_shift(session.shift().to_raw());
            pod.set_ink_mode(session.mode().to_raw());
        }
    }

    /// Paints the ink `ink-path` does not hold yet; returns the rows changed.
    pub fn paint(
        &self,
        frame: &mut [u8],
        panel: Panel,
        redrawn: &[Range<u16>],
    ) -> Option<Range<u16>> {
        let session = self.session.borrow();
        self.overlay
            .borrow_mut()
            .paint(session.ink(), frame, panel, redrawn)
    }

    /// Queues `edit` for the field; false when the field is full.
    fn edit(&self, pod: &Pod<'_>, keys: &keyboard_ui::Queue, edit: Edit) -> bool {
        let window = self.window.get().cloned().unwrap_or_default();
        match edit {
            Edit::Key(_) | Edit::Upper(_) => {
                let (count, seen) = self.typed.get();
                let room = pod.get_ink_room();
                let count = if room == seen { count } else { 0 };
                if room - count <= 0 {
                    return false;
                }
                self.typed.set((count + 1, room));
                let text: String = match edit {
                    Edit::Upper(c) => c.to_uppercase().collect(),
                    Edit::Key(k) => k.into(),
                    _ => String::new(),
                };
                keys.type_key(text);
            }
            Edit::Erase => keys.erase(),
            Edit::Clear => keys.then(move || signal(&window, Signal::Cleared)),
            Edit::Accept => keys.then(move || signal(&window, Signal::Done)),
            Edit::Cancel => keys.then(move || signal(&window, Signal::Cancelled)),
        }
        true
    }
}

/// The counters the component watches.
enum Signal {
    Cleared,
    Done,
    Cancelled,
}

/// Bumps the counter of `signal`.
fn signal(window: &Weak<MainWindow>, signal: Signal) {
    let Some(ui) = window.upgrade() else { return };
    let pod = ui.global::<Pod>();
    match signal {
        Signal::Cleared => pod.set_ink_cleared(pod.get_ink_cleared().wrapping_add(1)),
        Signal::Done => pod.set_ink_done(pod.get_ink_done().wrapping_add(1)),
        Signal::Cancelled => pod.set_ink_cancelled(pod.get_ink_cancelled().wrapping_add(1)),
    }
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

/// Classifies, logging the time per character under `ink-bench`.
fn timed(raster: &Raster) -> Scores {
    #[cfg(feature = "ink-bench")]
    let start = Instant::now();
    let scores = ink_classifier::classify(raster);
    #[cfg(feature = "ink-bench")]
    log::info!(target: "ink", "character classified in {} us", start.elapsed().as_micros());
    scores
}
