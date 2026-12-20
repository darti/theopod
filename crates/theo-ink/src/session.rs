//! The handwriting session shared by the firmware and the simulator.

use crate::recogniser::Recogniser;
use crate::select::Candidates;
use crate::strokes::{MAX_POINTS, MAX_STROKES, Point, Strokes};
use crate::{Mode, Raster, Scores, rasterise};
use alloc::string::String;
use core::fmt::{self, Write as _};

/// Window in which a second ⇧ tap locks the case.
const SHIFT_LOCK_MS: u64 = 400;
/// Bytes reserved per path command (`L 1234 1234 `).
const PATH_BYTES_PER_POINT: usize = 12;

/// An edit of the text field, applied by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Types a character as is.
    Key(&'static str),
    /// Types an uppercase letter.
    Upper(char),
    /// Erases the character before the cursor.
    Erase,
    /// Clears the field.
    Clear,
    /// Accepts the field.
    Accept,
    /// Cancels the input.
    Cancel,
}

/// A tap on one of the handwriting controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Switches the input mode.
    Mode(Mode),
    /// Taps ⇧.
    Shift,
    /// Types a space.
    Space,
    /// Erases one character.
    Erase,
    /// Holds erase: clears the field.
    EraseHeld,
    /// Accepts the field.
    Accept,
    /// Cancels the input.
    Cancel,
    /// Replaces the last character by candidate `n`.
    Candidate(usize),
    /// The idle timeout cleared the field.
    IdleClear,
}

impl Control {
    /// Decodes a control sent by the UI as a kind and an argument.
    pub fn from_raw(kind: i32, arg: i32) -> Option<Control> {
        Some(match kind {
            0 => Control::Mode(Mode::from_raw(arg)?),
            1 => Control::Shift,
            2 => Control::Space,
            3 => Control::Erase,
            4 => Control::EraseHeld,
            5 => Control::Accept,
            6 => Control::Cancel,
            7 => Control::Candidate(usize::try_from(arg).ok()?),
            8 => Control::IdleClear,
            _ => return None,
        })
    }
}

/// State of the ⇧ key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftState {
    /// Lowercase.
    Off,
    /// The next letter is uppercase.
    Once,
    /// Every letter is uppercase.
    Locked,
}

impl ShiftState {
    /// Returns the value the UI shows.
    pub fn to_raw(self) -> i32 {
        match self {
            ShiftState::Off => 0,
            ShiftState::Once => 1,
            ShiftState::Locked => 2,
        }
    }
}

/// Strokes, recognition, case and candidates of one handwriting field.
pub struct InkSession<C: Fn(&Raster) -> Scores> {
    recogniser: Recogniser<C>,
    mode: Mode,
    shift: ShiftState,
    shift_tap_ms: u64,
    candidates: Option<Candidates>,
    candidate_upper: bool,
    width: f32,
    height: f32,
    path: String,
    path_points: usize,
    /// Bumped each time the box is cleared for a new character.
    character: u32,
}

