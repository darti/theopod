use super::*;
use crate::tables::{
    COUNTERS, EPISODE_IDENTITY, LEGACY_SHOW_EPISODES, LEGACY_SHOW_INDEX, PRUNABLE, SHOW_INDEX,
};
use crate::{
    catalogue::*,
    cover::{COVER_BYTES, COVER_CHUNK},
    media::MediaStore,
    media_test_support::{Disk, HostMedia, available, root_for},
    sync::Checkpoint,
    test_support::Image,
};
use futures::executor::block_on;
use heapless::String as HString;
use std::{format, string::String, vec::Vec};

pub(super) fn feed(n: u64) -> String {
    format!("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-{n:012}")
}

/// Follow show `n` with a sync checkpoint and a stored cover.
pub(super) fn follow(cat: &mut Catalogue, n: u64) -> SubscriptionId {
    let feed = feed(n);
    let id = cat.follow(&feed).unwrap();
    let checkpoint = Checkpoint {
        feed: HString::try_from(feed.as_str()).unwrap(),
        etag: HString::new(),
        last_modified: HString::new(),
        pages: 1,
        generation: 1,
        title: HString::try_from("Show").unwrap(),
        cover: HString::try_from("https://www.radiofrance.fr/c.jpg").unwrap(),
        current: true,
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.save_sync_checkpoint(id, &checkpoint, &mut scratch)
        .unwrap();
    cat.begin_cover(id).unwrap();
    let pixels = [1; COVER_BYTES];
    for (index, chunk) in pixels.chunks(COVER_CHUNK).enumerate() {
        cat.put_cover_chunk(id, u8::try_from(index).unwrap(), chunk)
            .unwrap();
    }
    cat.finish_cover(id, "https://www.radiofrance.fr/c.jpg")
        .unwrap();
    id
}

/// Episode `n` of `sub`, published on day `n`, marked read if `read`.
fn episode(cat: &mut Catalogue, sub: SubscriptionId, n: u64, read: bool) -> EpisodeId {
    let guid = format!("g{}-{n}", sub.0);
    let url = format!("https://cdn.example/{}/{n}.mp3", sub.0);
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = cat
        .upsert(
            sub,
            EpisodeMetadata {
                guid: Some(&guid),
                title: "t",
                enclosure: &url,
                description: None,
                published: Some(i64::try_from(n).unwrap() * 86_400),
                enclosure_bytes: None,
                duration_seconds: None,
            },
            &mut scratch,
        )
        .unwrap()
        .id;
    if read {
        cat.mark_read(id, &mut scratch).unwrap();
    }
    id
}

/// Run purge steps until done, each at most one commit; returns the steps.
pub(super) fn purge_all<M: MediaStore>(cat: &mut Catalogue, media: &mut M) -> usize
where
    M::Error: core::fmt::Debug,
{
    for steps in 1..10_000 {
        let commits = cat.commits();
        let step = block_on(purge_step(cat, media, None)).unwrap();
        assert!(cat.commits() - commits <= 1, "one commit per step");
        match step {
            PurgeStep::Done => return steps,
            PurgeStep::Pending => {}
            PurgeStep::Busy => panic!("unexpected busy step"),
        }
    }
    panic!("the purge did not end");
}

fn listed(cat: &mut Catalogue) -> Vec<SubscriptionId> {
    let mut out = Vec::new();
    let mut after = None;
    while let Some(sub) = cat.next_subscription(after).unwrap() {
        after = Some(sub.id);
        out.push(sub.id);
    }
    out
}

#[test]
fn unfollow_removes_the_show_in_one_commit_and_a_new_follow_gets_a_new_id() {
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    episode(&mut cat, a, 1, false);
    episode(&mut cat, b, 1, false);
    let commits = cat.commits();
    cat.unfollow(a).unwrap();
    assert_eq!(cat.commits() - commits, 1);
    assert_eq!(listed(&mut cat), [b]);
    assert_eq!(cat.unfollowing().unwrap(), Some(a));
    let mut scratch = [0; MAX_RECORD_BYTES];
    assert!(cat.sync_checkpoint(a, &mut scratch).unwrap().is_none());
    assert_eq!(cat.cover_chunk(a, 0, &mut scratch).unwrap(), None);
    assert_eq!(cat.unplayed(a).unwrap(), 0);
    let again = cat.follow(&feed(1)).unwrap();
    assert_ne!(again, a);
    assert_ne!(again, b);
}

#[test]
fn unfollow_of_an_unknown_show_is_not_found_and_commits_nothing() {
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    let commits = cat.commits();
    assert_eq!(cat.unfollow(SubscriptionId(0)), Err(Error::NotFound));
    assert_eq!(cat.unfollow(SubscriptionId(9)), Err(Error::NotFound));
    assert_eq!(cat.commits(), commits);
    cat.unfollow(a).unwrap();
    assert_eq!(cat.unfollow(a), Err(Error::NotFound));
    assert_eq!(cat.unfollowing().unwrap(), Some(a));
}

#[test]
fn purge_forgets_every_episode_of_the_show_and_keeps_the_others() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    let kept: Vec<_> = (1..=3).map(|n| episode(&mut cat, b, n, false)).collect();
    // Past the cap, `a` (the largest) loses its oldest episodes to pruning:
    // their identities stay as tombstones.
    cat.set_limit(40);
    let gone: Vec<_> = (1..=44)
        .map(|n| episode(&mut cat, a, n, n % 2 == 0))
        .collect();
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.save_playback_position(gone[43], 1234, &mut scratch)
        .unwrap();
    assert!(cat.subscription_rows(a) > 44);
    let live = gone.iter().filter(|&&id| cat.episode_rows(id) > 0).count();
    let before: Vec<_> = kept.iter().map(|&id| cat.episode_rows(id)).collect();
    let b_rows = cat.subscription_rows(b);
    cat.unfollow(a).unwrap();
    let steps = purge_all(&mut cat, &mut media);
    assert!(
        steps > live.div_ceil(PURGE_EPISODES),
        "bounded steps: {steps}"
    );
    assert_eq!(cat.subscription_rows(a), 0);
    for &id in &gone {
        assert_eq!(cat.episode_rows(id), 0, "episode {id:?}");
    }
    assert_eq!(cat.unfollowing().unwrap(), None);
    let after: Vec<_> = kept.iter().map(|&id| cat.episode_rows(id)).collect();
    assert_eq!(after, before);
    assert_eq!(cat.subscription_rows(b), b_rows);
    assert_eq!(cat.unplayed(b).unwrap(), 3);
    let mut shown = 0;
    cat.show_episodes(b, None, None, &mut scratch, |_| shown += 1)
        .unwrap();
    assert_eq!(shown, 3);
    let commits = cat.commits();
    assert!(matches!(
        block_on(purge_step(&mut cat, &mut media, None)),
        Ok(PurgeStep::Done)
    ));
    assert_eq!(cat.commits(), commits);
}

