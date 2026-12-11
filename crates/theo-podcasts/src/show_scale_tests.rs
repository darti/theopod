//! The show index (ADR-0041) at the scale target of ADR-0022: its migration,
//! backfill steps and pages each fit a podcast request's budget on a cold
//! cache.
//!
//! Release only (`just test-catalogue-bounds`), like `scale_tests`.
use crate::{
    catalogue::*,
    listing,
    scale_tests::{REQUEST_COMMANDS, chill, fill, fill_dated},
    test_support::Image,
};
use redb::{ReadableDatabase, ReadableTableMetadata};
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

// Regression (t-286): opening a schema 5 card leaves its old index to the
// backfill (deleting it here took 600 commands), in one bounded commit.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_migrating_open_from_schema_5_stays_within_the_io_budget() {
    let image = fill();
    image.reopen().drop_read_flags();
    image.crash();
    image.disk.reset_counters();
    drop(image.reopen());
    within_budget("migrating open from schema 5", &image);
}

/// Run the whole backfill, checking every step on a cold cache at the start
/// and every 64th.
fn backfill_within_budget(image: &Image, what: &str) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut steps = 0u32;
    loop {
        // Cold before the first steps and every 64th: chilling is slow.
        let cold = steps < 3 || steps.is_multiple_of(64);
        let mut cat = if cold { chill(image) } else { image.reopen() };
        image.disk.reset_counters();
        let done = cat.index_shows(&mut scratch).unwrap();
        if cold {
            within_budget(&std::format!("{what} step {steps}"), image);
        }
        steps += 1;
        if done {
            break;
        }
    }
    eprintln!("{what}: {steps} steps");
    // The index is whole: one entry per episode, the old one gone.
    let cat = image.reopen();
    let tx = cat.db.begin_read().unwrap();
    let index = tx.open_table(crate::tables::SHOW_INDEX).unwrap();
    let episodes = tx.open_table(crate::tables::EPISODES).unwrap();
    assert_eq!(index.len().unwrap(), episodes.len().unwrap(), "{what}");
    assert!(tx.open_table(crate::tables::LEGACY_SHOW_EPISODES).is_err());
}

// Regression (t-289, t-286): each backfill step (cold cache) is one bounded
// commit, at the start, middle and end of the catalogue, shows spanning
// years.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_backfill_steps_stay_within_the_io_budget() {
    let image = fill_dated(50);
    image.reopen().drop_show_index();
    backfill_within_budget(&image, "backfill");
}

// Regression (t-286): from schema 5, the drain steps then the rebuild steps
// each fit a request.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_drain_and_rebuild_steps_stay_within_the_io_budget() {
    let image = fill_dated(50);
    image.reopen().drop_read_flags();
    backfill_within_budget(&image, "drain and rebuild");
}

// Regression (t-286): a show's periods are counted from its keys; with the
// whole scale target in one show (520 commands in one read), each page fits
// a request (cold cache).
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_periods_of_the_largest_show_stay_within_the_io_budget() {
    let image = fill_dated(1);
    let mut all = listing::Periods::default();
    let mut before = None;
    let mut pages = 0;
    loop {
        let mut cat = chill(&image);
        image.disk.reset_counters();
        let page = listing::period_page(&mut cat, SubscriptionId(1), before).unwrap();
        within_budget(
            &std::format!("periods of 5,000 episodes, page {pages}"),
            &image,
        );
        all.add(&page);
        pages += 1;
        before = page.resume;
        if before.is_none() {
            break;
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(all.years.len(), 14);
    let total: u32 = all.years.iter().map(|row| row.episodes).sum();
    assert_eq!(total, 5_000);
}

// Regression (t-289): a page of shows with their counts, and a page of one
// show's episodes, each fit a request (cold cache).
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn show_index_pages_stay_within_the_io_budget() {
    let image = fill_dated(50);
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
    let page = listing::episodes(&mut cat, SubscriptionId(1), None, None, &mut scratch).unwrap();
    within_budget("episode page", &image);
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let next =
        listing::episodes(&mut cat, SubscriptionId(1), None, page.resume, &mut scratch).unwrap();
    within_budget("next episode page", &image);
    assert!(!next.rows.is_empty());
    // Regression (t-286): a show's years and months, then a month's page.
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let periods = listing::periods(&mut cat, SubscriptionId(1), None, None).unwrap();
    within_budget("periods", &image);
    assert!(periods.years.len() > 10);
    let year = periods.years[1].year;
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let periods = listing::periods(&mut cat, SubscriptionId(1), Some(year), None).unwrap();
    within_budget("periods of a year", &image);
    let period = crate::catalogue::Month::new(year, periods.months[0].month);
    let mut cat = chill(&image);
    image.disk.reset_counters();
    let month = listing::episodes(
        &mut cat,
        SubscriptionId(1),
        Some(period),
        None,
        &mut scratch,
    )
    .unwrap();
    within_budget("month page", &image);
    assert!(!month.rows.is_empty());
}
