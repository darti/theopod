//! Groups strokes into characters and recognises each after a pause.

use crate::select::{Candidates, select};
use crate::strokes::{Point, Strokes};
use crate::{Mode, Raster, Scores, rasterise};
use core::fmt;

/// Pause after the last lift that ends a character.
pub const END_OF_CHAR_MS: u64 = 600;

/// Turns touches into one recognised character per pause.
pub(crate) struct Recogniser<C: Fn(&Raster) -> Scores> {
    classify: C,
    current: Strokes,
    last: Strokes,
    /// `last` holds a character closed by a new stroke, not yet recognised.
    last_pending: bool,
    touching: bool,
    last_up: u64,
}

impl<C: Fn(&Raster) -> Scores> fmt::Debug for Recogniser<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recogniser")
            .field("current", &self.current)
            .field("last", &self.last)
            .field("last_pending", &self.last_pending)
            .field("touching", &self.touching)
            .field("last_up", &self.last_up)
            .finish_non_exhaustive()
    }
}

impl<C: Fn(&Raster) -> Scores> Recogniser<C> {
    /// Creates a recogniser scoring rasters with `classify`.
    pub(crate) const fn new(classify: C) -> Self {
        Self {
            classify,
            current: Strokes::new(),
            last: Strokes::new(),
            last_pending: false,
            touching: false,
            last_up: 0,
        }
    }

    /// Starts a stroke; returns true when it starts a new character.
    pub(crate) fn down(&mut self, p: Point, now_ms: u64) -> bool {
        let closes = !self.current.is_empty()
            && !self.last_pending
            && now_ms.saturating_sub(self.last_up) >= END_OF_CHAR_MS;
        if closes {
            self.last = core::mem::take(&mut self.current);
            self.last_pending = true;
        }
        let starts = self.current.is_empty();
        self.touching = true;
        self.current.down(p, now_ms);
        starts
    }

    /// Extends the current stroke.
    pub(crate) fn moved(&mut self, p: Point, now_ms: u64) {
        self.current.moved(p, now_ms);
    }

    /// Ends the current stroke.
    pub(crate) fn up(&mut self, now_ms: u64) {
        self.current.up();
        self.touching = false;
        self.last_up = now_ms;
    }

    /// Recognises the pending character once its pause has elapsed.
    pub(crate) fn poll(&mut self, now_ms: u64, mode: Mode) -> Option<Candidates> {
        if self.touching {
            return None;
        }
        if self.last_pending {
            return Some(self.recognise_last(mode));
        }
        if self.current.is_empty() || now_ms.saturating_sub(self.last_up) < END_OF_CHAR_MS {
            return None;
        }
        self.flush(mode)
    }

    /// Recognises the pending character now; call again until `None`.
    pub(crate) fn flush(&mut self, mode: Mode) -> Option<Candidates> {
        if self.last_pending {
            return Some(self.recognise_last(mode));
        }
        if self.current.is_empty() {
            return None;
        }
        self.last = core::mem::take(&mut self.current);
        Some(self.recognise_last(mode))
    }

    fn recognise_last(&mut self, mode: Mode) -> Candidates {
        self.last_pending = false;
        let scores = (self.classify)(&rasterise(&self.last));
        select(&scores, mode, &self.last)
    }

    /// Drops the pending character without recognising it.
    pub(crate) fn discard(&mut self) {
        if self.last_pending {
            self.last.clear();
            self.last_pending = false;
        }
        self.current.clear();
    }

    /// Forgets the current and the last character.
    pub(crate) fn clear(&mut self) {
        self.discard();
        self.last.clear();
    }

    /// Returns the strokes of the character being written.
    pub(crate) fn current(&self) -> &Strokes {
        &self.current
    }

    /// Returns the strokes of the last recognised character.
    pub(crate) fn last(&self) -> &Strokes {
        &self.last
    }

    /// Returns whether a character waits for recognition.
    pub(crate) fn is_pending(&self) -> bool {
        self.last_pending || !self.current.is_empty()
    }
}
