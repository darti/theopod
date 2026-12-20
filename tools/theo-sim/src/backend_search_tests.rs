use super::super::{Backend, Scenario};
use super::{FEED_REBELLE, SEARCH_SECONDS};
use speculoos::prelude::*;
use std::time::Duration;
use theo_podcasts::search::Phase;

fn run(b: &mut Backend, seconds: u64) {
    b.tick(Duration::from_secs(seconds));
}

/// Searches `query` and waits for its answer.
fn ask(b: &mut Backend, query: &str) -> Vec<theo_podcasts::search::Answer> {
    b.search(query);
    run(b, SEARCH_SECONDS + 1);
    b.take_search_answers()
}

#[test]
fn search_tickets_grow_with_each_query() {
    let mut b = Backend::new(Scenario::Normal);
    let first = b.search("odys");
    let second = b.search("zzz");
    assert_that!(second).is_greater_than(first);
}

#[test]
fn search_answers_after_a_delay_not_at_once() {
    let mut b = Backend::new(Scenario::Normal);
    b.search("odys");
    assert_that!(b.take_search_answers().len()).is_equal_to(0);
    run(&mut b, SEARCH_SECONDS);
    assert_that!(b.take_search_answers().len()).is_equal_to(1);
    assert_that!(b.take_search_answers().len()).is_equal_to(0);
}

#[test]
fn search_odys_has_three_hits_one_followed() {
    let mut b = Backend::new(Scenario::Normal);
    let answers = ask(&mut b, "odys");
    let hits = answers[0].outcome.clone().expect("hits");
    assert_that!(hits.len()).is_equal_to(3);
    assert_that!(hits.iter().filter(|h| h.followed).count()).is_equal_to(1);
}

#[test]
fn search_is_trimmed_and_case_insensitive() {
    let mut b = Backend::new(Scenario::Normal);
    let answers = ask(&mut b, "  ODYS ");
    assert_that!(answers[0].outcome.clone().expect("hits").len()).is_equal_to(3);
}

#[test]
fn search_zzz_is_empty_offline_and_panne_fail() {
    let mut b = Backend::new(Scenario::Normal);
    assert_that!(ask(&mut b, "zzz")[0].outcome.clone().expect("hits").len()).is_equal_to(0);
    assert_that!(ask(&mut b, "offline")[0].outcome.clone().err()).is_equal_to(Some(Phase::Offline));
    assert_that!(ask(&mut b, "panne")[0].outcome.clone().err()).is_equal_to(Some(Phase::Failed));
    assert_that!(ask(&mut b, "heure")[0].outcome.clone().err()).is_equal_to(Some(Phase::NoTime));
}

#[test]
fn search_lent_never_answers() {
    let mut b = Backend::new(Scenario::Normal);
    b.search("lent");
    run(&mut b, 600);
    assert_that!(b.take_search_answers().len()).is_equal_to(0);
}

#[test]
fn follow_adds_one_show_and_is_idempotent_by_feed() {
    let mut b = Backend::new(Scenario::Normal);
    let before = b.shows().len();
    let hits = ask(&mut b, "odys")[0].outcome.clone().expect("hits");
    let open = hits.iter().find(|h| !h.followed).expect("a followable hit");
    assert_that!(b.follow_feed(&open.feed)).is_true();
    assert_that!(b.follow_feed(&open.feed)).is_true();
    assert_that!(b.shows().len()).is_equal_to(before + 1);
    let title = open.title.as_str();
    assert_that!(b.shows().iter().any(|s| s.title == title)).is_true();
}

#[test]
fn follow_of_an_already_followed_hit_adds_nothing() {
    let mut b = Backend::new(Scenario::Normal);
    let before = b.shows().len();
    let hits = ask(&mut b, "odys")[0].outcome.clone().expect("hits");
    let done = hits.iter().find(|h| h.followed).expect("a followed hit");
    assert_that!(b.follow_feed(&done.feed)).is_true();
    assert_that!(b.shows().len()).is_equal_to(before);
}

#[test]
fn followed_feed_shows_followed_in_later_answers() {
    let mut b = Backend::new(Scenario::Normal);
    let hits = ask(&mut b, "odys")[0].outcome.clone().expect("hits");
    let open = hits.iter().find(|h| !h.followed).expect("a followable hit");
    b.follow_feed(&open.feed);
    let hits = ask(&mut b, "odys")[0].outcome.clone().expect("hits");
    assert_that!(hits.iter().filter(|h| h.followed).count()).is_equal_to(2);
}

#[test]
fn follow_can_fail_and_adds_nothing() {
    let mut b = Backend::new(Scenario::Normal);
    let before = b.shows().len();
    assert_that!(b.follow_feed(FEED_REBELLE)).is_false();
    assert_that!(b.shows().len()).is_equal_to(before);
}
