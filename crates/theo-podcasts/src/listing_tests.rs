use super::*;
use crate::{
    catalogue::{EpisodeMetadata, MAX_RECORD_BYTES, UNDATED, first_day},
    test_support::Image,
};
use speculoos::prelude::*;
use std::{format, vec::Vec};

fn add(cat: &mut Catalogue, subscription: u64, n: u32, title: &str) -> EpisodeId {
    let guid = format!("g{n}");
    let url = format!("https://media.radiofrance-podcast.net/{n}.m4a");
    let metadata = EpisodeMetadata {
        guid: Some(&guid),
        title,
        enclosure: &url,
        description: None,
        published: Some(1_700_000_000 + i64::from(n)),
        enclosure_bytes: None,
        duration_seconds: Some(60 * n),
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.upsert(SubscriptionId(subscription), metadata, &mut scratch)
        .unwrap()
        .id
}

fn follow(cat: &mut Catalogue, n: u32) -> SubscriptionId {
    let feed = format!("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-{n:012}");
    cat.follow(&feed).unwrap()
}

#[test]
fn episode_pages_list_one_show_newest_first_once() {
    // Regression (t-268, t-289): the Episodes screen is fed from these
    // pages; a gap or repeat would drop or double a row.
    let image = Image::new();
    let mut cat = image.create();
    let total = MAX_SCAN_RECORDS as u32 * 2 + 4;
    for n in 1..=total {
        add(&mut cat, u64::from(n % 2) + 1, n, &format!("Episode {n}"));
    }
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut rows = Vec::new();
    let mut before = None;
    loop {
        let page = episodes(&mut cat, SubscriptionId(2), None, before, &mut scratch).unwrap();
        assert_eq!(page.skipped, 0);
        rows.extend(page.rows);
        before = page.resume;
        if before.is_none() {
            break;
        }
    }
    let ids: Vec<u32> = rows.iter().map(|r| r.id.0 as u32).collect();
    let want: Vec<u32> = (1..=total).rev().filter(|n| n % 2 == 1).collect();
    assert_eq!(ids, want);
    let row = &rows[0];
    assert_eq!(row.title, format!("Episode {}", want[0]).as_str());
    assert_eq!(row.subscription, SubscriptionId(2));
    assert_eq!(row.duration_seconds, Some(60 * want[0]));
    assert_eq!(row.published, Some(1_700_000_000 + i64::from(want[0])));
    assert!(!row.read);
}

#[test]
fn show_pages_list_every_show_with_its_unplayed_count() {
    // Regression (t-270, t-289): the Library shows unplayed counts.
    let image = Image::new();
    let mut cat = image.create();
    let total = SHOW_PAGE as u32 + 2;
    for n in 1..=total {
        follow(&mut cat, n);
    }
    let first = add(&mut cat, 1, 1, "Un");
    add(&mut cat, 1, 2, "Deux");
    add(&mut cat, 2, 3, "Trois");
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.mark_read(first, &mut scratch).unwrap();
    let page = shows(&mut cat, None).unwrap();
    assert_eq!(page.rows.len(), SHOW_PAGE);
    assert!(page.has_more);
    let rest = shows(&mut cat, page.rows.last().map(|r| r.id)).unwrap();
    assert!(!rest.has_more);
    let counts: Vec<(u64, u32)> = page
        .rows
        .iter()
        .chain(&rest.rows)
        .map(|s| (s.id.0, s.unplayed))
        .collect();
    let mut want: Vec<(u64, u32)> = (1..=u64::from(total)).map(|id| (id, 0)).collect();
    want[0].1 = 1;
    want[1].1 = 1;
    assert_eq!(counts, want);
}

#[test]
fn long_titles_are_cut_on_a_char_boundary() {
    let image = Image::new();
    let mut cat = image.create();
    add(&mut cat, 1, 1, &"é".repeat(EPISODE_TITLE_BYTES));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let rows = episodes(&mut cat, SubscriptionId(1), None, None, &mut scratch)
        .unwrap()
        .rows;
    assert_eq!(rows[0].title.len(), EPISODE_TITLE_BYTES);
    assert_eq!(truncated::<3>("aé b").as_str(), "aé");
    assert_eq!(truncated::<2>("aé").as_str(), "a");
}

// Regression (t-282): feed titles reached the screen with control and bidi
// characters (a right-to-left override reverses the rest of the row).
#[test]
fn displayed_strips_control_and_bidi_characters() {
    assert_eq!(
        displayed::<64>("Les\u{202E}Odyssées").as_str(),
        "LesOdyssées"
    );
    assert_eq!(
        displayed::<64>("\u{200F}a\u{2066}b\u{2069}\u{061C}c\u{200E}").as_str(),
        "abc"
    );
    assert_eq!(
        displayed::<64>("Une\nhistoire\t\r\nvraie").as_str(),
        "Une histoire vraie"
    );
    assert_eq!(displayed::<64>("\u{0}\u{7}a\u{85}b\u{7F}").as_str(), "a b");
    assert_eq!(displayed::<64>(" \n a \t ").as_str(), "a");
    assert_eq!(
        displayed::<64>("Émission · n°2 🎧").as_str(),
        "Émission · n°2 🎧"
    );
    assert_eq!(displayed::<3>("aé b").as_str(), "aé");
    assert_eq!(
        displayed::<64>("a\u{200B}b\u{FEFF}c\u{AD}d\u{2060}").as_str(),
        "abcd"
    );
    assert_eq!(displayed::<64>("👨\u{200D}👩").as_str(), "👨\u{200D}👩");
    // Nothing printable left: an empty title (the catalogue never stores one).
    assert_eq!(displayed::<64>("\u{202E}\n\u{7}").as_str(), "");
}

// Regression (t-282): the rows the UI binds carry the displayed title.
#[test]
fn listed_rows_show_displayed_titles() {
    let image = Image::new();
    let mut cat = image.create();
    add(&mut cat, 1, 1, "Épisode\u{202E} 1\n");
    let mut scratch = [0; MAX_RECORD_BYTES];
    let rows = episodes(&mut cat, SubscriptionId(1), None, None, &mut scratch)
        .unwrap()
        .rows;
    assert_eq!(rows[0].title.as_str(), "Épisode 1");
}

/// Add an episode of `show` published on the 10th of `month` of `year`
/// (`None`: undated); read when `read`.
fn dated(cat: &mut Catalogue, show: u64, n: u32, date: Option<(i64, i64)>, read: bool) {
    let guid = format!("g{n}");
    let url = format!("https://x/{n}.m4a");
    let published = date.map(|(year, month)| (first_day(year, month) + 9) * 86_400);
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
    let id = cat
        .upsert(SubscriptionId(show), metadata, &mut scratch)
        .unwrap()
        .id;
    if read {
        cat.mark_read(id, &mut scratch).unwrap();
    }
}

fn row(year: u16, month: u8, episodes: u32, unplayed: u32) -> PeriodRow {
    PeriodRow {
        year,
        month,
        episodes,
        unplayed,
    }
}

/// A last page of `rows`.
fn page(rows: &[PeriodRow]) -> PeriodPage {
    PeriodPage {
        rows: heapless::Vec::from_slice(rows).unwrap(),
        resume: None,
    }
}

#[test]
fn periods_list_years_then_the_asked_years_months() {
    // Regression (t-286): a show's episodes are drilled down by year, then
    // month, each with its unplayed count; undated ones come last.
    let image = Image::new();
    let mut cat = image.create();
    dated(&mut cat, 1, 1, Some((2023, 11)), false);
    dated(&mut cat, 1, 2, Some((2024, 1)), true);
    dated(&mut cat, 1, 3, Some((2024, 3)), false);
    dated(&mut cat, 1, 4, Some((2024, 3)), false);
    dated(&mut cat, 1, 5, None, false);
    dated(&mut cat, 2, 6, Some((2022, 1)), false);
    let all = periods(&mut cat, SubscriptionId(1), None, None).unwrap();
    assert_eq!(
        all.years.as_slice(),
        [row(2024, 0, 3, 2), row(2023, 0, 1, 1), row(0, 0, 1, 1)]
    );
    assert!(all.months.is_empty());
    assert_eq!((all.year, all.month, all.selected()), (None, None, None));
    let year = periods(&mut cat, SubscriptionId(1), Some(2024), None).unwrap();
    assert_eq!(
        year.months.as_slice(),
        [row(2024, 3, 2, 2), row(2024, 1, 1, 0)]
    );
    assert_eq!((year.year, year.month), (Some(2024), None));
    let month = periods(&mut cat, SubscriptionId(1), Some(2024), Some(1)).unwrap();
    assert_eq!(month.selected(), Some(Month::new(2024, 1)));
    // A month asked without its year, or not listed, selects nothing.
    let orphan = periods(&mut cat, SubscriptionId(1), None, Some(1)).unwrap();
    assert_eq!((orphan.year, orphan.month), (None, None));
    let gone = periods(&mut cat, SubscriptionId(1), Some(2024), Some(2)).unwrap();
    assert_eq!((gone.year, gone.month), (Some(2024), None));
    let gone = periods(&mut cat, SubscriptionId(1), Some(2019), Some(3)).unwrap();
    assert_eq!((gone.year, gone.month), (None, None));
    assert!(gone.months.is_empty());
    let undated = periods(&mut cat, SubscriptionId(1), Some(0), None).unwrap();
    assert_eq!(undated.selected(), Some(UNDATED));
}

#[test]
fn periods_select_a_single_year_and_month() {
    // Regression (t-286): a level with one entry selects it, so the UI
    // skips it.
    let image = Image::new();
    let mut cat = image.create();
    dated(&mut cat, 1, 1, Some((2024, 5)), false);
    dated(&mut cat, 1, 2, Some((2024, 5)), false);
    let single = periods(&mut cat, SubscriptionId(1), None, None).unwrap();
    assert_eq!(single.years.as_slice(), [row(2024, 0, 2, 2)]);
    assert_eq!(single.months.as_slice(), [row(2024, 5, 2, 2)]);
    assert_eq!(single.selected(), Some(Month::new(2024, 5)));
    dated(&mut cat, 1, 3, Some((2024, 7)), false);
    let two = periods(&mut cat, SubscriptionId(1), None, None).unwrap();
    assert_eq!((two.year, two.month), (Some(2024), None));
    assert_eq!(two.months.len(), 2);
    let empty = periods(&mut cat, SubscriptionId(9), None, None).unwrap();
    assert!(empty.years.is_empty() && empty.complete);
    assert_eq!(empty.selected(), None);
}

#[test]
fn periods_merge_pages_cut_inside_a_year_and_a_month() {
    // Regression (t-286): a period cut between two pages is counted once.
    let mut all = Periods::default();
    all.add(&page(&[row(2024, 3, 2, 1), row(2023, 12, 4, 0)]));
    all.add(&page(&[
        row(2023, 12, 1, 1),
        row(2023, 2, 1, 0),
        row(0, 0, 1, 1),
    ]));
    all.resolve(None, true);
    assert_eq!(
        all.years.as_slice(),
        [row(2024, 0, 2, 1), row(2023, 0, 6, 1), row(0, 0, 1, 1)]
    );
    assert!(all.months.is_empty());
    let mut year = Periods::asking(Some(2023));
    year.add(&page(&[row(2024, 3, 2, 1), row(2023, 12, 4, 0)]));
    year.add(&page(&[row(2023, 12, 1, 1), row(2023, 2, 1, 0)]));
    year.resolve(Some(12), true);
    assert_eq!(
        year.months.as_slice(),
        [row(2023, 12, 5, 1), row(2023, 2, 1, 0)]
    );
    assert_eq!(year.selected(), Some(Month::new(2023, 12)));
}

#[test]
fn periods_keep_the_undated_row_past_max_years() {
    // Regression (t-286): past `MAX_YEARS` dated years the undated row was
    // dropped, leaving undated episodes out of reach.
    let mut all = Periods::default();
    for year in 0..40 {
        all.add(&page(&[row(2050 - year, 1, 1, 0)]));
    }
    all.add(&page(&[row(0, 0, 3, 2)]));
    all.resolve(None, true);
    assert_eq!(all.years.len(), MAX_YEARS);
    assert_eq!(all.years[MAX_YEARS - 2].year, 2050 - (MAX_YEARS as u16 - 2));
    assert_eq!(all.years.last(), Some(&row(0, 0, 3, 2)));
}

#[test]
fn periods_incomplete_select_no_single_entry() {
    // Regression (t-286): a listing cut at its page cap may miss older
    // years, so its only listed year is not selected for the UI.
    let mut all = Periods::default();
    all.add(&page(&[row(2024, 5, 2, 2)]));
    all.resolve(None, false);
    assert_eq!((all.year, all.month, all.complete), (None, None, false));
    let mut asked = Periods::asking(Some(2024));
    asked.add(&page(&[row(2024, 5, 2, 2)]));
    asked.resolve(Some(5), false);
    assert_eq!(asked.selected(), Some(Month::new(2024, 5)));
}

fn show_row_of(id: u64, unplayed: u32) -> ShowRow {
    ShowRow {
        id: SubscriptionId(id),
        title: heapless::String::new(),
        unplayed,
    }
}

// Regression (t-428): the home badge sums the unplayed of every show.
#[test]
fn unplayed_total_sums_every_show() {
    let rows = [show_row_of(1, 12), show_row_of(2, 3), show_row_of(3, 0)];
    assert_that!(unplayed_total(&rows)).is_equal_to(15);
}

// Regression (t-428)
#[test]
fn unplayed_total_of_no_show_is_zero() {
    assert_that!(unplayed_total(&[])).is_equal_to(0);
}
