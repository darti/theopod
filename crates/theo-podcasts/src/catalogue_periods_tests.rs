use super::*;
use crate::{
    catalogue::{EpisodeId, EpisodeMetadata, MAX_RECORD_BYTES, MAX_SCAN_RECORDS},
    test_support::Image,
};
use std::{collections::BTreeMap, format, vec::Vec};

/// Unix time of `day` of `month` of `year`, at `seconds` past midnight UTC.
fn at(year: i64, month: i64, day: i64, seconds: i64) -> i64 {
    (first_day(year, month) + day - 1) * DAY + seconds
}

/// Upsert episode `n` of `show`, published at `published`.
fn add_episode(cat: &mut Catalogue, show: u64, n: u64, published: Option<i64>) -> EpisodeId {
    let guid = format!("g{n}");
    let url = format!("https://x/{n}.mp3");
    let metadata = EpisodeMetadata {
        guid: Some(&guid),
        title: "t",
        enclosure: &url,
        description: None,
        published,
        enclosure_bytes: None,
        duration_seconds: None,
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.upsert(SubscriptionId(show), metadata, &mut scratch)
        .unwrap()
        .id
}

/// Each (show, period) → (episode ids newest first, unplayed), by full scan.
type Expected = BTreeMap<(u64, Month), (Vec<u64>, u32)>;

fn expected(cat: &mut Catalogue) -> Expected {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut rows = Vec::new();
    let mut after = None;
    loop {
        let page = cat
            .scan(after, &mut scratch, |e| {
                rows.push((e.subscription.0, e.metadata.published, e.id.0, e.state.read));
            })
            .unwrap();
        after = page.resume_after;
        if !page.has_more {
            break;
        }
    }
    rows.sort_by_key(|&(_, published, id, _)| core::cmp::Reverse((published, id)));
    let mut out = Expected::new();
    for (show, published, id, read) in rows {
        let entry = out.entry((show, Month::of(published))).or_default();
        entry.0.push(id);
        entry.1 += u32::from(!read);
    }
    out
}

/// `show`'s periods with their counts, newest first, every page merged.
fn counted(cat: &mut Catalogue, show: u64) -> Vec<(Month, u32, u32)> {
    let mut rows: Vec<(Month, u32, u32)> = Vec::new();
    let mut before = None;
    loop {
        before = cat
            .show_periods(SubscriptionId(show), before, |p, n, u| {
                match rows.last_mut() {
                    // A period cut between two pages.
                    Some((last, episodes, unplayed)) if *last == p => {
                        *episodes += n;
                        *unplayed += u;
                    }
                    _ => rows.push((p, n, u)),
                }
            })
            .unwrap();
        if before.is_none() {
            return rows;
        }
    }
}

/// The episodes of `period`, paged from the show index.
fn listed(cat: &mut Catalogue, show: u64, period: Month) -> Vec<u64> {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let (mut ids, mut before) = (Vec::new(), None);
    loop {
        let scan = cat
            .show_episodes(
                SubscriptionId(show),
                Some(period),
                before,
                &mut scratch,
                |e| {
                    ids.push(e.id.0);
                },
            )
            .unwrap();
        assert_eq!(scan.skipped, 0);
        before = scan.resume;
        if before.is_none() {
            return ids;
        }
    }
}

fn assert_periods_match_scan(cat: &mut Catalogue, shows: &[u64]) {
    let want = expected(cat);
    for &show in shows {
        let mut periods: Vec<_> = want
            .iter()
            .filter(|((s, _), _)| *s == show)
            .map(|(&(_, p), (ids, unplayed))| (p, ids.len() as u32, *unplayed))
            .collect();
        // Newest first, undated last: descending key order.
        periods.reverse();
        assert_eq!(counted(cat, show), periods, "show {show}");
        for (p, _, _) in periods {
            assert_eq!(
                listed(cat, show, p),
                want[&(show, p)].0,
                "show {show} {p:?}"
            );
        }
    }
}

#[test]
fn period_converts_unix_time_to_utc_months() {
    assert_eq!(Month::of(None), UNDATED);
    assert_eq!(Month::of(Some(0)), Month::new(1970, 1));
    assert_eq!(Month::of(Some(-1)), Month::new(1969, 12));
    // 2024-03-01T00:00:00Z, and the second before (a leap day).
    assert_eq!(Month::of(Some(1_709_251_200)), Month::new(2024, 3));
    assert_eq!(Month::of(Some(1_709_251_199)), Month::new(2024, 2));
    assert_eq!(Month::of(Some(at(2000, 2, 29, 12))), Month::new(2000, 2));
    assert_eq!(Month::of(Some(at(1900, 3, 1, 0) - 1)), Month::new(1900, 2));
    assert_eq!(Month::of(Some(i64::MIN)), Month::new(1, 1));
    assert_eq!(Month::of(Some(i64::MAX)), Month::new(9999, 12));
    assert_eq!(Month::of(Some(at(10_000, 1, 1, 0))), Month::new(9999, 12));
    assert_eq!(Month::of(Some(at(0, 12, 31, 0))), Month::new(1, 1));
}

#[test]
fn dates_cover_each_month_exactly() {
    for year in [1, 1899, 1900, 1969, 1970, 2000, 2023, 2024, 9999] {
        for month in 1..=12 {
            let (dated, start, end) = dates(Month::new(year, month)).unwrap();
            assert_eq!(dated, 1);
            assert_eq!(Month::of(Some(start)), Month::new(year, month));
            assert_eq!(Month::of(Some(end)), Month::new(year, month));
            if start != i64::MIN {
                assert_ne!(Month::of(Some(start - 1)), Month::new(year, month));
            }
            if end != i64::MAX {
                assert_ne!(Month::of(Some(end + 1)), Month::new(year, month));
            }
        }
    }
    assert_eq!(dates(UNDATED), Some((0, i64::MIN, i64::MAX)));
    for (year, month) in [(2024, 0), (2024, 13), (0, 1), (10_000, 1)] {
        let invalid = Month::new(year, month);
        assert_eq!(dates(invalid), None, "{invalid:?}");
        assert!(!invalid.valid());
    }
}

// Regression (t-286): 3,418 episodes in one list were hard to scroll; the
// period counts and month listings match a full scan through writes.
#[test]
fn periods_follow_creations_marks_republication_and_prunes() {
    let image = Image::new();
    let mut cat = image.create();
    cat.limit = 30;
    let mut scratch = [0; MAX_RECORD_BYTES];
    for n in 0..24u64 {
        let month = 1 + (n % 5) as i64;
        let published = (n % 6 != 0).then(|| at(2023 + (n % 2) as i64, month, 28, n as i64));
        add_episode(&mut cat, 1 + n % 2, n, published);
    }
    // Month edges: last second of January, first of February.
    add_episode(&mut cat, 1, 100, Some(at(2024, 2, 1, 0) - 1));
    add_episode(&mut cat, 1, 101, Some(at(2024, 2, 1, 0)));
    assert!(cat.index_shows(&mut scratch).unwrap());
    assert_periods_match_scan(&mut cat, &[1, 2, 3]);
    cat.mark_read(EpisodeId(3), &mut scratch).unwrap();
    cat.mark_read(EpisodeId(3), &mut scratch).unwrap();
    cat.mark_read(EpisodeId(7), &mut scratch).unwrap();
    // The feed moves an episode to another month, then drops its date.
    add_episode(&mut cat, 2, 1, Some(at(2019, 7, 4, 0)));
    add_episode(&mut cat, 2, 3, None);
    assert_periods_match_scan(&mut cat, &[1, 2]);
    // Past the limit: creations prune the largest show's oldest episodes.
    for n in 200..215 {
        add_episode(&mut cat, 2, n, Some(at(2025, 1, 1, n as i64)));
    }
    assert_periods_match_scan(&mut cat, &[1, 2]);
    let periods = counted(&mut cat, 2);
    let kept: u32 = [1, 2]
        .into_iter()
        .flat_map(|show| counted(&mut cat, show))
        .map(|(_, episodes, _)| episodes)
        .sum();
    assert!(kept <= 30, "{kept} episodes kept past the limit");
    assert_eq!(periods[0].0, Month::new(2025, 1));
    assert_eq!(periods.last().unwrap().0, UNDATED);
}

// Regression (t-286): a month's listing pages within its own episodes and
// never strays into the next or previous month.
#[test]
fn month_listing_pages_within_its_month() {
    let image = Image::new();
    let mut cat = image.create();
    let total = 2 * MAX_SCAN_RECORDS as u64 + 3;
    for n in 0..total {
        add_episode(
            &mut cat,
            1,
            n,
            Some(at(2024, 5, 1 + (n % 31) as i64, n as i64)),
        );
    }
    add_episode(&mut cat, 1, 1_000, Some(at(2024, 6, 1, 0)));
    add_episode(&mut cat, 1, 1_001, Some(at(2024, 5, 1, 0) - 1));
    add_episode(&mut cat, 2, 1_002, Some(at(2024, 5, 9, 0)));
    let ids = listed(&mut cat, 1, Month::new(2024, 5));
    assert_eq!(ids.len() as u64, total);
    assert_eq!(listed(&mut cat, 1, Month::new(2024, 6)).len(), 1);
    assert_eq!(listed(&mut cat, 1, Month::new(2024, 4)).len(), 1);
    assert_periods_match_scan(&mut cat, &[1, 2]);
    let mut scratch = [0; MAX_RECORD_BYTES];
    // A cursor from another month: newer restarts at the month's newest,
    // older lists nothing.
    let mut count = |before: ShowCursor| {
        let mut n = 0;
        cat.show_episodes(
            SubscriptionId(1),
            Some(Month::new(2024, 5)),
            Some(before),
            &mut scratch,
            |_| n += 1,
        )
        .unwrap();
        n
    };
    let june = (Some(at(2024, 6, 1, 0)), EpisodeId(1_000));
    let april = (Some(at(2024, 5, 1, 0) - 1), EpisodeId(1_001));
    assert_eq!(count(june), MAX_SCAN_RECORDS);
    assert_eq!(count(april), 0);
    for invalid in [Month::new(2024, 13), Month::new(0, 5)] {
        let scan = cat
            .show_episodes(SubscriptionId(1), Some(invalid), None, &mut scratch, |_| {
                panic!("an invalid period lists nothing")
            })
            .unwrap();
        assert_eq!(scan.resume, None);
    }
}

// Regression (t-286): a show can hold the whole catalogue, so its periods
// come in pages bounded by keys and by rows, which cut a period between
// pages without losing or doubling an episode.
#[test]
fn show_periods_page_by_keys_and_rows() {
    let image = Image::new();
    let mut cat = image.create();
    cat.limit = 10_000;
    let mut scratch = [0; MAX_RECORD_BYTES];
    // Keys: one month holds more than a page of keys.
    let total = PERIOD_KEYS as u64 + 10;
    for n in 0..total {
        add_episode(&mut cat, 1, n, Some(at(2024, 5, 1, n as i64)));
    }
    // Rows: more months than a page lists.
    for n in 0..PERIOD_ROWS as u64 + 5 {
        let month = n as i64;
        add_episode(
            &mut cat,
            2,
            10_000 + n,
            Some(at(1990 + month / 12, 1 + month % 12, 3, 0)),
        );
    }
    cat.mark_read(EpisodeId(5), &mut scratch).unwrap();
    let mut pages = 0;
    let mut before = None;
    loop {
        before = cat
            .show_periods(SubscriptionId(1), before, |_, _, _| ())
            .unwrap();
        pages += 1;
        if before.is_none() {
            break;
        }
    }
    assert_eq!(pages, 2);
    assert_eq!(
        counted(&mut cat, 1),
        [(Month::new(2024, 5), total as u32, total as u32 - 1)]
    );
    let mut first = 0;
    let before = cat
        .show_periods(SubscriptionId(2), None, |_, _, _| first += 1)
        .unwrap();
    assert_eq!(first, PERIOD_ROWS);
    assert!(before.is_some());
    assert_periods_match_scan(&mut cat, &[2]);
}

// Regression guard (t-286): a page that stops exactly on the show's last
// key returns a cursor to one more, empty page; no month is lost or doubled.
#[test]
fn show_periods_exact_page_boundary_ends_with_an_empty_page() {
    let image = Image::new();
    let mut cat = image.create();
    cat.limit = 10_000;
    let half = PERIOD_KEYS as u64 / 2;
    for n in 0..PERIOD_KEYS as u64 {
        let month = if n < half { 3 } else { 4 };
        add_episode(&mut cat, 1, n, Some(at(2024, month, 1, n as i64)));
    }
    let mut rows = Vec::new();
    let before = cat
        .show_periods(SubscriptionId(1), None, |p, n, _| rows.push((p, n)))
        .unwrap();
    assert_eq!(
        rows,
        [
            (Month::new(2024, 4), half as u32),
            (Month::new(2024, 3), half as u32)
        ]
    );
    let mut more = 0;
    let after = cat
        .show_periods(SubscriptionId(1), before, |_, _, _| more += 1)
        .unwrap();
    assert_eq!((before.is_some(), more, after), (true, 0, None));
    assert_periods_match_scan(&mut cat, &[1]);
}
