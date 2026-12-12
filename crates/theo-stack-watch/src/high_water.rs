//! Deepest stack use and its reports.

use crate::span::{PAINT, Span};

/// Stack use at one scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Bytes from the top down to the deepest word ever written.
    pub used: usize,
    /// Bytes in the painted span.
    pub size: usize,
}

impl Mark {
    /// Painted bytes never written.
    pub fn margin(&self) -> usize {
        self.size.saturating_sub(self.used)
    }

    /// Whether the lowest painted word was written: the guard is next.
    pub fn exhausted(&self) -> bool {
        self.used >= self.size
    }
}

/// Deepest use of a painted stack and what was last reported.
///
/// The figure is a lower bound: a frame that leaves its deepest words
/// unwritten, or a word holding [`PAINT`], hides that depth.
#[derive(Debug)]
pub struct HighWater {
    span: Span,
    /// Address of the deepest written word, or `span.top()` before any.
    deepest: usize,
    /// Bytes used at the last report.
    reported: usize,
}

impl HighWater {
    /// Tracks `span`, painted and untouched so far.
    pub fn new(span: Span) -> Self {
        Self {
            span,
            deepest: span.top(),
            reported: 0,
        }
    }

    /// Reads words up from the lowest one until a written one, `read`
    /// returning the word at an address.
    ///
    /// Each scan starts at the lowest word, not at the previous mark: a
    /// deeper frame can leave painted words above its own, so a walk down
    /// from the mark could stop at such a gap and miss it. The scan stops
    /// at the previous mark at the latest, so the mark never rises and a
    /// later repaint cannot hide a depth already seen. Its cost is one read
    /// per word of margin.
    pub fn scan(&mut self, mut read: impl FnMut(usize) -> u32) -> Mark {
        let mut at = self.span.first();
        while at < self.deepest && read(at) == PAINT {
            at += 4;
        }
        self.deepest = at;
        self.mark()
    }

    /// Use found by the last scan.
    pub fn mark(&self) -> Mark {
        Mark {
            used: self.span.top() - self.deepest,
            size: self.span.size(),
        }
    }

    /// The mark when use grew since the last report.
    pub fn growth(&mut self) -> Option<Mark> {
        let mark = self.mark();
        (mark.used > self.reported).then(|| {
            self.reported = mark.used;
            mark
        })
    }

    /// The mark after a step, always reported: a step without growth is
    /// visible too.
    pub fn step(&mut self) -> Mark {
        let mark = self.mark();
        self.reported = mark.used;
        mark
    }
}
