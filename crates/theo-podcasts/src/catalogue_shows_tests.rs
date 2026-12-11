use super::*;
use crate::{catalogue::EpisodeMetadata, test_support::Image};
use std::{collections::BTreeMap, format, vec::Vec};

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

/// Each show's episodes newest first and its unread count, by full scan.
fn expected(cat: &mut Catalogue) -> BTreeMap<u64, (Vec<u64>, u64)> {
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
    let mut shows = BTreeMap::<u64, (Vec<u64>, u64)>::new();
    for (show, _, id, read) in rows {
        let entry = shows.entry(show).or_default();
        entry.0.push(id);
        entry.1 += u64::from(!read);
    }
    shows
}

/// Each show's episodes and unplayed count, from the show index, paged.
fn listed(cat: &mut Catalogue, show: u64) -> (Vec<u64>, u64) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut ids = Vec::new();
    let mut before = None;
    loop {
        let mut page = Vec::new();
        let scan = cat
            .show_episodes(SubscriptionId(show), None, before, &mut scratch, |e| {
                page.push(e.id.0);
            })
            .unwrap();
        assert!(page.len() <= MAX_SCAN_RECORDS);
        assert_eq!(scan.skipped, 0, "show {show}");
        ids.extend(page);
        before = scan.resume;
        if before.is_none() {
            break;
        }
    }
    (ids, cat.unplayed(SubscriptionId(show)).unwrap())
}

fn assert_index_matches_scan(cat: &mut Catalogue, shows: &[u64]) {
    let expected = expected(cat);
    for &show in shows {
        let want = expected.get(&show).cloned().unwrap_or_default();
        assert_eq!(listed(cat, show), want, "show {show}");
    }
}

/// Rows of the show index and episodes in the catalogue.
fn sizes(cat: &Catalogue) -> (usize, usize) {
    let tx = cat.db.begin_read().unwrap();
    let index = tx.open_table(SHOW_INDEX).unwrap().iter().unwrap().count();
    let episodes = tx.open_table(EPISODES).unwrap().iter().unwrap().count();
    (index, episodes)
}

fn downgrade(cat: &Catalogue) {
    cat.drop_show_index();
}

// Regression (t-289): the Library listed a show by scanning every episode
// of the card, minutes per refresh; the index lists the same rows.
#[test]
fn show_index_lists_newest_first_with_undated_last_across_pages() {
    let image = Image::new();
    let mut cat = image.create();
    for n in 0..60 {
        let published = (n % 7 != 0).then_some(1_000 + (n * 37 % 50) as i64);
        add(&mut cat, 1 + n % 3, n, published);
    }
    assert!(cat.index_shows(&mut [0; MAX_RECORD_BYTES]).unwrap());
    assert_index_matches_scan(&mut cat, &[1, 2, 3, 4]);
    let (ids, _) = listed(&mut cat, 1);
    assert!(ids.len() > MAX_SCAN_RECORDS, "pages more than once");
}

// Regression (t-289): the index follows reads, metadata changes and prunes.
#[test]
fn show_index_follows_marks_republication_and_prunes() {
    let image = Image::new();
    let mut cat = image.create();
    cat.limit = 12;
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = add(&mut cat, 1, 0, Some(10));
    for n in 1..10 {
        add(&mut cat, 1 + n % 2, n, Some(100 + n as i64));
    }
    cat.mark_read(first, &mut scratch).unwrap();
    cat.mark_read(EpisodeId(4), &mut scratch).unwrap();
    // The feed moves an episode's date.
    add(&mut cat, 2, 3, Some(5));
    assert_index_matches_scan(&mut cat, &[1, 2]);
    let unplayed_before = listed(&mut cat, 2).1;
    // Past the limit: creations prune the oldest episodes of the largest show.
    for n in 10..20 {
        add(&mut cat, 2, n, Some(200 + n as i64));
    }
    assert_index_matches_scan(&mut cat, &[1, 2]);
    let (index, episodes) = sizes(&cat);
    assert!(episodes <= 12, "pruned to the limit: {episodes}");
    assert_eq!(index, episodes, "pruned episodes leave the index");
    // Unread episodes of show 2 were pruned: 10 added, fewer counted.
    assert!(listed(&mut cat, 2).1 < unplayed_before + 10);
}