#[test]
fn purge_deletes_the_audio_and_partial_downloads_of_the_show() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    // `available` files its episodes under subscription 1.
    assert_eq!(a, SubscriptionId(1));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let read = available(
        &mut cat,
        &mut media,
        "r",
        Some(1),
        true,
        b"read",
        &mut scratch,
    );
    let unread = available(
        &mut cat,
        &mut media,
        "u",
        Some(2),
        false,
        b"new",
        &mut scratch,
    );
    let partial = episode(&mut cat, a, 3, false);
    cat.transition_audio(partial, AudioState::Queued, &mut scratch)
        .unwrap();
    cat.transition_audio(partial, AudioState::Downloading, &mut scratch)
        .unwrap();
    std::fs::write(media.path(partial, true), b"part").unwrap();
    cat.unfollow(a).unwrap();
    purge_all(&mut cat, &mut media);
    for id in [read, unread, partial] {
        assert!(!media.path(id, false).exists());
        assert!(!media.path(id, true).exists());
        assert_eq!(cat.episode_rows(id), 0);
    }
    assert_eq!(cat.subscription_rows(a), 0);
}

#[test]
fn purge_waits_while_an_episode_of_the_show_is_leased() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "p",
        Some(1),
        false,
        b"play",
        &mut scratch,
    );
    media.lease(Some(id));
    cat.unfollow(a).unwrap();
    let commits = cat.commits();
    assert!(matches!(
        block_on(purge_step(&mut cat, &mut media, None)),
        Ok(PurgeStep::Busy)
    ));
    assert_eq!(cat.commits(), commits);
    assert!(media.path(id, false).exists());
    media.lease(None);
    purge_all(&mut cat, &mut media);
    assert!(!media.path(id, false).exists());
    assert_eq!(cat.subscription_rows(a), 0);
}

