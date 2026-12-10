use super::*;
use crate::{
    catalogue::{EpisodeMetadata, MAX_RECORD_BYTES},
    test_support::Image,
};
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
        let page = episodes(&mut cat, SubscriptionId(2), before, &mut scratch).unwrap();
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
    let rows = episodes(&mut cat, SubscriptionId(1), None, &mut scratch)
        .unwrap()
        .rows;
    assert_eq!(rows[0].title.len(), EPISODE_TITLE_BYTES);
    assert_eq!(truncated::<3>("aé b").as_str(), "aé");
    assert_eq!(truncated::<2>("aé").as_str(), "a");
}
