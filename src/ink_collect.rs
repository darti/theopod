//! The finger test set (t-403, ADR-0057), only in the `ink-collect` image.
//!
//! Shows one character at a time from the writer's [`Schedule`] over every
//! screen. Once the recogniser closes a character (its 600 ms pause), its
//! strokes are logged as `ink` records, which the SD owner appends to
//! `/theo.log`, and the next character appears. Nothing is classified: the
//! session only groups the strokes, so scores are left at zero. While the
//! finger is down its ink is painted straight into the frame
//! ([`Collect::paint`], t-430).
//!
//! The `ink-confusions` image (t-457) asks only for the characters the model
//! mixes up, and classifies each one: the screen says what the model read,
//! within the character's mode, and an `ink seen` line logs it.

use alloc::rc::Rc;
use core::cell::RefCell;
use core::ops::Range;

use embassy_time::Instant;
use slint::{ComponentHandle, SharedString, Timer, TimerMode};
use theo_ink::overlay::{InkOverlay, InkRect, Panel};
use theo_ink::{CLASS_COUNT, Control, InkSession, Point, Raster, Schedule, Scores, encode};
#[cfg(feature = "ink-confusions")]
use theo_ink::{classify, rasterise, recognised};

use crate::{MainWindow, Pod, device, ink_overlay};

/// How often the pause that ends a character is checked.
const POLL: core::time::Duration = core::time::Duration::from_millis(50);
/// What the logger writes before a record's text, plus its newline.
const RECORD_OVERHEAD: usize = "INFO [ink] \n".len();
/// The longest `ink` line one log record holds.
const RECORD_LEN: usize = device::LOG_RECORD_SIZE - RECORD_OVERHEAD;
/// Shown once the writer wrote every character.
const DONE: &str = "Merci !";

type Classify = fn(&Raster) -> Scores;

fn unscored(_: &Raster) -> Scores {
    [0.0; CLASS_COUNT]
}

/// The writer, what is left to ask them, and their strokes.
struct State {
    writer: u8,
    schedule: Schedule,
    target: Option<&'static str>,
    session: InkSession<Classify>,
    overlay: InkOverlay,
    /// Between a finger's down and up.
    drawing: bool,
    /// What the model read for the last character, "" if not classified.
    seen: SharedString,
}

impl State {
    fn new(writer: u8) -> Self {
        #[cfg(not(feature = "ink-confusions"))]
        let mut schedule = Schedule::new(writer);
        #[cfg(feature = "ink-confusions")]
        let mut schedule = Schedule::confusions(writer);
        let target = schedule.next();
        Self {
            writer,
            schedule,
            target,
            session: InkSession::new(unscored as Classify),
            overlay: ink_overlay::new(),
            drawing: false,
            seen: SharedString::new(),
        }
    }

    /// Logs the character just written, then asks for the next one.
    fn record(&mut self) {
        let Some(target) = self.target else {
            return;
        };
        // Tells `just ink-extract` this writer may already be known; logged
        // with the first character, not for every writer number passed.
        #[cfg(feature = "ink-confusions")]
        if self.schedule.progress().0 == 1 {
            log::info!(target: "ink", "ink confusions w={}", self.writer);
        }
        let written = encode(
            self.writer,
            target,
            self.session.last_strokes(),
            RECORD_LEN,
            &mut |line| log::info!(target: "ink", "{line}"),
        );
        if let Err(error) = written {
            log::error!(target: "ink", "ink record not written: {error}");
        }
        #[cfg(feature = "ink-confusions")]
        self.classify(target);
        self.target = self.schedule.next();
    }

    /// Classifies the character just written and logs what the model read.
    #[cfg(feature = "ink-confusions")]
    fn classify(&mut self, target: &'static str) {
        let strokes = self.session.last_strokes();
        let read = recognised(&classify(&rasterise(strokes)), target, strokes);
        log::info!(target: "ink", "ink seen w={} c={} r={}", self.writer, hex(target), hex(read));
        // French only, outside `Tr`: a developer screen of the training image.
        let verdict = if read == target { "ok" } else { "raté" };
        self.seen = slint::format!("{target} : reconnu {read} ({verdict})");
    }

