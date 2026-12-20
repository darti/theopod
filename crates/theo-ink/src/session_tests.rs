use crate::session::{Control, Edit, InkSession, ShiftState};
use crate::strokes::Point;
use crate::{CLASS_COUNT, Class, Mode, Raster, Scores};
use speculoos::prelude::*;
use std::vec;
use std::vec::Vec;

fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Classifier ranking A, D, O first, then digits 7, 1, 2.
fn fake(_: &Raster) -> Scores {
    let mut s = [0.0; CLASS_COUNT];
    for (i, c) in [
        Class::A,
        Class::D,
        Class::O,
        Class::D7,
        Class::D1,
        Class::D2,
    ]
    .iter()
    .enumerate()
    {
        s[c.index()] = 1.0 - i as f32 * 0.1;
    }
    s
}

type Session = InkSession<fn(&Raster) -> Scores>;

fn session() -> Session {
    let mut s: Session = InkSession::new(fake);
    s.set_box(200.0, 100.0);
    s
}

fn write(s: &mut Session, t: u64) {
    s.down(p(0.2, 0.2), t);
    s.moved(p(0.8, 0.8), t + 10);
    s.up(t + 20);
}

fn recognise(s: &mut Session, t: u64, edits: &mut Vec<Edit>) {
    write(s, t);
    assert_that!(s.poll(t + 1_000, &mut |e| {
        edits.push(e);
        true
    }))
    .is_true();
}

fn control(s: &mut Session, c: Control, t: u64) -> Vec<Edit> {
    let mut edits = Vec::new();
    s.control(c, t, &mut |e| {
        edits.push(e);
        true
    });
    edits
}

// Regression (t-402): a mode tap types the pending character before switching.
#[test]
fn session_mode_tap_flushes_pending_first() {
    let mut s = session();
    write(&mut s, 0);
    let edits = control(&mut s, Control::Mode(Mode::Digits), 100);
    assert_that!(edits).is_equal_to(vec![Edit::Key("a")]);
    assert_that!(s.mode()).is_equal_to(Mode::Digits);
}

// Regression (t-402): ⇧ applies to the next character, not the pending one.
#[test]
fn session_shift_tap_flushes_pending_first() {
    let mut s = session();
    write(&mut s, 0);
    let edits = control(&mut s, Control::Shift, 100);
    assert_that!(edits).is_equal_to(vec![Edit::Key("a")]);
    assert_that!(s.shift()).is_equal_to(ShiftState::Once);
}

// Regression (t-402): erase removes the pending character, not the one before.
#[test]
fn session_erase_tap_flushes_pending_first() {
    let mut s = session();
    write(&mut s, 0);
    let edits = control(&mut s, Control::Erase, 100);
    assert_that!(edits).is_equal_to(vec![Edit::Key("a"), Edit::Erase]);
}

// Regression (t-402): ✓ never loses the last written character.
#[test]
fn session_accept_flushes_then_accepts() {
    let mut s = session();
    write(&mut s, 0);
    let edits = control(&mut s, Control::Accept, 100);
    assert_that!(edits).is_equal_to(vec![Edit::Key("a"), Edit::Accept]);
}

#[test]
fn session_cancel_discards_pending() {
    let mut s = session();
    write(&mut s, 0);
    let edits = control(&mut s, Control::Cancel, 100);
    assert_that!(edits).is_equal_to(vec![Edit::Cancel]);
    assert_that!(s.poll(5_000, &mut |_| true)).is_false();
}

#[test]
fn session_accept_clears_strokes_and_candidates() {
    let mut s = session();
    let mut edits = Vec::new();
    recognise(&mut s, 0, &mut edits);
    assert_that!(s.candidates().len()).is_equal_to(3);
    control(&mut s, Control::Accept, 2_000);
    assert_that!(s.candidates().is_empty()).is_true();
    assert_that!(s.last_strokes().is_empty()).is_true();
    assert_that!(s.path()).is_equal_to("");
}

// Regression (t-402): a candidate replaces the character typed for it.
#[test]
fn session_candidate_tap_erases_then_types() {
    let mut s = session();
    let mut edits = Vec::new();
    recognise(&mut s, 0, &mut edits);
    assert_that!(s.candidates()).is_equal_to(&["a", "d", "o"][..]);
    let edits = control(&mut s, Control::Candidate(1), 2_000);
    assert_that!(edits).is_equal_to(vec![Edit::Erase, Edit::Key("d")]);
    assert_that!(s.candidates().is_empty()).is_true();
}

// Regression (t-402): after a space, a candidate would erase the space.
#[test]
fn session_candidate_after_space_is_noop() {
    let mut s = session();
    let mut edits = Vec::new();
    recognise(&mut s, 0, &mut edits);
    assert_that!(control(&mut s, Control::Space, 2_000)).is_equal_to(vec![Edit::Key(" ")]);
    assert_that!(control(&mut s, Control::Candidate(1), 2_100)).is_empty();
}

// Regression (t-402): a key the full field dropped has nothing to replace.
#[test]
fn session_candidate_after_dropped_key_is_noop() {
    let mut s = session();
    write(&mut s, 0);
    assert_that!(s.poll(1_000, &mut |_| false)).is_true();
    assert_that!(s.candidates().is_empty()).is_true();
    assert_that!(control(&mut s, Control::Candidate(1), 2_000)).is_empty();
}

#[test]
fn session_candidate_out_of_range_is_noop() {
    let mut s = session();
    let mut edits = Vec::new();
    recognise(&mut s, 0, &mut edits);
    assert_that!(control(&mut s, Control::Candidate(3), 2_000)).is_empty();
    assert_that!(s.candidates().len()).is_equal_to(3);
}