// Regression (t-289): a schema 4 card gains the index on open and the
// backfill fills it in bounded steps, writes in between counted once.
#[test]
fn schema_4_catalogue_migrates_and_backfills_in_steps() {
    let image = Image::new();
    let mut cat = image.create();
    for n in 0..(2 * STEP as u64 + 5) {
        add(&mut cat, 1 + n % 2, n, Some(n as i64));
    }
    downgrade(&cat);
    drop(cat);
    let mut cat = image.reopen();
    let mut scratch = [0; MAX_RECORD_BYTES];
    assert_eq!(
        cat.show_episodes(SubscriptionId(1), None, None, &mut scratch, |_| ()),
        Err(Error::InvalidState)
    );
    assert_eq!(cat.unplayed(SubscriptionId(1)), Err(Error::InvalidState));
    let mut steps = 0;
    while !cat.index_shows(&mut scratch).unwrap() {
        steps += 1;
        // Writes behind and ahead of the cursor, and a new episode.
        cat.mark_read(EpisodeId(steps), &mut scratch).unwrap();
        cat.mark_read(EpisodeId(STEP as u64 + 2 + steps), &mut scratch)
            .unwrap();
        add(&mut cat, 2, 1_000 + steps, None);
    }
    assert!(steps >= 2, "bounded steps: {steps}");
    assert_index_matches_scan(&mut cat, &[1, 2]);
    // Survives a reopen as a complete schema 5 catalogue.
    drop(cat);
    let mut cat = image.reopen();
    assert!(cat.index_shows(&mut scratch).unwrap());
    assert_index_matches_scan(&mut cat, &[1, 2]);
}

// Regression (t-289): only schema 4 migrates; any other schema is refused
// rather than reformatted, and a schema 5 file needs its backfill cursor.
#[test]
fn open_other_schema_or_missing_cursor_is_refused() {
    for (schema, cursor, error) in [
        (3, true, Error::Schema),
        (SCHEMA + 1, true, Error::Schema),
        (SCHEMA, false, Error::Corrupt),
    ] {
        let image = Image::new();
        let cat = image.create();
        {
            let tx = cat.db.begin_write().unwrap();
            let mut counters = tx.open_table(COUNTERS).unwrap();
            counters.insert(SCHEMA_KEY, schema).unwrap();
            if !cursor {
                counters.remove(SHOW_INDEXED).unwrap();
            }
            drop(counters);
            tx.commit().unwrap();
        }
        drop(cat);
        assert_eq!(Catalogue::open(image.backend()).err(), Some(error));
    }
}

/// Insert `key` into the show index directly, as a defect would.
fn plant(cat: &Catalogue, key: ShowKey) {
    let tx = cat.db.begin_write().unwrap();
    tx.open_table(SHOW_INDEX).unwrap().insert(key, 1).unwrap();
    tx.commit().unwrap();
}

// Regression (t-289): a page stops at 16 rows, resumes from an undated
// cursor, and reports the end exactly, whatever the dates.
#[test]
fn show_pages_end_exactly_and_resume_after_an_undated_row() {
    let mut scratch = [0; MAX_RECORD_BYTES];
    for total in [MAX_SCAN_RECORDS as u64, MAX_SCAN_RECORDS as u64 + 1] {
        let image = Image::new();
        let mut cat = image.create();
        for n in 0..total {
            add(&mut cat, 1, n, Some(n as i64));
        }
        let scan = cat
            .show_episodes(SubscriptionId(1), None, None, &mut scratch, |_| ())
            .unwrap();
        assert_eq!(scan.resume.is_some(), total > MAX_SCAN_RECORDS as u64);
    }
    let image = Image::new();
    let mut cat = image.create();
    // One dated row, then undated ones: page 1 ends on an undated row.
    add(&mut cat, 1, 0, Some(0));
    add(&mut cat, 1, 1, Some(-5));
    for n in 2..(MAX_SCAN_RECORDS as u64 + 6) {
        add(&mut cat, 1, n, None);
    }
    let scan = cat
        .show_episodes(SubscriptionId(1), None, None, &mut scratch, |_| ())
        .unwrap();
    assert!(matches!(scan.resume, Some((None, _))), "{scan:?}");
    assert_index_matches_scan(&mut cat, &[1]);
    let (ids, _) = listed(&mut cat, 1);
    // Epoch sorts before negative dates, dated before undated.
    assert_eq!(&ids[..2], &[1, 2]);
}

