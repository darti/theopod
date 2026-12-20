//! Paints live ink straight into an RGB565 frame (t-430).

use core::ops::Range;

use crate::strokes::{Point, Strokes};

/// How the UI is turned on the panel, as Slint's `RenderingRotation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Not turned.
    None,
    /// Turned 90° to the right.
    Right,
    /// Upside down.
    Half,
    /// Turned 90° to the left.
    Left,
}

/// The panel's frame: its physical size in pixels and the UI's turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panel {
    /// Physical width in pixels.
    pub width: u16,
    /// Physical height in pixels.
    pub height: u16,
    /// How the UI is turned on it.
    pub turn: Turn,
}

impl Panel {
    /// The UI's size in logical pixels.
    pub fn logical_size(&self) -> (f32, f32) {
        let (w, h) = (f32::from(self.width), f32::from(self.height));
        match self.turn {
            Turn::None | Turn::Half => (w, h),
            Turn::Right | Turn::Left => (h, w),
        }
    }

    /// The physical rows that `rect`, in logical pixels, covers.
    pub fn rows(&self, rect: InkRect) -> Range<u16> {
        let (lw, lh) = self.logical_size();
        let (along, size, extent) = match self.turn {
            Turn::None => (rect.y, rect.height, None),
            Turn::Right => (rect.x, rect.width, None),
            Turn::Half => (rect.y, rect.height, Some(lh)),
            Turn::Left => (rect.x, rect.width, Some(lw)),
        };
        // Flipped turns count the rows from the other end.
        let (from, to) = match extent {
            None => (along, along + size),
            Some(end) => (end - along - size, end - along),
        };
        let height = f32::from(self.height);
        pixels(from.clamp(0.0, height), to.clamp(0.0, height))
    }

    /// Where logical pixel `(x, y)` lands in the frame, as Slint maps it.
    fn physical(&self, x: u16, y: u16) -> (u16, u16) {
        let (w, h) = (self.width, self.height);
        match self.turn {
            Turn::None => (x, y),
            // The logical height is the physical width, and the other way.
            Turn::Right => (w - 1 - y, x),
            Turn::Half => (w - 1 - x, h - 1 - y),
            Turn::Left => (y, h - 1 - x),
        }
    }
}

/// A rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InkRect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// Paints a round-capped segment; returns the physical rows it touched.
///
/// `a`, `b` and `radius` are in logical pixels. A pixel is painted when its
/// centre lies within `radius` of the segment and inside `clip`; there is no
/// anti-aliasing, so painting the same segment twice changes nothing.
pub fn paint_segment(
    frame: &mut [u8],
    panel: Panel,
    clip: InkRect,
    a: (f32, f32),
    b: (f32, f32),
    radius: f32,
    colour: u16,
) -> Option<Range<u16>> {
    let stride = usize::from(panel.width);
    if frame.len() < stride * usize::from(panel.height) * 2 {
        return None;
    }
    let (lw, lh) = panel.logical_size();
    let left = (a.0.min(b.0) - radius).max(clip.x).max(0.0);
    let right = (a.0.max(b.0) + radius).min(clip.x + clip.width).min(lw);
    let top = (a.1.min(b.1) - radius).max(clip.y).max(0.0);
    let bottom = (a.1.max(b.1) + radius).min(clip.y + clip.height).min(lh);
    if left >= right || top >= bottom {
        return None;
    }
    let bytes = colour.to_be_bytes();
    let mut rows: Option<Range<u16>> = None;
    // Within 0..lw and 0..lh, which come from u16: the casts are exact.
    for y in pixels(top, bottom) {
        let cy = f32::from(y) + 0.5;
        if cy < clip.y || cy >= clip.y + clip.height {
            continue;
        }
        for x in pixels(left, right) {
            let cx = f32::from(x) + 0.5;
            if cx < clip.x || cx >= clip.x + clip.width {
                continue;
            }
            if distance_squared((cx, cy), a, b) > radius * radius {
                continue;
            }
            let (px, py) = panel.physical(x, y);
            let at = (usize::from(py) * stride + usize::from(px)) * 2;
            if let Some(pixel) = frame.get_mut(at..at + 2) {
                pixel.copy_from_slice(&bytes);
                rows = Some(match rows {
                    Some(r) => r.start.min(py)..r.end.max(py + 1),
                    None => py..py + 1,
                });
            }
        }
    }
    rows
}

/// The pixels whose centres may fall in `from..to` (both within a u16).
fn pixels(from: f32, to: f32) -> Range<u16> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "callers clamp both ends to 0..=u16::MAX"
    )]
    let (from, to) = (libm::floorf(from) as u16, libm::ceilf(to) as u16);
    from..to
}

