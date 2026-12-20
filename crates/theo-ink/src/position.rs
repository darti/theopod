//! Size and position rules that split merged classes.

use crate::Class;
use crate::strokes::{Point, Strokes};

/// Box height of the writing baseline; a dash below it is an underscore.
pub(crate) const BASELINE: f32 = 0.75;
/// Largest bbox side (box units) of a mark taken as a dot in symbols.
pub(crate) const DOT_SIZE: f32 = 0.06;
/// Largest bbox side (box units) of a tick rather than a bar.
pub(crate) const SMALL_SIZE: f32 = 0.3;
/// Bbox centre height below which a tick is a comma.
const COMMA_LINE: f32 = 0.6;
/// Fraction of the side a tick must travel right and down to be a backquote.
const BACKQUOTE_TRAVEL: f32 = 0.1;
/// Horizontal travel, as a fraction of the vertical one, of an upright bar.
const UPRIGHT_SLANT: f32 = 0.3;

/// Returns the larger side of the strokes' bounding box, 0 without ink.
pub(crate) fn max_side(strokes: &Strokes) -> f32 {
    strokes
        .bounds()
        .map_or(0.0, |(lo, hi)| (hi.x - lo.x).max(hi.y - lo.y))
}

/// Returns the first and last recorded points.
fn ends(strokes: &Strokes) -> Option<(Point, Point)> {
    let first = *strokes.strokes().next()?.first()?;
    let last = *strokes.strokes().last()?.last()?;
    Some((first, last))
}

/// Picks the bar matching the overall slant of a tall mark.
pub(crate) fn bar_by_slant(strokes: &Strokes) -> Class {
    let Some((start, end)) = ends(strokes) else {
        return Class::Bar;
    };
    let (mut dx, mut dy) = (end.x - start.x, end.y - start.y);
    if dy < 0.0 {
        (dx, dy) = (-dx, -dy);
    }
    if dx.abs() < UPRIGHT_SLANT * dy {
        Class::Bar
    } else if dx > 0.0 {
        Class::Backslash
    } else {
        Class::Slash
    }
}

/// Returns the character a class stands for, given where and how it was drawn.
pub(crate) fn resolve(class: Class, strokes: &Strokes) -> &'static str {
    let bounds = strokes.bounds();
    let centre_y = bounds.map_or(0.0, |(lo, hi)| (lo.y + hi.y) / 2.0);
    match class {
        Class::Dot => ".",
        Class::Tick => {
            let side = max_side(strokes);
            let travel = BACKQUOTE_TRAVEL * side;
            if centre_y > COMMA_LINE {
                ","
            } else if ends(strokes).is_some_and(|(s, e)| e.x - s.x > travel && e.y - s.y > travel) {
                "`"
            } else {
                "'"
            }
        }
        Class::Dash if centre_y > BASELINE => "_",
        Class::Dash => "-",
        other => other.members().first().copied().unwrap_or(""),
    }
}