// Regression (t-289): stale or foreign index entries are skipped and
// reported, never fatal, and one page examines a bounded number of them.
#[test]
fn stale_index_entries_are_skipped_within_a_bounded_page() {
    let image = Image::new();
    let mut cat = image.create();
    for n in 0..4 {
        add(&mut cat, 1, n, Some(10 + n as i64));
    }
    let foreign = add(&mut cat, 2, 9, Some(50));
    let stale = MAX_VISITED as u64 + 5;
    for n in 0..stale {
        plant(&cat, (1, 1, 1_000 + n as i64, 10_000 + n));
    }
    plant(&cat, (1, 1, 100, foreign.0));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let (mut ids, mut skipped, mut pages, mut before) = (Vec::new(), 0, 0, None);
    loop {
        let scan = cat
            .show_episodes(SubscriptionId(1), None, before, &mut scratch, |e| {
                ids.push(e.id.0);
            })
            .unwrap();
        pages += 1;
        assert!(scan.skipped as usize <= MAX_VISITED);
        skipped += scan.skipped;
        before = scan.resume;
        if before.is_none() {
            break;
        }
    }
    assert_eq!(ids, [4, 3, 2, 1]);
    assert_eq!(u64::from(skipped), stale + 1);
    assert!(pages >= 2, "the first page stops at the visit bound");
}

/// Run the backfill to completion; the number of steps.
fn backfill(cat: &mut Catalogue) -> u64 {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut steps = 0;
    while !cat.index_shows(&mut scratch).unwrap() {
        steps += 1;
    }
    steps
}

// Regression (t-289): one unreadable record must not stall the backfill on
// every boot; it is passed over and the rest is indexed.
#[test]
fn backfill_passes_over_an_unreadable_record() {
    let image = Image::new();
    let mut cat = image.create();
    for n in 0..(STEP as u64 + 8) {
        add(&mut cat, 1, n, Some(n as i64));
    }
    let mut want = expected(&mut cat).remove(&1).unwrap();
    want.0.retain(|&id| id != 5);
    want.1 -= 1;
    downgrade(&cat);
    {
        let tx = cat.db.begin_write().unwrap();
        tx.open_table(EPISODES)
            .unwrap()
            .insert(5, &[0xff, 0, 1][..])
            .unwrap();
        tx.commit().unwrap();
    }
    drop(cat);
    let mut cat = image.reopen();
    backfill(&mut cat);
    assert_eq!(listed(&mut cat, 1), want);
}

// Regression (t-289): the backfill resumes across a reopen, counts each
// episode once whatever the catalogue size, and follows prunes on both
// sides of its cursor.
#[test]
fn backfill_resumes_after_reopen_and_follows_prunes() {
    let mut scratch = [0; MAX_RECORD_BYTES];
    for total in [
        0,
        STEP as u64 - 1,
        STEP as u64,
        STEP as u64 + 1,
        3 * STEP as u64,
    ] {
        let image = Image::new();
        let mut cat = image.create();
        for n in 0..total {
            add(&mut cat, 1 + n % 2, n, Some(n as i64));
        }
        downgrade(&cat);
        drop(cat);
        let mut cat = image.reopen();
        let done = cat.index_shows(&mut scratch).unwrap();
        assert_eq!(done, total <= STEP as u64, "{total} episodes");
        assert!(sizes(&cat).0 <= STEP, "one step indexes at most STEP");
        if !done {
            // Interrupted: the next boot resumes at the stored cursor.
            drop(cat);
            cat = image.reopen();
            assert_eq!(cat.unplayed(SubscriptionId(1)), Err(Error::InvalidState));
            // Past the limit: creations prune on both sides of the cursor.
            cat.limit = total - 4;
            for n in 0..6 {
                add(&mut cat, 1, 10_000 + n, Some(10_000 + n as i64));
            }
            cat.mark_read(EpisodeId(total - 2), &mut scratch).unwrap();
        }
        backfill(&mut cat);
        assert_index_matches_scan(&mut cat, &[1, 2]);
        let (index, episodes) = sizes(&cat);
        assert_eq!(index, episodes, "{total} episodes");
    }
}

// Regression (t-289): a batch could drop a step after it reported
// completion, so the backfill refuses to run inside one.
#[test]
fn backfill_is_refused_inside_a_batch() {
    let image = Image::new();
    let mut cat = image.create();
    add(&mut cat, 1, 0, None);
    downgrade(&cat);
    drop(cat);
    let mut cat = image.reopen();
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.begin_batch().unwrap();
    assert_eq!(cat.index_shows(&mut scratch), Err(Error::InvalidState));
    cat.end_batch(false).unwrap();
    assert!(cat.index_shows(&mut scratch).unwrap());
}

