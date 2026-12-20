//! Strokes to a 28x28 anti-aliased raster, the model's input.

use crate::classes::{RASTER, Raster};
use crate::strokes::{Point, Strokes};

/// Pen radius in raster pixels.
pub const STROKE_RADIUS: f32 = 1.0;

/// Most arc-length samples per stroke, on top of its recorded points.
pub const MAX_SAMPLES: f32 = 256.0;

/// Side of the box the character is scaled into.
const FIT: f32 = 20.0;

/// Smallest extent, in box units, scaled up to `FIT`: smaller marks keep
/// their size relative to the writing box, so a comma stays small.
const MIN_SIDE: f32 = 0.3;

/// Centre of the raster, in pixel coordinates.
const CENTRE: f32 = RASTER as f32 / 2.0;

/// Draws `strokes` scaled to fit 20x20, aspect kept, centred in 28x28.
///
/// A character smaller than `MIN_SIDE` of the box is scaled as if it were
/// `MIN_SIDE`, so it stays smaller than a letter.
pub fn rasterise(strokes: &Strokes) -> Raster {
    let mut raster = [0; RASTER * RASTER];
    let Some((lo, hi)) = strokes.bounds() else {
        return raster;
    };
    let side = (hi.x - lo.x).max(hi.y - lo.y);
    let scale = if side > 0.0 {
        FIT / side.max(MIN_SIDE)
    } else {
        0.0
    };
    let mid = Point {
        x: (lo.x + hi.x) / 2.0,
        y: (lo.y + hi.y) / 2.0,
    };
    let to_px = |q: Point| {
        (
            (q.x - mid.x) * scale + CENTRE,
            (q.y - mid.y) * scale + CENTRE,
        )
    };
    for stroke in strokes.strokes() {
        let length: f32 = segments(stroke).map(|(a, b)| distance(a, b)).sum();
        let step = (side / 64.0).max(length / MAX_SAMPLES).max(1e-3);
        let mut next = 0.0;
        let mut walked = 0.0;
        for &q in stroke {
            stamp(&mut raster, to_px(q));
        }
        for (a, b) in segments(stroke) {
            let d = distance(a, b);
            while next <= walked + d {
                let t = if d > 0.0 { (next - walked) / d } else { 0.0 };
                stamp(
                    &mut raster,
                    to_px(Point {
                        x: a.x + (b.x - a.x) * t,
                        y: a.y + (b.y - a.y) * t,
                    }),
                );
                next += step;
            }
            walked += d;
        }
    }
    raster
}

fn segments(stroke: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    stroke.windows(2).filter_map(|w| match w {
        [a, b] => Some((*a, *b)),
        _ => None,
    })
}

fn distance(a: Point, b: Point) -> f32 {
    libm::hypotf(b.x - a.x, b.y - a.y)
}

/// Inks an anti-aliased disc of `STROKE_RADIUS` centred at `(x, y)` pixels.
fn stamp(raster: &mut Raster, (x, y): (f32, f32)) {
    let reach = STROKE_RADIUS + 0.5;
    let range = |c: f32| {
        let lo = libm::floorf(c - reach).max(0.0) as usize;
        let hi = (libm::floorf(c + reach).max(0.0) as usize).min(RASTER - 1);
        lo..=hi
    };
    for row in range(y) {
        for col in range(x) {
            let d = libm::hypotf(col as f32 + 0.5 - x, row as f32 + 0.5 - y);
            let cover = (STROKE_RADIUS + 0.5 - d).clamp(0.0, 1.0);
            let value = libm::roundf(cover * 255.0) as u8;
            if let Some(pixel) = raster.get_mut(row * RASTER + col) {
                *pixel = (*pixel).max(value);
            }
        }
    }
}

/// FNV-1a 64-bit hash, used to compare rasters across host and board.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A fixed two-stroke character ("t"), hashed by the board bench.
pub fn bench_strokes() -> Strokes {
    let mut s = Strokes::new();
    let mut draw = |points: &[(f32, f32)], t0: u64| {
        for (i, &(x, y)) in points.iter().enumerate() {
            let p = Point { x, y };
            let now = t0 + i as u64 * 10;
            if i == 0 {
                s.down(p, now)
            } else {
                s.moved(p, now)
            }
        }
        s.up();
    };
    draw(
        &[
            (0.45, 0.1),
            (0.45, 0.5),
            (0.47, 0.8),
            (0.55, 0.9),
            (0.65, 0.85),
        ],
        0,
    );
    draw(&[(0.25, 0.35), (0.45, 0.34), (0.7, 0.33)], 200);
    s
}