// Regression (t-373): a purge step must not unlink the temp file of the
// download in flight; it waits like for a lease.
#[test]
fn purge_waits_while_an_episode_of_the_show_is_downloading() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "d",
        Some(1),
        false,
        b"part",
        &mut scratch,
    );
    cat.unfollow(a).unwrap();
    let commits = cat.commits();
    assert!(matches!(
        block_on(purge_step(&mut cat, &mut media, Some(id))),
        Ok(PurgeStep::Busy)
    ));
    assert_eq!(cat.commits(), commits);
    assert!(media.path(id, false).exists());
    purge_all(&mut cat, &mut media);
    assert!(!media.path(id, false).exists());
    assert_eq!(cat.subscription_rows(a), 0);
}

#[test]
fn purge_resumes_after_a_reboot() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    for n in 1..=40 {
        episode(&mut cat, a, n, false);
    }
    cat.unfollow(a).unwrap();
    assert!(matches!(
        block_on(purge_step(&mut cat, &mut media, None)),
        Ok(PurgeStep::Pending)
    ));
    drop(cat);
    image.crash();
    let mut cat = image.reopen();
    assert_eq!(cat.unfollowing().unwrap(), Some(a));
    assert_eq!(listed(&mut cat), [b]);
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
    assert_eq!(cat.unfollowing().unwrap(), None);
}

#[test]
fn two_unfollowed_shows_are_purged_one_after_the_other() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    for n in 1..=20 {
        episode(&mut cat, a, n, false);
        episode(&mut cat, b, n, true);
    }
    cat.unfollow(b).unwrap();
    cat.unfollow(a).unwrap();
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
    assert_eq!(cat.subscription_rows(b), 0);
    assert!(listed(&mut cat).is_empty());
}

#[test]
fn purge_frees_the_units_of_the_show() {
    use crate::{unit_media::UnitMedia, units::UNIT_SECTORS};
    use allocator_api2::alloc::Global;
    const UNITS: u32 = 64;
    let image = Image::new();
    let mut cat = image.create();
    let disk = Disk::counting(UNITS * UNIT_SECTORS);
    let mut media = UnitMedia::open_in(&mut cat, disk, UNITS, Global).unwrap();
    let a = follow(&mut cat, 1);
    let free = block_on(media.space(&mut cat)).unwrap().free;
    let id = episode(&mut cat, a, 1, false);
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.transition_audio(id, AudioState::Queued, &mut scratch)
        .unwrap();
    cat.transition_audio(id, AudioState::Downloading, &mut scratch)
        .unwrap();
    block_on(async {
        media.reset_temp(&mut cat, id, None).await.unwrap();
        media.append_temp(&mut cat, id, &[7; 512]).await.unwrap();
        media.publish_temp(&mut cat, id).await.unwrap();
    });
    cat.finish_download(id, 512, &mut scratch).unwrap();
    assert!(block_on(media.space(&mut cat)).unwrap().free < free);
    cat.unfollow(a).unwrap();
    purge_all(&mut cat, &mut media);
    assert_eq!(block_on(media.space(&mut cat)).unwrap().free, free);
    assert_eq!(cat.episode_rows(id), 0);
}

