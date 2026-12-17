//! Erase steps against corrupt counters, crashes and an unfollow (t-381).
use super::*;
use crate::{
    catalogue::*,
    media_test_support::{HostMedia, available, queued, root_for},
    tables::{COUNTERS, ERASE_END, ERASE_NEXT},
    test_support::Image,
    unfollow::{PurgeStep, purge_step},
};
use futures::executor::block_on;
use std::format;

/// Change the database behind the catalogue's back.
fn tamper(image: &Image, change: impl FnOnce(&mut redb::Table<&str, u64>)) {
    let db = redb::Database::builder()
        .create_with_backend(image.backend())
        .unwrap();
    let mut tx = db.begin_write().unwrap();
    tx.set_quick_repair(true);
    change(&mut tx.open_table(COUNTERS).unwrap());
    tx.commit().unwrap();
}

fn erase_to_end(cat: &mut Catalogue, media: &mut HostMedia) -> usize {
    let mut scratch = [0; MAX_RECORD_BYTES];
    for steps in 1..1_000 {
        match block_on(erase_step(cat, media, None, &mut scratch)).unwrap() {
            EraseStep::Done => return steps,
            EraseStep::Pending => {}
            EraseStep::Busy => panic!("unexpected busy step"),
        }
    }
    panic!("the erase did not end");
}

fn read(cat: &mut Catalogue, id: EpisodeId) -> bool {
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.get(id, &mut scratch).unwrap().unwrap().state.read
}

fn unread(cat: &mut Catalogue, n: usize) -> std::vec::Vec<EpisodeId> {
    let mut scratch = [0; MAX_RECORD_BYTES];
    (0..n)
        .map(|n| queued(cat, &format!("q{n}"), None, &mut scratch).id)
        .collect()
}

// Regression (t-381): a lone counter must not disable every download.
#[test]
fn a_lone_erase_counter_is_no_erase() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let ids = unread(&mut cat, 3);
    cat.erase_all().unwrap();
    drop(cat);
    tamper(&image, |counters| {
        counters.remove(ERASE_END).unwrap();
    });
    let mut cat = image.reopen();
    assert!(!cat.erasing(ids[0]).unwrap());
    assert_eq!(erase_to_end(&mut cat, &mut media), 1);
    assert!(!read(&mut cat, ids[0]));
    // A new request writes both counters again.
    cat.erase_all().unwrap();
    erase_to_end(&mut cat, &mut media);
    assert!(ids.iter().all(|&id| read(&mut cat, id)));
}

// Regression (t-381): a cursor past the end finishes the walk.
#[test]
fn a_cursor_past_the_end_ends_the_erase() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let ids = unread(&mut cat, 3);
    cat.erase_all().unwrap();
    drop(cat);
    tamper(&image, |counters| {
        counters.insert(ERASE_NEXT, 100).unwrap();
    });
    let mut cat = image.reopen();
    assert_eq!(erase_to_end(&mut cat, &mut media), 2);
    assert!(!read(&mut cat, ids[0]));
    assert!(!cat.erasing(ids[0]).unwrap());
}

#[test]
fn an_erase_step_not_planned_from_the_cursor_is_refused() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let ids = unread(&mut cat, 6);
    assert_eq!(
        cat.erase(&Erased::new(), 2, &mut scratch),
        Err(Error::InvalidState),
        "no erase in progress"
    );
    cat.erase_all().unwrap();
    block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    let commits = cat.commits();
    // Backwards, then an episode the cursor does not pass.
    assert_eq!(
        cat.erase(&Erased::new(), 1, &mut scratch),
        Err(Error::InvalidState)
    );
    let mut far = Erased::new();
    far.push(ids[5]).unwrap();
    assert_eq!(
        cat.erase(&far, ids[3].0, &mut scratch),
        Err(Error::InvalidState)
    );
    assert_eq!(cat.commits(), commits);
    assert!(!read(&mut cat, ids[5]));
    assert!(cat.erasing(ids[2]).unwrap());
}

// Regression (t-381): the unlink is durable before the commit; a step
// retried after the commit failed finds the file gone and still ends.
#[test]
fn a_step_retried_after_a_lost_commit_finds_the_file_gone() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    media.physical_sync = false;
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "a",
        Some(1),
        false,
        b"abc",
        &mut scratch,
    );
    cat.erase_all().unwrap();
    media.after_unlink = Some(image.disk.clone());
    assert!(block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).is_err());
    assert!(!media.path(id, false).exists());
    drop(cat);
    image.disk.state().fail_writes = false;
    let mut cat = image.reopen();
    media.reopen();
    assert!(cat.erasing(id).unwrap());
    erase_to_end(&mut cat, &mut media);
    let state = cat.get(id, &mut scratch).unwrap().unwrap().state;
    assert_eq!(state.audio, AudioState::Reclaimed);
    assert!(state.read);
}

// Regression (t-381): the erase leaves an unfollowed show's episodes to
// the purge, which forgets them with their files.
#[test]
fn the_erase_leaves_an_unfollowed_show_to_the_purge() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let gone = cat
        .follow("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001")
        .unwrap();
    let kept = cat
        .follow("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000002")
        .unwrap();
    let mut episode = |cat: &mut Catalogue, sub: SubscriptionId, n: u64| {
        let guid = format!("g{}-{n}", sub.0);
        cat.upsert(
            sub,
            EpisodeMetadata {
                guid: Some(&guid),
                title: "t",
                enclosure: "https://cdn.example/a.mp3",
                description: None,
                published: Some(i64::try_from(n).unwrap() * 86_400),
                enclosure_bytes: None,
                duration_seconds: None,
            },
            &mut scratch,
        )
        .unwrap()
        .id
    };
    let doomed: std::vec::Vec<_> = (0..3).map(|n| episode(&mut cat, gone, n)).collect();
    let other: std::vec::Vec<_> = (0..3).map(|n| episode(&mut cat, kept, n)).collect();
    cat.erase_all().unwrap();
    cat.unfollow(gone).unwrap();
    erase_to_end(&mut cat, &mut media);
    assert!(other.iter().all(|&id| read(&mut cat, id)));
    assert!(!read(&mut cat, doomed[0]), "left to the purge");
    let mut scratch = [0; MAX_RECORD_BYTES];
    while block_on(purge_step(&mut cat, &mut media, None)).unwrap() != PurgeStep::Done {}
    for id in doomed {
        assert!(cat.get(id, &mut scratch).unwrap().is_none());
    }
    assert_eq!(cat.unplayed(kept).unwrap(), 0);
}
