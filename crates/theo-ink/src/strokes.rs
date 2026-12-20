//! Finger strokes in box-relative coordinates, in fixed arrays.

/// Most points kept across all strokes of one character.
pub const MAX_POINTS: usize = 512;

/// Most strokes kept for one character.
pub const MAX_STROKES: usize = 8;

/// Points closer than this to the previous one in a stroke are dropped.
const MIN_STEP: f32 = 0.005;

/// A touch position, box-relative: 0..=1 on both axes, y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Horizontal position, 0 at the left edge.
    pub x: f32,
    /// Vertical position, 0 at the top edge.
    pub y: f32,
}

const ORIGIN: Point = Point { x: 0.0, y: 0.0 };

impl Point {
    fn clamped(self) -> Option<Point> {
        (self.x.is_finite() && self.y.is_finite()).then(|| Point {
            x: self.x.clamp(0.0, 1.0),
            y: self.y.clamp(0.0, 1.0),
        })
    }
}

/// The strokes of one character, without heap allocation.
#[derive(Debug, Clone)]
pub struct Strokes {
    points: [Point; MAX_POINTS],
    times: [u32; MAX_POINTS],
    len: usize,
    starts: [usize; MAX_STROKES],
    count: usize,
    active: bool,
    origin_ms: Option<u64>,
}

impl Default for Strokes {
    fn default() -> Self {
        Self::new()
    }
}

impl Strokes {
    /// Returns an empty set of strokes.
    pub const fn new() -> Self {
        Self {
            points: [ORIGIN; MAX_POINTS],
            times: [0; MAX_POINTS],
            len: 0,
            starts: [0; MAX_STROKES],
            count: 0,
            active: false,
            origin_ms: None,
        }
    }

    /// Starts a stroke at `p`; ignored when full or `p` is not finite.
    pub fn down(&mut self, p: Point, now_ms: u64) {
        self.active = false;
        let Some(p) = p.clamped() else { return };
        if self.count >= MAX_STROKES || self.len >= MAX_POINTS {
            return;
        }
        if let Some(start) = self.starts.get_mut(self.count) {
            *start = self.len;
        }
        self.count += 1;
        self.active = true;
        self.push(p, now_ms);
    }

    /// Extends the current stroke; ignored without one.
    pub fn moved(&mut self, p: Point, now_ms: u64) {
        if !self.active {
            return;
        }
        let Some(p) = p.clamped() else { return };
        if let Some(last) = self.len.checked_sub(1).and_then(|i| self.points.get(i)) {
            let (dx, dy) = (p.x - last.x, p.y - last.y);
            if dx * dx + dy * dy < MIN_STEP * MIN_STEP {
                return;
            }
        }
        self.push(p, now_ms);
    }

    /// Ends the current stroke.
    pub fn up(&mut self) {
        self.active = false;
    }

    /// Forgets every stroke and overwrites the recorded points.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Returns `true` when nothing has been drawn.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Iterates over the strokes, each as its points.
    pub fn strokes(&self) -> impl Iterator<Item = &[Point]> {
        self.ranges().filter_map(|r| self.points.get(r))
    }

    /// Iterates over the strokes, each as its point times (ms since the first point).
    pub fn times(&self) -> impl Iterator<Item = &[u32]> {
        self.ranges().filter_map(|r| self.times.get(r))
    }

    /// Returns the top-left and bottom-right corners of all points.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let mut points = self.points.get(..self.len)?.iter();
        let first = *points.next()?;
        Some(points.fold((first, first), |(lo, hi), q| {
            (
                Point {
                    x: lo.x.min(q.x),
                    y: lo.y.min(q.y),
                },
                Point {
                    x: hi.x.max(q.x),
                    y: hi.y.max(q.y),
                },
            )
        }))
    }

    #[cfg(test)]
    pub(crate) fn raw_points(&self) -> &[Point] {
        &self.points
    }

    #[cfg(test)]
    pub(crate) fn raw_times(&self) -> &[u32] {
        &self.times
    }

    fn ranges(&self) -> impl Iterator<Item = core::ops::Range<usize>> + '_ {
        let starts = self.starts.get(..self.count).unwrap_or(&[]);
        starts.iter().enumerate().map(move |(i, &start)| {
            let end = starts.get(i + 1).copied().unwrap_or(self.len);
            start..end
        })
    }

    fn push(&mut self, p: Point, now_ms: u64) {
        let origin = *self.origin_ms.get_or_insert(now_ms);
        let elapsed = u32::try_from(now_ms.saturating_sub(origin)).unwrap_or(u32::MAX);
        if let (Some(point), Some(time)) =
            (self.points.get_mut(self.len), self.times.get_mut(self.len))
        {
            *point = p;
            *time = elapsed;
            self.len += 1;
        } else {
            self.active = false;
        }
    }
}