/// Squared distance from `p` to the segment `a`-`b`.
fn distance_squared(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (ex, ey) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    ex * ex + ey * ey
}

/// Paints the stroke being drawn into the frame, over what Slint drew (t-430).
///
/// Slint redraws the whole box each time its path changes, which takes
/// tens of milliseconds on the board. The path is held for the whole
/// character ([`sync`](Self::sync)) and each new point is painted straight
/// into the frame ([`paint`](Self::paint)); the path only clears the box.
#[derive(Debug, Clone)]
pub struct InkOverlay {
    colour: u16,
    radius: f32,
    rect: Option<InkRect>,
    /// The turn the box was seen under: the box moves with it.
    turn: Option<Turn>,
    pending: Pending,
    character: u32,
}

impl InkOverlay {
    /// Paints in RGB565 `colour`, `radius` logical pixels around each point.
    pub fn new(colour: u16, radius: f32) -> Self {
        Self {
            colour,
            radius,
            rect: None,
            turn: None,
            pending: Pending::default(),
            character: 0,
        }
    }

    /// Records where the box is, in logical pixels.
    pub fn set_box(&mut self, rect: InkRect) {
        self.rect = Some(rect);
        self.turn = None;
    }

    /// Whether the UI's path must be updated now; if so, takes it as drawn.
    ///
    /// Held for the whole character while the overlay can paint it: pushing
    /// it makes Slint redraw the whole box. Pushed when `character` changed,
    /// to clear the box, and once lifted if the box was lost (a turn).
    pub fn sync(&mut self, ink: &Strokes, character: u32, drawing: bool) -> bool {
        let fresh = character != self.character;
        if fresh {
            self.character = character;
            self.pending.reset();
        }
        if !fresh && (drawing || self.rect.is_some()) {
            return false;
        }
        self.pending.commit(ink);
        true
    }

    /// Paints the points not in the path yet; returns the rows it changed.
    ///
    /// `redrawn` are the rows Slint drew this frame: over the box they erased
    /// the overlay, which is then painted again.
    pub fn paint(
        &mut self,
        ink: &Strokes,
        frame: &mut [u8],
        panel: Panel,
        redrawn: &[Range<u16>],
    ) -> Option<Range<u16>> {
        let rect = self.rect?;
        if *self.turn.get_or_insert(panel.turn) != panel.turn {
            self.rect = None;
            return None;
        }
        let rows = panel.rows(rect);
        if redrawn
            .iter()
            .any(|r| r.start < rows.end && rows.start < r.end)
        {
            self.pending.repaint();
        }
        let to = |p: Point| (rect.x + p.x * rect.width, rect.y + p.y * rect.height);
        let (colour, radius) = (self.colour, self.radius);
        let mut touched: Option<Range<u16>> = None;
        self.pending.take(ink, |a, b| {
            let painted = paint_segment(frame, panel, rect, to(a), to(b), radius, colour);
            touched = match (touched.take(), painted) {
                (Some(t), Some(p)) => Some(t.start.min(p.start)..t.end.max(p.end)),
                (t, p) => t.or(p),
            };
        });
        touched
    }
}

/// Which points of the current character are not painted yet.
///
/// Points are counted across strokes, in drawing order. Those before
/// `committed` are in the UI's own path; those before `painted` are already
/// in the frame.
#[derive(Debug, Default, Clone)]
pub(crate) struct Pending {
    committed: usize,
    painted: usize,
}

impl Pending {
    /// Marks every current point as drawn by the UI's own path.
    pub(crate) fn commit(&mut self, strokes: &Strokes) {
        self.committed = point_count(strokes);
        self.painted = self.painted.max(self.committed);
    }

    /// Hands out every uncommitted point again, after the UI redrew the box.
    pub(crate) fn repaint(&mut self) {
        self.painted = self.committed;
    }

    /// Forgets the character: its first point will be handed out again.
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Calls `segment` for each point not painted yet.
    ///
    /// A stroke's first point comes as a dot (`segment(p, p)`), each later
    /// one as the segment from the point before it.
    pub(crate) fn take(&mut self, strokes: &Strokes, mut segment: impl FnMut(Point, Point)) {
        let total = point_count(strokes);
        if total < self.painted.max(self.committed) {
            self.reset();
        }
        let mut seen = 0;
        for stroke in strokes.strokes() {
            let mut prev: Option<Point> = None;
            for &q in stroke {
                if seen >= self.painted {
                    segment(prev.unwrap_or(q), q);
                }
                prev = Some(q);
                seen += 1;
            }
        }
        self.painted = total;
    }
}

/// Points across all strokes.
fn point_count(strokes: &Strokes) -> usize {
    strokes.strokes().map(<[Point]>::len).sum()
}