impl<C: Fn(&Raster) -> Scores> fmt::Debug for InkSession<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InkSession")
            .field("recogniser", &self.recogniser)
            .field("mode", &self.mode)
            .field("shift", &self.shift)
            .field("candidates", &self.candidates)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl<C: Fn(&Raster) -> Scores> InkSession<C> {
    /// Creates a session scoring rasters with `classify`.
    pub fn new(classify: C) -> Self {
        Self {
            recogniser: Recogniser::new(classify),
            mode: Mode::Letters,
            shift: ShiftState::Off,
            shift_tap_ms: 0,
            candidates: None,
            candidate_upper: false,
            width: 0.0,
            height: 0.0,
            path: String::with_capacity((MAX_POINTS + MAX_STROKES) * PATH_BYTES_PER_POINT),
            path_points: 0,
            character: 0,
        }
    }

    /// Sets the writing box size in pixels, used by the ink path.
    pub fn set_box(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }

    /// Starts a stroke at a box-relative point.
    pub fn down(&mut self, p: Point, now_ms: u64) {
        self.candidates = None;
        // Recognising a character already cleared the box, unless its pause
        // ended without a poll: clearing it again costs a full redraw.
        if self.recogniser.down(p, now_ms) && !self.path.is_empty() {
            self.reset_path();
        }
        self.extend_path();
    }

    /// Extends the current stroke.
    pub fn moved(&mut self, p: Point, now_ms: u64) {
        self.recogniser.moved(p, now_ms);
        self.extend_path();
    }

    /// Ends the current stroke.
    pub fn up(&mut self, now_ms: u64) {
        self.recogniser.up(now_ms);
    }

    /// Applies a control tap; `out` applies edits and reports whether it did.
    pub fn control(&mut self, c: Control, now_ms: u64, out: &mut impl FnMut(Edit) -> bool) {
        match c {
            Control::Cancel | Control::IdleClear => {}
            Control::Candidate(i) => return self.replace(i, out),
            _ => self.flush(out),
        }
        if c != Control::Shift {
            self.candidates = None;
        }
        match c {
            Control::Mode(mode) => self.mode = mode,
            Control::Shift => self.tap_shift(now_ms),
            Control::Space => {
                out(Edit::Key(" "));
            }
            Control::Erase => {
                out(Edit::Erase);
            }
            Control::EraseHeld => {
                out(Edit::Clear);
            }
            Control::Accept => {
                out(Edit::Accept);
                self.forget();
            }
            Control::Cancel => {
                out(Edit::Cancel);
                self.forget();
            }
            Control::IdleClear => self.forget(),
            Control::Candidate(_) => {}
        }
    }

    /// Recognises a character after its pause; returns whether one was.
    pub fn poll(&mut self, now_ms: u64, out: &mut impl FnMut(Edit) -> bool) -> bool {
        let Some(candidates) = self.recogniser.poll(now_ms, self.mode) else {
            return false;
        };
        self.emit(candidates, out);
        true
    }

    /// Returns whether a character waits for [`poll`](Self::poll).
    pub fn is_pending(&self) -> bool {
        self.recogniser.is_pending()
    }

    /// Returns the raster of the character being written, if any.
    ///
    /// Once the finger lifts it is the raster [`poll`](Self::poll) will
    /// classify unless more ink comes, so it can be scored ahead (t-417).
    pub fn raster(&self) -> Option<Raster> {
        let current = self.recogniser.current();
        (!current.is_empty()).then(|| rasterise(current))
    }

    /// Returns the strokes of the last recognised character.
    pub fn last_strokes(&self) -> &Strokes {
        self.recogniser.last()
    }

    /// Returns the candidates for the last character, best first.
    pub fn candidates(&self) -> &[&'static str] {
        self.candidates.as_ref().map_or(&[], |c| &c.best[..])
    }

    /// Returns the ⇧ state.
    pub fn shift(&self) -> ShiftState {
        self.shift
    }

    /// Returns the input mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Returns the ink of the current character as path commands in box pixels.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Returns the strokes of the character being written.
    pub fn ink(&self) -> &Strokes {
        self.recogniser.current()
    }

    /// Identifies the character in the box; changes whenever the box is cleared.
    pub fn character(&self) -> u32 {
        self.character
    }

    fn flush(&mut self, out: &mut impl FnMut(Edit) -> bool) {
        while let Some(candidates) = self.recogniser.flush(self.mode) {
            self.emit(candidates, out);
        }
    }

    fn emit(&mut self, candidates: Candidates, out: &mut impl FnMut(Edit) -> bool) {
        if self.recogniser.current().is_empty() {
            self.reset_path();
        }
        let upper = self.mode == Mode::Letters && self.shift != ShiftState::Off;
        if upper && self.shift == ShiftState::Once {
            self.shift = ShiftState::Off;
        }
        let applied = out(edit(candidates.best[0], upper));
        self.candidate_upper = upper;
        self.candidates = applied.then_some(candidates);
    }

    fn replace(&mut self, i: usize, out: &mut impl FnMut(Edit) -> bool) {
        let Some(&key) = self.candidates().get(i) else {
            return;
        };
        self.candidates = None;
        if out(Edit::Erase) {
            out(edit(key, self.candidate_upper));
        }
    }

    fn tap_shift(&mut self, now_ms: u64) {
        let quick = now_ms.saturating_sub(self.shift_tap_ms) < SHIFT_LOCK_MS;
        self.shift = match self.shift {
            ShiftState::Off => ShiftState::Once,
            ShiftState::Once if quick => ShiftState::Locked,
            ShiftState::Once | ShiftState::Locked => ShiftState::Off,
        };
        self.shift_tap_ms = now_ms;
    }

    fn forget(&mut self) {
        self.recogniser.clear();
        self.candidates = None;
        self.reset_path();
    }

    fn reset_path(&mut self) {
        self.path.clear();
        self.path_points = 0;
        self.character = self.character.wrapping_add(1);
    }

    /// Appends the current character's points not yet in the path.
    fn extend_path(&mut self) {
        let (w, h) = (self.width, self.height);
        let px = |q: &Point| (libm::roundf(q.x * w) as i32, libm::roundf(q.y * h) as i32);
        let mut seen = 0;
        for stroke in self.recogniser.current().strokes() {
            for (i, q) in stroke.iter().enumerate() {
                if seen >= self.path_points {
                    let (x, y) = px(q);
                    let sep = if self.path.is_empty() { "" } else { " " };
                    // Writing to a String cannot fail.
                    let _ = if i == 0 {
                        write!(self.path, "{sep}M {x} {y} L {} {y}", x + 1)
                    } else {
                        write!(self.path, " L {x} {y}")
                    };
                }
                seen += 1;
            }
        }
        self.path_points = seen;
    }
}

/// Returns the edit typing `key`, uppercased when `upper`.
fn edit(key: &'static str, upper: bool) -> Edit {
    match key.chars().next() {
        Some(c) if upper && c.is_ascii_lowercase() => Edit::Upper(c.to_ascii_uppercase()),
        _ => Edit::Key(key),
    }
}
