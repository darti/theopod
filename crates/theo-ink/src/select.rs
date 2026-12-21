//! Ranks a raster's scores into three candidate characters.

use crate::position::{DOT_SIZE, SMALL_SIZE, bar_by_slant, max_side, resolve};
use crate::strokes::Strokes;
use crate::{CLASS_COUNT, Class, Mode, Scores};
use core::cmp::Ordering;

/// Number of candidates offered for one character.
const SLOTS: usize = 3;

/// The three characters offered for one handwritten character.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidates {
    /// Best first, all distinct.
    pub best: [&'static str; SLOTS],
}

/// Orders two scores high first, NaN last.
fn by_score(a: f32, b: f32) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => b.total_cmp(&a),
    }
}

/// Ranks `mode`'s classes and resolves the best three characters.
pub fn select(scores: &Scores, mode: Mode, strokes: &Strokes) -> Candidates {
    let classes = mode.classes();
    let mut ranked = [Class::A; CLASS_COUNT];
    let ranked = &mut ranked[..classes.len()];
    ranked.copy_from_slice(classes);
    let score = |c: Class| scores.get(c.index()).copied().unwrap_or(f32::NAN);
    ranked.sort_unstable_by(|a, b| by_score(score(*a), score(*b)).then(a.index().cmp(&b.index())));

    let side = max_side(strokes);
    if mode == Mode::Symbols {
        let best = ranked.first().copied();
        let forced = if side < DOT_SIZE {
            Some(Class::Dot)
        } else if side < SMALL_SIZE && matches!(best, Some(Class::LParen | Class::RParen)) {
            // A curved comma or apostrophe looks like a small parenthesis.
            Some(Class::Tick)
        } else if matches!(
            best,
            Some(Class::Bar | Class::Slash | Class::Backslash | Class::Tick)
        ) {
            Some(if side < SMALL_SIZE {
                Class::Tick
            } else {
                bar_by_slant(strokes)
            })
        } else {
            None
        };
        if let Some(forced) = forced
            && let Some(at) = ranked.iter().position(|c| *c == forced)
        {
            ranked[..=at].rotate_right(1);
        }
    }

    let mut best = [""; SLOTS];
    let mut filled = 0;
    let mut push = |s: &'static str| {
        if filled < SLOTS && !s.is_empty() && !best[..filled].contains(&s) {
            best[filled] = s;
            filled += 1;
        }
    };
    if let Some(&top) = ranked.first() {
        push(resolve(top, strokes));
        top.members().iter().for_each(|m| push(m));
    }
    ranked
        .iter()
        .skip(1)
        .filter(|c| !score(**c).is_nan())
        .for_each(|c| push(resolve(*c, strokes)));
    Candidates { best }
}

/// Returns the best character for `target`'s mode, empty if none types it.
///
/// The `ink-confusions` image shows it, as the writer's mode would (t-457).
pub fn recognised(scores: &Scores, target: &str, strokes: &Strokes) -> &'static str {
    Mode::of(target).map_or("", |mode| select(scores, mode, strokes).best[0])
}