// Regression (t-402): replacing an uppercase letter keeps it uppercase.
#[test]
fn session_candidate_keeps_uppercase() {
    let mut s = session();
    control(&mut s, Control::Shift, 0);
    let mut edits = Vec::new();
    recognise(&mut s, 1_000, &mut edits);
    assert_that!(edits).is_equal_to(vec![Edit::Upper('A')]);
    let edits = control(&mut s, Control::Candidate(2), 3_000);
    assert_that!(edits).is_equal_to(vec![Edit::Erase, Edit::Upper('O')]);
}

#[test]
fn session_shift_once_uppercases_next_letter_only() {
    let mut s = session();
    control(&mut s, Control::Shift, 0);
    let mut edits = Vec::new();
    recognise(&mut s, 1_000, &mut edits);
    recognise(&mut s, 3_000, &mut edits);
    assert_that!(edits).is_equal_to(vec![Edit::Upper('A'), Edit::Key("a")]);
    assert_that!(s.shift()).is_equal_to(ShiftState::Off);
}

#[test]
fn session_shift_double_tap_locks() {
    let mut s = session();
    control(&mut s, Control::Shift, 0);
    control(&mut s, Control::Shift, 399);
    assert_that!(s.shift()).is_equal_to(ShiftState::Locked);
    let mut edits = Vec::new();
    recognise(&mut s, 1_000, &mut edits);
    recognise(&mut s, 3_000, &mut edits);
    assert_that!(edits).is_equal_to(vec![Edit::Upper('A'), Edit::Upper('A')]);
    control(&mut s, Control::Shift, 5_000);
    assert_that!(s.shift()).is_equal_to(ShiftState::Off);
}

#[test]
fn session_shift_slow_second_tap_turns_off() {
    let mut s = session();
    control(&mut s, Control::Shift, 0);
    control(&mut s, Control::Shift, 400);
    assert_that!(s.shift()).is_equal_to(ShiftState::Off);
}

#[test]
fn session_shift_ignored_for_digits() {
    let mut s = session();
    control(&mut s, Control::Mode(Mode::Digits), 0);
    control(&mut s, Control::Shift, 10);
    let mut edits = Vec::new();
    recognise(&mut s, 1_000, &mut edits);
    assert_that!(edits).is_equal_to(vec![Edit::Key("7")]);
    assert_that!(s.shift()).is_equal_to(ShiftState::Once);
}

#[test]
fn session_erase_held_emits_clear() {
    let mut s = session();
    assert_that!(control(&mut s, Control::EraseHeld, 0)).is_equal_to(vec![Edit::Clear]);
}

#[test]
fn session_down_hides_candidates() {
    let mut s = session();
    let mut edits = Vec::new();
    recognise(&mut s, 0, &mut edits);
    s.down(p(0.5, 0.5), 2_000);
    assert_that!(s.candidates().is_empty()).is_true();
}

#[test]
fn session_idle_clear_drops_pending() {
    let mut s = session();
    write(&mut s, 0);
    assert_that!(control(&mut s, Control::IdleClear, 100)).is_empty();
    assert_that!(s.poll(5_000, &mut |_| true)).is_false();
    assert_that!(s.path()).is_equal_to("");
}

#[test]
fn control_from_raw_maps_every_kind() {
    let cases = [
        ((0, 1), Control::Mode(Mode::Digits)),
        ((1, 0), Control::Shift),
        ((2, 0), Control::Space),
        ((3, 0), Control::Erase),
        ((4, 0), Control::EraseHeld),
        ((5, 0), Control::Accept),
        ((6, 0), Control::Cancel),
        ((7, 2), Control::Candidate(2)),
        ((8, 0), Control::IdleClear),
    ];
    for ((kind, arg), want) in cases {
        assert_that!(Control::from_raw(kind, arg)).is_equal_to(Some(want));
    }
}

#[test]
fn control_from_raw_rejects_unknown() {
    for (kind, arg) in [(-1, 0), (9, 0), (0, 3), (0, -1), (7, -1)] {
        assert_that!(Control::from_raw(kind, arg)).is_none();
    }
}

#[test]
fn shift_state_to_raw() {
    assert_that!([ShiftState::Off, ShiftState::Once, ShiftState::Locked].map(ShiftState::to_raw))
        .is_equal_to([0, 1, 2]);
}

#[test]
fn session_is_pending_from_first_stroke_until_recognised() {
    let mut s = session();
    assert_that!(s.is_pending()).is_false();

    write(&mut s, 0);
    assert_that!(s.is_pending()).is_true();

    let mut edits = Vec::new();
    s.poll(1_000, &mut |e| {
        edits.push(e);
        true
    });
    assert_that!(s.is_pending()).is_false();
}

#[test]
fn session_is_pending_false_after_cancel() {
    let mut s = session();
    write(&mut s, 0);
    control(&mut s, Control::Cancel, 30);

    assert_that!(s.is_pending()).is_false();
}

#[test]
fn raster_without_ink_is_none() {
    assert_that!(session().raster()).is_none();
}

#[test]
fn raster_is_the_one_poll_classifies() {
    let seen = std::cell::Cell::new(None);
    let mut s = InkSession::new(|r: &Raster| {
        seen.set(Some(*r));
        fake(r)
    });
    s.down(p(0.2, 0.2), 0);
    s.moved(p(0.8, 0.9), 10);
    s.up(20);
    let raster = s.raster();

    assert_that!(s.poll(700, &mut |_| true)).is_true();
    assert_that!(raster).is_some();
    assert_that!(seen.get()).is_equal_to(raster);
}
