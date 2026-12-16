//! Writes in flight when a show is unfollowed are refused (t-372).
use super::tests::{feed, follow, purge_all};
use crate::{
    catalogue::*,
    cover::COVER_CHUNK,
    download::{ChunkOutcome, DownloadOutcome, Start},
    media_test_support::{HostMedia, queued, root_for, start_all},
    reclaim::Reclaim,
    resume::Resume,
    sync::Checkpoint,
    test_support::Image,
};
use futures::executor::block_on;
use heapless::String as HString;

fn metadata(guid: &str) -> EpisodeMetadata<'_> {
    EpisodeMetadata {
        guid: Some(guid),
        title: "t",
        enclosure: "https://cdn.example/a.mp3",
        description: None,
        published: Some(86_400),
        enclosure_bytes: None,
        duration_seconds: None,
    }
}

// Regression (t-372): a sync page arriving after the unfollow would recreate
// episodes, identities and counts under a removed id no purge would find.
#[test]
fn upsert_into_an_unfollowed_show_is_not_found_and_writes_nothing() {
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    cat.unfollow(a).unwrap();
    let rows = cat.subscription_rows(a);
    let commits = cat.commits();
    let mut scratch = [0; MAX_RECORD_BYTES];
    assert_eq!(
        cat.upsert(a, metadata("late"), &mut scratch).map(|_| ()),
        Err(Error::NotFound)
    );
    assert_eq!(cat.commits(), commits);
    assert_eq!(cat.subscription_rows(a), rows);
}

#[test]
fn upsert_into_the_next_unallocated_id_is_not_refused() {
    // Only unfollowed ids are refused; catalogue tests write under ids they
    // never followed.
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    cat.unfollow(a).unwrap();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let next = SubscriptionId(a.0 + 1);
    assert!(
        cat.upsert(next, metadata("x"), &mut scratch)
            .unwrap()
            .created
    );
    assert!(!cat.show_removed(next).unwrap());
    assert!(cat.show_removed(a).unwrap());
}

// Regression (t-372): writes racing the unfollow that the guards do not
// refuse (reading, an audio transition) recount the show; the purge end
// forgets those counts again.
#[test]
fn state_writes_after_the_unfollow_leave_no_rows_after_the_purge() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    assert_eq!(a, SubscriptionId(1));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let read = queued(&mut cat, "r", None, &mut scratch).id;
    let moved = queued(&mut cat, "m", None, &mut scratch).id;
    cat.unfollow(a).unwrap();
    cat.mark_read(read, &mut scratch).unwrap();
    cat.transition_audio(moved, AudioState::Missing, &mut scratch)
        .unwrap();
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
}

// Regression (t-372): a sync ending after the unfollow would write the
// checkpoint, and sweep the tombstones, of a removed show.
#[test]
fn sync_writes_to_an_unfollowed_show_are_not_found() {
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    cat.unfollow(a).unwrap();
    let commits = cat.commits();
    let checkpoint = Checkpoint {
        feed: HString::try_from(feed(1).as_str()).unwrap(),
        etag: HString::new(),
        last_modified: HString::new(),
        pages: 1,
        generation: 2,
        title: HString::try_from("Show").unwrap(),
        cover: HString::new(),
        current: true,
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    assert_eq!(
        cat.save_sync_checkpoint(a, &checkpoint, &mut scratch),
        Err(Error::NotFound)
    );
    assert_eq!(
        cat.sweep_tombstones(a, None, |_| false).map(|_| ()),
        Err(Error::NotFound)
    );
    assert_eq!(cat.commits(), commits);
    assert!(cat.sync_checkpoint(a, &mut scratch).unwrap().is_none());
}

// Regression (t-372): a cover download finishing after the unfollow would
// store pixels no purge removes.
#[test]
fn cover_writes_to_an_unfollowed_show_are_not_found() {
    let image = Image::new();
    let mut cat = image.create();
    let a = follow(&mut cat, 1);
    cat.unfollow(a).unwrap();
    let commits = cat.commits();
    assert_eq!(cat.begin_cover(a), Err(Error::NotFound));
    assert_eq!(
        cat.put_cover_chunk(a, 0, &[1; COVER_CHUNK]),
        Err(Error::NotFound)
    );
    assert_eq!(
        cat.finish_cover(a, "https://www.radiofrance.fr/c.jpg"),
        Err(Error::NotFound)
    );
    assert_eq!(cat.commits(), commits);
    assert_eq!(cat.subscription_rows(a), 1, "only the marker");
}

// Regression (t-372): a cover begun before the unfollow cannot store its
// remaining chunks or complete; the purge removes what it had written.
#[test]
fn a_cover_in_flight_at_the_unfollow_is_refused_then_purged() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    cat.begin_cover(a).unwrap();
    cat.put_cover_chunk(a, 0, &[1; COVER_CHUNK]).unwrap();
    cat.unfollow(a).unwrap();
    assert_eq!(
        cat.put_cover_chunk(a, 1, &[1; COVER_CHUNK]),
        Err(Error::NotFound)
    );
    assert_eq!(
        cat.finish_cover(a, "https://www.radiofrance.fr/c.jpg"),
        Err(Error::NotFound)
    );
    purge_all(&mut cat, &mut media);
    assert_eq!(cat.subscription_rows(a), 0);
}

// Regression (t-372): a queued episode of an unfollowed show is not
// downloaded; one downloading is neither published nor made available,
// and the purge takes its partial file.
#[test]
fn downloads_of_an_unfollowed_show_are_skipped_or_left_to_the_purge() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let a = follow(&mut cat, 1);
    let id = block_on(async {
        // `queued` files its episodes under subscription 1.
        assert_eq!(a, SubscriptionId(1));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let running = queued(&mut cat, "d", Some(3), &mut scratch);
        let id = running.id;
        let waiting = queued(&mut cat, "q", None, &mut scratch);
        let Start::Ready(mut session) = start_all(&mut cat, &mut media, running, &mut scratch)
            .await
            .unwrap()
        else {
            panic!("not started")
        };
        session
            .response(200, Some(3), None, None, &mut Resume::new())
            .unwrap();
        assert_eq!(
            session
                .push(
                    &mut cat,
                    &mut media,
                    &mut Reclaim::new(),
                    b"abc",
                    &mut scratch
                )
                .await
                .unwrap(),
            ChunkOutcome::Written
        );
        cat.unfollow(a).unwrap();
        assert!(matches!(
            start_all(&mut cat, &mut media, waiting, &mut scratch).await,
            Ok(Start::Skip)
        ));
        assert_eq!(
            session
                .finish(&mut cat, &mut media, true, &mut scratch)
                .await
                .unwrap(),
            DownloadOutcome::RetryLater
        );
        assert!(!media.path(id, false).exists(), "not published");
        assert!(media.path(id, true).exists());
        let episode = cat.get(id, &mut scratch).unwrap().unwrap();
        assert_eq!(episode.state.audio, AudioState::Downloading);
        // The catalogue refuses the end too, should a caller skip the check.
        let commits = cat.commits();
        assert_eq!(
            cat.finish_download(id, 3, &mut scratch),
            Err(Error::NotFound)
        );
        assert_eq!(cat.commits(), commits);
        id
    });
    purge_all(&mut cat, &mut media);
    assert!(!media.path(id, true).exists());
    assert_eq!(cat.subscription_rows(a), 0);
}
