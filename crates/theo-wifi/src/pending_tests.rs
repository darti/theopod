use speculoos::prelude::*;

use super::*;
use crate::Language::{En, Fr};

#[test]
fn pending_same_as_stored_is_skipped() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(Fr);
    assert_that!(pending.take()).is_none();
}

#[test]
fn pending_last_choice_wins() {
    let mut pending = Pending::new(None);
    pending.choose(En);
    pending.choose(Fr);
    assert_that!(pending.take()).is_equal_to(Some(Fr));
}

#[test]
fn pending_take_empties() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    assert_that!(pending.take()).is_equal_to(Some(En));
    assert_that!(pending.take()).is_none();
}

// Regression (t-415): a write deferred while the flash is busy must come back
// after the user has chosen again, without overriding the newer choice.
#[test]
fn pending_restore_keeps_newer_choice() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    pending.take().unwrap();
    pending.restore();
    assert_that!(pending.take()).is_equal_to(Some(En));

    pending.choose(En);
    pending.take().unwrap();
    pending.choose(Fr);
    pending.restore();
    // Back to the stored value: nothing to write, the deferred En is stale.
    assert_that!(pending.take()).is_none();

    let mut pending = Pending::new(None);
    pending.choose(En);
    pending.take().unwrap();
    pending.choose(Fr);
    pending.restore();
    assert_that!(pending.take()).is_equal_to(Some(Fr));
}

#[test]
fn pending_written_then_same_choice_is_skipped() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    let taken = pending.take().unwrap();
    pending.written(taken);
    pending.choose(En);
    assert_that!(pending.take()).is_none();
    pending.choose(Fr);
    assert_that!(pending.take()).is_equal_to(Some(Fr));
}

// Regression (t-415): a choice made while its predecessor is being written
// must be written again once that write lands.
#[test]
fn pending_choice_during_write_is_queued_again() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    pending.take();
    pending.choose(Fr);
    pending.written(En);
    assert_that!(pending.take()).is_equal_to(Some(Fr));
}

#[test]
fn pending_same_choice_during_write_is_not_rewritten() {
    let mut pending = Pending::new(None);
    pending.choose(En);
    pending.take();
    pending.choose(En);
    pending.written(En);
    assert_that!(pending.take()).is_none();
}

// Regression (t-415): an erased record must get the shown language back.
#[test]
fn pending_forget_stored_requeues_shown_language() {
    let mut pending = Pending::new(Some(Fr));
    pending.forget_stored();
    assert_that!(pending.take()).is_equal_to(Some(Fr));

    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    pending.take();
    pending.written(En);
    pending.forget_stored();
    assert_that!(pending.take()).is_equal_to(Some(En));
}

#[test]
fn pending_peek_leaves_value() {
    let mut pending = Pending::new(Some(Fr));
    pending.choose(En);
    assert_that!(pending.peek()).is_equal_to(Some(En));
    assert_that!(pending.take()).is_equal_to(Some(En));
}
