use crate::select::select;
use crate::strokes::{Point, Strokes};
use crate::{CLASS_COUNT, Class, Mode, Scores};
use speculoos::prelude::*;

fn line(points: &[(f32, f32)]) -> Strokes {
    let mut s = Strokes::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        let q = Point { x, y };
        if i == 0 {
            s.down(q, 0)
        } else {
            s.moved(q, i as u64)
        }
    }
    s.up();
    s
}

fn scores(ranked: &[Class]) -> Scores {
    let mut s = [0.0; CLASS_COUNT];
    for (i, c) in ranked.iter().enumerate() {
        s[c.index()] = 1.0 - i as f32 * 0.1;
    }
    s
}

fn big() -> Strokes {
    line(&[(0.2, 0.2), (0.8, 0.8)])
}

#[test]
fn select_best_outside_mode_is_skipped() {
    let c = select(
        &scores(&[Class::D7, Class::A, Class::B]),
        Mode::Letters,
        &big(),
    );
    assert_that!(c.best[0]).is_equal_to("a");
    assert_that!(c.best[1]).is_equal_to("b");
}

#[test]
fn select_returns_three_distinct() {
    let c = select(&scores(&[Class::D1]), Mode::Digits, &big());
    assert_that!(c.best[0]).is_equal_to("1");
    assert_that!(c.best[1] != c.best[0] && c.best[2] != c.best[0] && c.best[1] != c.best[2])
        .is_true();
    // Ties at zero rank by index.
    assert_that!(c.best[1]).is_equal_to("0");
    assert_that!(c.best[2]).is_equal_to("2");
}

#[test]
fn select_nan_scores_rank_last() {
    let mut s = [0.0; CLASS_COUNT];
    s[Class::A.index()] = f32::NAN;
    s[Class::B.index()] = 0.5;
    let c = select(&s, Mode::Letters, &big());
    assert_that!(c.best[0]).is_equal_to("b");
    assert_that!(c.best.contains(&"a")).is_false();
}

#[test]
fn select_tick_offers_siblings() {
    // Small, high, upright: resolves to an apostrophe, then its siblings.
    let tick = line(&[(0.5, 0.2), (0.5, 0.35)]);
    let c = select(&scores(&[Class::Tick, Class::Bar]), Mode::Symbols, &tick);
    assert_that!(c.best).is_equal_to(["'", "`", ","]);
}

// Regression (t-401): a tiny mark is a dot in symbols, whatever the model says.
#[test]
fn select_tiny_mark_is_dot_in_symbols() {
    let dot = line(&[(0.5, 0.5), (0.53, 0.52)]);
    let c = select(&scores(&[Class::Bang, Class::Colon]), Mode::Symbols, &dot);
    assert_that!(c.best[0]).is_equal_to(".");
    assert_that!(c.best[1]).is_equal_to("!");
}

#[test]
fn select_small_bar_is_tick() {
    let small = line(&[(0.5, 0.2), (0.5, 0.4)]);
    let c = select(&scores(&[Class::Bar]), Mode::Symbols, &small);
    assert_that!(c.best[0]).is_equal_to("'");
}

#[test]
fn select_tall_tick_is_bar_by_slant() {
    let upright = line(&[(0.5, 0.1), (0.52, 0.9)]);
    let back = line(&[(0.2, 0.1), (0.8, 0.9)]);
    let fwd = line(&[(0.8, 0.1), (0.2, 0.9)]);
    let fwd_up = line(&[(0.2, 0.9), (0.8, 0.1)]);
    for (s, want) in [(upright, "|"), (back, "\\"), (fwd, "/"), (fwd_up, "/")] {
        let c = select(&scores(&[Class::Tick]), Mode::Symbols, &s);
        assert_that!(c.best[0]).is_equal_to(want);
    }
}

#[test]
fn select_tiny_mark_in_letters_uses_model() {
    let dot = line(&[(0.5, 0.5), (0.53, 0.52)]);
    let c = select(&scores(&[Class::I]), Mode::Letters, &dot);
    assert_that!(c.best[0]).is_equal_to("i");
}

#[test]
fn select_small_paren_is_tick() {
    // Regression (t-406): a curved comma or apostrophe ranked as `)` or `(`
    // skipped the tick rule (7 + 7 of 1560 held-out UJI characters).
    let comma = line(&[(0.5, 0.7), (0.53, 0.75), (0.5, 0.85)]);
    let quote = line(&[(0.5, 0.15), (0.47, 0.22), (0.5, 0.3)]);
    for (s, best, want) in [(comma, Class::RParen, ","), (quote, Class::LParen, "'")] {
        let c = select(&scores(&[best, Class::Tick]), Mode::Symbols, &s);
        assert_that!(c.best[0]).is_equal_to(want);
    }
}

#[test]
fn select_tall_paren_stays_paren() {
    let paren = line(&[(0.5, 0.1), (0.4, 0.5), (0.5, 0.9)]);
    let c = select(
        &scores(&[Class::LParen, Class::Tick]),
        Mode::Symbols,
        &paren,
    );
    assert_that!(c.best[0]).is_equal_to("(");
}

#[test]
fn recognised_ranks_only_the_target_mode() {
    // A digit 1 outranks the l, but the writer was asked for a letter.
    let s = scores(&[Class::D1, Class::L, Class::I]);
    assert_that!(crate::select::recognised(&s, "l", &big())).is_equal_to("l");
    assert_that!(crate::select::recognised(&s, "4", &big())).is_equal_to("1");
}

#[test]
fn recognised_of_an_unknown_target_is_empty() {
    let s = scores(&[Class::L]);
    assert_that!(crate::select::recognised(&s, "É", &big())).is_equal_to("");
}
