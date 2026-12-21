use super::*;
use crate::catalogue::{MAX_RECORD_BYTES, shows::MAX_VISITED};
use crate::{catalogue::EpisodeMetadata, test_support::Image};
use std::{format, vec::Vec};

/// Upsert episode `n` of `show`, published at `published`.
fn add(cat: &mut Catalogue, show: u64, n: u64, published: Option<i64>) -> EpisodeId {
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

fn read(cat: &mut Catalogue, id: EpisodeId) {
    cat.mark_read(id, &mut [0; MAX_RECORD_BYTES]).unwrap();
}

fn indexed(image: &Image) -> Catalogue {
    let mut cat = image.create();
    assert!(cat.index_shows(&mut [0; MAX_RECORD_BYTES]).unwrap());
    cat
}

/// One walk of `show`: the emitted ids and how it ended.
fn walk(
    cat: &mut Catalogue,
    show: u64,
    below: Option<ShowKey>,
    max: u8,
) -> (Vec<EpisodeId>, WindowEnd) {
    let mut ids = Vec::new();
    let end = cat
        .unread_below(SubscriptionId(show), below, max, |key| ids.push(key.id))
        .unwrap();
    (ids, end)
}

#[test]
fn window_seven_unread_emits_five_newest() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let ids: Vec<_> = (0..7)
        .map(|n| add(&mut cat, 1, n, Some(100 + n as i64)))
        .collect();
    let (got, end) = walk(&mut cat, 1, None, 5);
    let want: Vec<_> = ids.iter().rev().take(5).copied().collect();
    assert_eq!(got, want);
    assert_eq!(end, WindowEnd::Full);
}

#[test]
fn window_skips_read_episodes() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let ids: Vec<_> = (0..7)
        .map(|n| add(&mut cat, 1, n, Some(100 + n as i64)))
        .collect();
    for &id in &ids[4..] {
        read(&mut cat, id);
    }
    let (got, end) = walk(&mut cat, 1, None, 5);
    let want: Vec<_> = ids[..4].iter().rev().copied().collect();
    assert_eq!(got, want);
    assert_eq!(end, WindowEnd::Exhausted);
}

#[test]
fn window_undated_after_dated() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let undated: Vec<_> = (0..4).map(|n| add(&mut cat, 1, n, None)).collect();
    let dated: Vec<_> = (4..6)
        .map(|n| add(&mut cat, 1, n, Some(n as i64)))
        .collect();
    let (got, _) = walk(&mut cat, 1, None, 5);
    let mut want: Vec<_> = dated.iter().rev().copied().collect();
    want.extend(undated.iter().rev().take(3));
    assert_eq!(got, want);
}

#[test]
fn window_equal_dates_order_by_id() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let a = add(&mut cat, 1, 0, Some(50));
    let b = add(&mut cat, 1, 1, Some(50));
    assert!(b.0 > a.0);
    assert_eq!(walk(&mut cat, 1, None, 5).0, [b, a]);
}

#[test]
fn window_other_show_ignored() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let a: Vec<_> = (0..3)
        .map(|n| add(&mut cat, 1, n, Some(n as i64)))
        .collect();
    let _b: Vec<_> = (3..9)
        .map(|n| add(&mut cat, 2, n, Some(n as i64)))
        .collect();
    let (got, end) = walk(&mut cat, 1, None, 5);
    assert_eq!(got, [a[2], a[1], a[0]]);
    assert_eq!(end, WindowEnd::Exhausted);
    let mut first = None;
    cat.unread_below(SubscriptionId(1), None, 1, |k| first = Some(k))
        .unwrap();
    assert_eq!(walk(&mut cat, 1, first, 5).0, [a[1], a[0]]);
    // Show 0 sits below show 1: nothing of show 1 leaks into it.
    assert_eq!(
        walk(&mut cat, 0, None, 5),
        (Vec::new(), WindowEnd::Exhausted)
    );
}

#[test]
fn window_below_resumes_strictly_after_the_key() {
    let image = Image::new();
    let mut cat = indexed(&image);
    let ids: Vec<_> = (0..4)
        .map(|n| add(&mut cat, 1, n, Some(n as i64)))
        .collect();
    let mut keys = Vec::new();
    cat.unread_below(SubscriptionId(1), None, 2, |k| keys.push(k))
        .unwrap();
    assert_eq!(keys.len(), 2);
    let (got, end) = walk(&mut cat, 1, Some(keys[1]), 5);
    assert_eq!(got, [ids[1], ids[0]]);
    assert_eq!(end, WindowEnd::Exhausted);
}

// Regression (t-463): a long run of read episodes cannot stretch one
// NextJob reply past its budget; the walk stops and resumes.
#[test]
fn window_visits_at_most_max_visited() {
    for (reads, emitted) in [(MAX_VISITED - 1, true), (MAX_VISITED, false)] {
        let image = Image::new();
        let mut cat = indexed(&image);
        let unread = add(&mut cat, 1, 0, Some(0));
        let ids: Vec<_> = (1..=reads as u64)
            .map(|n| add(&mut cat, 1, n, Some(n as i64)))
            .collect();
        for &id in &ids {
            read(&mut cat, id);
        }
        let (got, end) = walk(&mut cat, 1, None, 5);
        if emitted {
            assert_eq!(got, [unread]);
            assert_eq!(end, WindowEnd::Exhausted);
        } else {
            assert!(got.is_empty());
            let WindowEnd::Bounded(last) = end else {
                panic!("bounded: {end:?}");
            };
            assert_eq!(last.id, ids[0]);
            assert_eq!(walk(&mut cat, 1, Some(last), 5).0, [unread]);
        }
    }
}

#[test]
fn window_max_zero_emits_nothing() {
    let image = Image::new();
    let mut cat = indexed(&image);
    add(&mut cat, 1, 0, Some(0));
    assert_eq!(walk(&mut cat, 1, None, 0), (Vec::new(), WindowEnd::Full));
}

#[test]
fn window_before_backfill_is_invalid_state() {
    let image = Image::new();
    let cat = image.create();
    cat.drop_show_index();
    drop(cat);
    let mut cat = image.reopen();
    let result = cat.unread_below(SubscriptionId(1), None, 5, |_| {});
    assert_eq!(result.err(), Some(Error::InvalidState));
}