    /// Drops the ink being written and asks the last character again.
    ///
    /// `ink undo` tells `just ink-extract` to drop that character's record.
    fn redo(&mut self) {
        self.session
            .control(Control::Cancel, now_ms(), &mut |_| true);
        self.drawing = false;
        if let Some(previous) = self.schedule.back() {
            log::info!(target: "ink", "ink undo w={}", self.writer);
            self.target = Some(previous);
            // The verdict was on the character now asked again.
            self.seen = SharedString::new();
        }
    }

    fn show(&mut self, pod: &Pod<'_>) {
        pod.set_ink_target(SharedString::from(self.target.unwrap_or(DONE)));
        let (done, total) = self.schedule.progress();
        let asked = if self.target.is_some() { done } else { total };
        pod.set_ink_progress(slint::format!("{asked} / {total}"));
        pod.set_ink_writer_id(i32::from(self.writer));
        pod.set_ink_seen(self.seen.clone());
        let (ink, character) = (self.session.ink(), self.session.character());
        if self.overlay.sync(ink, character, self.drawing) {
            pod.set_ink_path(SharedString::from(self.session.path()));
        }
    }
}

/// Keeps the collection running: dropping it stops the polling.
pub struct Collect {
    _timer: Timer,
    state: Rc<RefCell<State>>,
}

impl Collect {
    /// Paints the ink `ink-path` does not hold yet; returns the rows changed.
    pub fn paint(
        &self,
        frame: &mut [u8],
        panel: Panel,
        redrawn: &[Range<u16>],
    ) -> Option<Range<u16>> {
        let mut state = self.state.borrow_mut();
        let State {
            session, overlay, ..
        } = &mut *state;
        overlay.paint(session.ink(), frame, panel, redrawn)
    }
}

/// Returns `s`'s bytes in hex, as `ink` records write characters.
#[cfg(feature = "ink-confusions")]
fn hex(s: &str) -> alloc::string::String {
    use core::fmt::Write as _;
    s.bytes().fold(alloc::string::String::new(), |mut h, b| {
        let _ = write!(h, "{b:02x}");
        h
    })
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

/// Shows the collection screen and connects the ink callbacks.
///
/// Not inlined: the `State` it builds would otherwise sit in the main
/// task's frame under `MainWindow::new` and overflow core0's stack.
#[inline(never)]
pub fn start(ui: &MainWindow) -> Collect {
    let state = Rc::new(RefCell::new(State::new(1)));
    let window = ui.as_weak();
    let pod = ui.global::<Pod>();
    state.borrow_mut().show(&pod);

    let s = state.clone();
    pod.on_ink_box(move |x, y, width, height| {
        let mut state = s.borrow_mut();
        state.session.set_box(width, height);
        state.overlay.set_box(InkRect {
            x,
            y,
            width,
            height,
        });
    });
    let (s, w) = (state.clone(), window.clone());
    pod.on_ink_down(move |x, y| {
        let mut state = s.borrow_mut();
        state.session.down(Point { x, y }, now_ms());
        state.drawing = true;
        if let Some(ui) = w.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });
    let (s, w) = (state.clone(), window.clone());
    pod.on_ink_move(move |x, y| {
        let mut state = s.borrow_mut();
        state.session.moved(Point { x, y }, now_ms());
        if let Some(ui) = w.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });
    let (s, w) = (state.clone(), window.clone());
    pod.on_ink_up(move || {
        let mut state = s.borrow_mut();
        state.session.up(now_ms());
        state.drawing = false;
        if let Some(ui) = w.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });
    let (s, w) = (state.clone(), window.clone());
    pod.on_ink_writer(move |delta| {
        let mut state = s.borrow_mut();
        let writer = i32::from(state.writer) + delta;
        let Ok(writer @ 1..) = u8::try_from(writer) else {
            return;
        };
        *state = State::new(writer);
        if let Some(ui) = w.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });

    let (s, w) = (state.clone(), window.clone());
    pod.on_ink_redo(move || {
        let mut state = s.borrow_mut();
        state.redo();
        if let Some(ui) = w.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });

    let timer = Timer::default();
    let s = state.clone();
    timer.start(TimerMode::Repeated, POLL, move || {
        let mut state = s.borrow_mut();
        if !state.session.poll(now_ms(), &mut |_| true) {
            return;
        }
        state.record();
        if let Some(ui) = window.upgrade() {
            state.show(&ui.global::<Pod>());
        }
    });
    Collect {
        _timer: timer,
        state,
    }
}