// Regression (t-371): unfollowing the only show of the 5,000-episode scale
// target, and every purge step after it, fit a podcast request's budget on
// a cold cache.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn unfollow_steps_stay_within_the_io_budget() {
    use crate::scale_tests::{REQUEST_COMMANDS, chill, fill_dated};
    let within_budget = |what: &str, image: &Image| {
        let s = image.disk.state();
        std::eprintln!("{what}: {} reads + {} writes", s.reads, s.writes);
        assert!(
            s.reads + s.writes <= REQUEST_COMMANDS,
            "{what}: {} reads + {} writes",
            s.reads,
            s.writes
        );
    };
    let image = fill_dated(1);
    let mut cat = image.reopen();
    let a = follow(&mut cat, 1);
    assert_eq!(a, SubscriptionId(1));
    drop(cat);
    let mut cat = chill(&image);
    image.disk.reset_counters();
    cat.unfollow(a).unwrap();
    within_budget("unfollow", &image);
    let mut media = HostMedia::new(root_for(&image));
    let mut steps = 0u32;
    loop {
        let cold = steps < 3 || steps.is_multiple_of(64);
        let mut cat = if cold { chill(&image) } else { image.reopen() };
        image.disk.reset_counters();
        let step = block_on(purge_step(&mut cat, &mut media, None)).unwrap();
        if cold {
            within_budget(&format!("purge step {steps}"), &image);
        }
        steps += 1;
        match step {
            PurgeStep::Done => break,
            PurgeStep::Pending => {}
            PurgeStep::Busy => panic!("unexpected busy step"),
        }
    }
    std::eprintln!("unfollow of 5,000 episodes: {steps} steps");
    assert_eq!(image.reopen().subscription_rows(a), 0);
}

/// Commit `write` in its own transaction, outside the catalogue's API.
fn raw(cat: &mut Catalogue, write: impl FnOnce(&redb::WriteTransaction)) {
    let tx = cat.db.begin_write().unwrap();
    write(&tx);
    tx.commit().unwrap();
}

#[test]
fn purge_keeps_another_shows_episode_and_drops_dangling_identities() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    episode(&mut cat, a, 1, false);
    let theirs = episode(&mut cat, b, 1, false);
    raw(&mut cat, |tx| {
        let mut identities = tx.open_table(EPISODE_IDENTITY).unwrap();
        identities.insert((a.0, 0, [7; 32]), theirs.0).unwrap();
        identities.insert((a.0, 0, [8; 32]), 999_999).unwrap();
    });
    let before = cat.episode_rows(theirs);
    cat.unfollow(a).unwrap();
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
    assert_eq!(cat.episode_rows(theirs), before);
}

#[test]
fn purge_sweeps_stale_index_entries_and_the_legacy_index() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let b = follow(&mut cat, 2);
    episode(&mut cat, a, 1, false);
    let theirs = episode(&mut cat, b, 1, false);
    raw(&mut cat, |tx| {
        tx.open_table(COUNTERS)
            .unwrap()
            .insert(LEGACY_SHOW_INDEX, 1)
            .unwrap();
        let mut prunable = tx.open_table(PRUNABLE).unwrap();
        let mut index = tx.open_table(SHOW_INDEX).unwrap();
        let mut legacy = tx.open_table(LEGACY_SHOW_EPISODES).unwrap();
        // More stale entries than one sweep step takes, for both shows.
        for n in 0..40 {
            for sub in [a.0, b.0] {
                let key = (sub, 0, n, 1_000_000 + u64::try_from(n).unwrap());
                prunable.insert(key, ()).unwrap();
                index.insert(key, 0).unwrap();
                legacy.insert(key, ()).unwrap();
            }
        }
    });
    let b_rows = cat.subscription_rows(b);
    let theirs_rows = cat.episode_rows(theirs);
    cat.unfollow(a).unwrap();
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
    assert_eq!(cat.subscription_rows(b), b_rows);
    assert_eq!(cat.episode_rows(theirs), theirs_rows);
}