// Regression (t-289): marking an episode read twice counts it once, and a
// show with nothing unplayed keeps no count row.
#[test]
fn unplayed_counts_once_and_reaches_zero() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let ids: Vec<_> = (0..3).map(|n| add(&mut cat, 1, n, Some(1))).collect();
    // The feed repeats an unread episode unchanged.
    add(&mut cat, 1, 0, Some(1));
    assert_eq!(cat.unplayed(SubscriptionId(1)), Ok(3));
    cat.mark_read(ids[0], &mut scratch).unwrap();
    cat.mark_read(ids[0], &mut scratch).unwrap();
    assert_eq!(cat.unplayed(SubscriptionId(1)), Ok(2));
    for &id in &ids[1..] {
        cat.mark_read(id, &mut scratch).unwrap();
    }
    assert_eq!(cat.unplayed(SubscriptionId(1)), Ok(0));
    let tx = cat.db.begin_read().unwrap();
    let rows = tx
        .open_table(SHOW_UNPLAYED)
        .unwrap()
        .iter()
        .unwrap()
        .count();
    assert_eq!(rows, 0);
}

/// Each index entry's flag against its episode's read state: (entries,
/// mismatches).
fn flags(cat: &mut Catalogue) -> (usize, usize) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut read = BTreeMap::new();
    let mut after = None;
    loop {
        let page = cat
            .scan(after, &mut scratch, |e| {
                read.insert(e.id.0, e.state.read);
            })
            .unwrap();
        after = page.resume_after;
        if !page.has_more {
            break;
        }
    }
    let tx = cat.db.begin_read().unwrap();
    let index = tx.open_table(SHOW_INDEX).unwrap();
    let (mut entries, mut wrong) = (0, 0);
    for entry in index.iter().unwrap() {
        let (key, flag) = entry.unwrap();
        entries += 1;
        let unplayed = flag.value() != 0;
        if read.get(&key.value().3) != Some(&!unplayed) {
            wrong += 1;
        }
    }
    (entries, wrong)
}

/// True while schema 5's index is left to drain.
fn draining(cat: &Catalogue) -> bool {
    let tx = cat.db.begin_read().unwrap();
    let counters = tx.open_table(COUNTERS).unwrap();
    let marker = number(&counters, LEGACY_SHOW_INDEX).unwrap().is_some();
    assert_eq!(tx.open_table(LEGACY_SHOW_EPISODES).is_ok(), marker);
    marker
}

// Regression (t-286): a schema 5 card (show index without read flags)
// drains its old index in exact steps, across reopens, then rebuilds it
// with flags that follow marks on both sides of the cursor.
#[test]
fn schema_5_catalogue_drains_then_rebuilds_with_read_flags() {
    let image = Image::new();
    let mut cat = image.create();
    // Exactly two drain steps of entries: the third finds none left.
    let total = 2 * DRAIN as u64;
    for n in 0..total {
        add(&mut cat, 1 + n % 3, n, Some(1_700_000_000 + n as i64));
    }
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.mark_read(EpisodeId(5), &mut scratch).unwrap();
    cat.drop_read_flags();
    drop(cat);
    let mut cat = image.reopen();
    assert_eq!(
        cat.show_periods(SubscriptionId(1), None, |_, _, _| ()),
        Err(Error::InvalidState)
    );
    for step in 1..=3 {
        assert!(draining(&cat), "step {step}");
        assert!(!cat.index_shows(&mut scratch).unwrap());
        // The drain resumes after a reboot between its steps.
        drop(cat);
        cat = image.reopen();
    }
    assert!(!draining(&cat));
    assert_eq!(sizes(&cat).0, 0, "the rebuild starts empty");
    assert!(!cat.index_shows(&mut scratch).unwrap());
    assert!(!cat.index_shows(&mut scratch).unwrap());
    // Two steps indexed the first ids: mark one behind the cursor and one
    // ahead of it, then reboot mid-rebuild.
    cat.mark_read(EpisodeId(3), &mut scratch).unwrap();
    cat.mark_read(EpisodeId(total - 2), &mut scratch).unwrap();
    drop(cat);
    let mut cat = image.reopen();
    let steps = backfill(&mut cat);
    // `total / STEP` rebuild steps; the last one reports completion.
    assert_eq!(steps as usize, total as usize / STEP - 3);
    assert_eq!(flags(&mut cat), (total as usize, 0));
    assert_index_matches_scan(&mut cat, &[1, 2, 3]);
    // Show 3 holds ids 3, 6, …, 510: 170 episodes, two marked.
    assert_eq!(cat.unplayed(SubscriptionId(3)), Ok(168));
}
