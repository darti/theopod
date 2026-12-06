use super::*;
use crate::subscriptions::Subscription;
use crate::{
    catalogue::{EpisodeMetadata, MAX_RECORD_BYTES},
    test_support::Image,
};
use std::format;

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

#[test]
fn pages_cover_every_episode_once_in_id_order() {
    // Regression (t-268): the Library and Episodes screens are fed from
    // these pages; a gap or repeat would drop or double a row.
    let image = Image::new();
    let mut cat = image.create();
    let total = MAX_SCAN_RECORDS as u32 + 4;
    for n in 1..=total {
        add(&mut cat, u64::from(n % 2) + 1, n, &format!("Episode {n}"));
    }
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = page(&mut cat, None, &mut scratch).unwrap();
    assert_eq!(first.rows.len(), MAX_SCAN_RECORDS);
    assert!(first.has_more);
    let rest = page(&mut cat, first.resume_after, &mut scratch).unwrap();
    assert_eq!(rest.rows.len(), 4);
    assert!(!rest.has_more);
    let ids: std::vec::Vec<u64> = first
        .rows
        .iter()
        .chain(&rest.rows)
        .map(|r| r.id.0)
        .collect();
    assert_eq!(ids, (1..=u64::from(total)).collect::<std::vec::Vec<_>>());
    let row = &first.rows[2];
    assert_eq!(row.title, "Episode 3");
    assert_eq!(row.subscription, SubscriptionId(2));
    assert_eq!(row.duration_seconds, Some(180));
    assert!(!row.read);
    // A page after the last row is empty and keeps its cursor.
    let past = page(&mut cat, rest.resume_after, &mut scratch).unwrap();
    assert!(past.rows.is_empty());
    assert_eq!(past.resume_after, rest.resume_after);
}

#[test]
fn long_titles_are_cut_on_a_char_boundary() {
    let image = Image::new();
    let mut cat = image.create();
    add(&mut cat, 1, 1, &"é".repeat(EPISODE_TITLE_BYTES));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let rows = page(&mut cat, None, &mut scratch).unwrap().rows;
    assert_eq!(rows[0].title.len(), EPISODE_TITLE_BYTES);
    assert_eq!(truncated::<3>("aé b").as_str(), "aé");
    assert_eq!(truncated::<2>("aé").as_str(), "a");
}

fn show(id: u64, title: &str) -> Subscription {
    Subscription {
        id: SubscriptionId(id),
        feed: heapless::String::new(),
        title: truncated(title),
    }
}

fn row(id: u64, subscription: u64, published: Option<i64>, read: bool) -> EpisodeRow {
    EpisodeRow {
        id: EpisodeId(id),
        subscription: SubscriptionId(subscription),
        title: truncated("Episode"),
        duration_seconds: None,
        published,
        read,
        audio: AudioState::Missing,
    }
}

#[test]
fn library_counts_unplayed_per_show_and_keeps_the_selected_newest_first() {
    // Regression (t-270): the Library shows unplayed counts; Episodes lists
    // the selected show only, newest first.
    let mut builder = LibraryBuilder::new(Some(SubscriptionId(2)));
    builder.show(&show(1, "Un"));
    builder.show(&show(2, "Deux"));
    builder.episode(row(1, 1, Some(10), false));
    builder.episode(row(2, 2, Some(30), false));
    builder.episode(row(3, 2, Some(20), true));
    builder.episode(row(4, 2, None, false));
    builder.episode(row(5, 9, Some(50), false));
    let library = builder.finish();
    let counts: std::vec::Vec<_> = library.shows.iter().map(|s| (s.id.0, s.unplayed)).collect();
    assert_eq!(counts, [(1, 1), (2, 2)]);
    assert_eq!(library.shows[1].title, "Deux");
    let ids: std::vec::Vec<_> = library.episodes.iter().map(|e| e.id.0).collect();
    assert_eq!(ids, [2, 3, 4]);
}

#[test]
fn library_is_bounded_to_the_newest_rows() {
    let mut builder = LibraryBuilder::new(Some(SubscriptionId(1)));
    for id in 1..=MAX_LISTED as u64 + 3 {
        builder.show(&show(id, "Show"));
    }
    for id in 1..=5 * MAX_LISTED as u64 {
        builder.episode(row(id, 1, Some(id as i64), false));
    }
    let library = builder.finish();
    assert_eq!(library.shows.len(), MAX_LISTED);
    assert_eq!(library.shows[0].unplayed, 5 * MAX_LISTED as u32);
    assert_eq!(library.episodes.len(), MAX_LISTED);
    assert_eq!(library.episodes[0].id.0, 5 * MAX_LISTED as u64);
    assert_eq!(
        library.episodes[MAX_LISTED - 1].id.0,
        4 * MAX_LISTED as u64 + 1
    );
}

#[test]
fn library_without_selection_lists_no_episode() {
    let mut builder = LibraryBuilder::new(None);
    builder.show(&show(1, "Un"));
    builder.episode(row(1, 1, None, false));
    let library = builder.finish();
    assert!(library.episodes.is_empty());
    assert_eq!(library.shows[0].unplayed, 1);
}