#[test]
fn purge_of_a_show_followed_again_keeps_the_new_follow() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    for n in 1..=10 {
        episode(&mut cat, a, n, false);
    }
    cat.unfollow(a).unwrap();
    assert!(matches!(
        block_on(purge_step(&mut cat, &mut media, None)),
        Ok(PurgeStep::Pending)
    ));
    let again = cat.follow(&feed(1)).unwrap();
    let fresh: Vec<_> = (1..=10)
        .map(|n| episode(&mut cat, again, n, false))
        .collect();
    let rows = cat.subscription_rows(again);
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
    assert_eq!(cat.subscription_rows(again), rows);
    assert_eq!(listed(&mut cat), [again]);
    assert_eq!(cat.unplayed(again).unwrap(), 10);
    for id in fresh {
        assert!(cat.episode_rows(id) > 0);
    }
}

#[test]
fn purge_forgets_the_rest_of_the_show_before_waiting_on_a_lease() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let mut scratch = [0; MAX_RECORD_BYTES];
    let leased = available(
        &mut cat,
        &mut media,
        "p",
        Some(1),
        false,
        b"play",
        &mut scratch,
    );
    let others: Vec<_> = (2..=9).map(|n| episode(&mut cat, a, n, false)).collect();
    media.lease(Some(leased));
    cat.unfollow(a).unwrap();
    loop {
        match block_on(purge_step(&mut cat, &mut media, None)).unwrap() {
            PurgeStep::Pending => {}
            PurgeStep::Busy => break,
            PurgeStep::Done => panic!("done while an episode is leased"),
        }
    }
    // Hash order decides how much went before the lease stopped the purge;
    // the leased episode and its audio are still there.
    assert!(cat.episode_rows(leased) > 0);
    assert!(media.path(leased, false).exists());
    media.lease(None);
    purge_all(&mut cat, &mut media);
    assert!(!media.path(leased, false).exists());
    for id in others {
        assert_eq!(cat.episode_rows(id), 0);
    }
    assert_eq!(cat.subscription_rows(a), 0);
}

#[test]
fn reformatted_region_frees_every_media_unit() {
    // Regression (t-445): the factory reset formats only the catalogue
    // region; the media units must come back free from the empty catalogue.
    use crate::{unit_media::UnitMedia, units::UNIT_SECTORS};
    use allocator_api2::alloc::Global;
    const UNITS: u32 = 64;
    let image = Image::new();
    let mut cat = image.create();
    let mut media = UnitMedia::open_in(
        &mut cat,
        Disk::counting(UNITS * UNIT_SECTORS),
        UNITS,
        Global,
    )
    .unwrap();
    let free = block_on(media.space(&mut cat)).unwrap().free;
    let a = follow(&mut cat, 1);
    let id = episode(&mut cat, a, 1, false);
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.transition_audio(id, AudioState::Queued, &mut scratch)
        .unwrap();
    cat.transition_audio(id, AudioState::Downloading, &mut scratch)
        .unwrap();
    block_on(async {
        media.reset_temp(&mut cat, id, None).await.unwrap();
        media.append_temp(&mut cat, id, &[7; 512]).await.unwrap();
        media.publish_temp(&mut cat, id).await.unwrap();
    });
    cat.finish_download(id, 512, &mut scratch).unwrap();
    assert!(block_on(media.space(&mut cat)).unwrap().free < free);
    drop((media, cat));

    theo_storage::redb_backend::RegionBackend::format(&mut image.disk.clone()).unwrap();

    let mut cat = image.reopen();
    let mut media = UnitMedia::open_in(
        &mut cat,
        Disk::counting(UNITS * UNIT_SECTORS),
        UNITS,
        Global,
    )
    .unwrap();
    assert_eq!(block_on(media.space(&mut cat)).unwrap().free, free);
    assert_eq!(cat.episode_rows(id), 0);
}
