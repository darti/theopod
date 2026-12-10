//! The show index (ADR-0041) at the scale target of ADR-0022: its migration,
//! backfill steps and pages each fit a podcast request's budget on a cold
//! cache.
//!
//! Release only (`just test-catalogue-bounds`), like `scale_tests`.
use crate::{
    catalogue::*,
    listing,
    scale_tests::{REQUEST_COMMANDS, chill, fill},
    test_support::Image,
};
use std::eprintln;

fn within_budget(what: &str, image: &Image) {
    let s = image.disk.state();
    eprintln!("{what}: {} reads + {} writes", s.reads, s.writes);
    assert!(
        s.reads + s.writes <= REQUEST_COMMANDS,
        "{what}: {} reads + {} writes",
        s.reads,
        s.writes
    );
}

// Regression (t-289): opening a schema 4 card commits the empty index once.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_migrating_open_stays_within_the_io_budget() {
    let image = fill();
    image.reopen().drop_show_index();
    image.crash();
    image.disk.reset_counters();
    drop(image.reopen());
    within_budget("migrating open", &image);
}

// Regression (t-289): each backfill step (cold cache) is one bounded commit,
// at the start, middle and end of the catalogue.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_backfill_steps_stay_within_the_io_budget() {
    let image = fill();
    image.reopen().drop_show_index();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut steps = 0u32;
    loop {
        // Cold before the first steps and every 64th: chilling is slow.
        let cold = steps < 3 || steps.is_multiple_of(64);
        let mut cat = if cold { chill(&image) } else { image.reopen() };
        image.disk.reset_counters();
        let done = cat.index_shows(&mut scratch).unwrap();
        if cold {
            within_budget(&std::format!("backfill step {steps}"), &image);
        }
        steps += 1;
        if done {
            break;
        }
    }
    eprintln!("backfill: {steps} steps");
}

// Regression (t-289): a page of shows with their counts, and a page of one
// show's episodes, each fit a request (cold cache).
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_pages_stay_within_the_io_budget() {
    let image = fill();
    {
        // The fill spreads episodes over subscriptions 1..=50 it never follows.
        let mut cat = image.reopen();
        for n in 1..=50 {
            let id = cat
                .follow(&std::format!(
                    "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-{n:012}"
                ))
                .unwrap();
            assert_eq!(id, SubscriptionId(n));
        }
    }
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let shows = listing::shows(&mut cat, None).unwrap();
    assert!(shows.has_more);
    assert!(shows.rows.iter().all(|row| row.unplayed > 0));
    within_budget("show page", &image);
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let page = listing::episodes(&mut cat, SubscriptionId(1), None, &mut scratch).unwrap();
    within_budget("episode page", &image);
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let next = listing::episodes(&mut cat, SubscriptionId(1), page.resume, &mut scratch).unwrap();
    within_budget("next episode page", &image);
    assert!(!next.rows.is_empty());
}
