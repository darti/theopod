use super::*;
use crate::sync::Depth;
use crate::{
    media_test_support::{HostMedia, available, root_for},
    test_support::Image,
};
use futures::executor::block_on;

const FEED_A: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001";
const FEED_B: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000002";

fn listed(page: &ShowPage) -> std::vec::Vec<SubscriptionId> {
    page.rows.iter().map(|row| row.id).collect()
}

#[test]
fn unfollow_hides_the_show_and_purge_steps_wait_for_playback_then_forget_it() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut media = HostMedia::new(root_for(&image));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let a = cat.follow(FEED_A).unwrap();
        let b = cat.follow(FEED_B).unwrap();
        // `available` files its episode under subscription 1: show `a`.
        let id = available(
            &mut cat,
            &mut media,
            "p",
            Some(1),
            false,
            b"play",
            &mut scratch,
        );
        let path = media.path(id, false);
        let mut owner = Runtime::new(cat, media);
        owner.set_chunk_allocator(&allocator_api2::alloc::Global);
        owner
            .handle(Command::PlayStart(Some(id)), &mut scratch)
            .await
            .unwrap();

        let reply = owner.handle(Command::Unfollow(a), &mut scratch).await;
        assert!(matches!(reply, Ok(Reply::Done)));
        let Ok(Reply::Shows(page)) = owner.handle(Command::Shows(None), &mut scratch).await else {
            panic!("shows")
        };
        assert_eq!(listed(&page), [b]);
        let again = owner.handle(Command::Unfollow(a), &mut scratch).await;
        assert!(matches!(again, Err(Error::Invalid)), "a second unfollow");

        let busy = owner.handle(Command::PurgeStep, &mut scratch).await;
        assert!(matches!(busy, Ok(Reply::Busy)), "the playing episode");
        assert!(path.exists());
        owner
            .handle(
                Command::PlayStop {
                    id,
                    position: 0,
                    finished: false,
                },
                &mut scratch,
            )
            .await
            .unwrap();
        let mut steps = 0;
        loop {
            match owner.handle(Command::PurgeStep, &mut scratch).await {
                Ok(Reply::Pending) => steps += 1,
                Ok(Reply::Done) => break,
                Ok(other) => panic!("{}", other.name()),
                Err(e) => panic!("{e:?}"),
            }
            assert!(steps < 100, "the purge did not end");
        }
        assert!(!path.exists());
        assert_eq!(owner.catalogue.subscription_rows(a), 0);
        let done = owner.handle(Command::PurgeStep, &mut scratch).await;
        assert!(matches!(done, Ok(Reply::Done)), "nothing left");
    });
}

#[test]
fn unfollow_of_an_unknown_show_is_rejected_without_disabling_the_owner() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let a = cat.follow(FEED_A).unwrap();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let unknown = SubscriptionId(a.0 + 1);
        let reply = owner.handle(Command::Unfollow(unknown), &mut scratch).await;
        assert!(matches!(reply, Err(Error::Invalid)));
        let Ok(Reply::Shows(page)) = owner.handle(Command::Shows(None), &mut scratch).await else {
            panic!("the owner stays enabled")
        };
        assert_eq!(listed(&page), [a]);
    });
}

// Regression (t-373): a show unfollowed mid-sync refuses the sync's writes;
// the network task aborts the session, finds the show gone from the
// subscription cursor and goes on with the next one.
#[test]
fn a_sync_refused_by_an_unfollow_aborts_and_the_cursor_skips_the_show() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let a = cat.follow(FEED_A).unwrap();
        let b = cat.follow(FEED_B).unwrap();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let start = Command::SyncStart(a, FEED_A.try_into().unwrap(), Depth::Full);
        owner.handle(start, &mut scratch).await.unwrap();
        let headers = Command::SyncHeaders {
            status: 200,
            etag: Default::default(),
            modified: Default::default(),
        };
        owner.handle(headers, &mut scratch).await.unwrap();
        owner
            .handle(Command::Unfollow(a), &mut scratch)
            .await
            .unwrap();
        let rows = owner.catalogue.subscription_rows(a);
        let xml = b"<rss><channel><item><guid>one</guid><title>Episode</title><enclosure url=\"https://media.radiofrance-podcast.net/audio.mp3\" length=\"4\"/></item></channel></rss>";
        let chunk = Command::SyncChunk(heapless::Vec::from_slice(xml).unwrap());
        let refused = owner.handle(chunk, &mut scratch).await;
        assert!(
            matches!(refused, Err(Error::Invalid)),
            "the write is refused"
        );

        let abort = owner.handle(Command::Abort, &mut scratch).await;
        assert!(matches!(abort, Ok(Reply::Done)));
        let Ok(Reply::Subscription(next)) = owner
            .handle(Command::Subscription(None), &mut scratch)
            .await
        else {
            panic!("subscription")
        };
        assert_eq!(next.map(|s| s.id), Some(b), "the cursor skips the show");
        let start = Command::SyncStart(b, FEED_B.try_into().unwrap(), Depth::Full);
        let next = owner.handle(start, &mut scratch).await;
        assert!(matches!(next, Ok(Reply::Done)), "the next sync starts");
        assert_eq!(
            owner.catalogue.subscription_rows(a),
            rows,
            "nothing written for the show"
        );
    });
}

// Regression (t-373): the owner hands its download in flight to the purge,
// which waits for it instead of unlinking the temp file under the writer.
#[test]
fn purge_step_is_busy_while_the_owner_downloads_an_episode_of_the_show() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let a = cat.follow(FEED_A).unwrap();
        let id = cat
            .upsert(
                a,
                EpisodeMetadata {
                    guid: Some("in-flight"),
                    title: "In flight",
                    enclosure: "https://media.radiofrance-podcast.net/audio.mp3",
                    description: None,
                    published: None,
                    enclosure_bytes: None,
                    duration_seconds: None,
                },
                &mut scratch,
            )
            .unwrap()
            .id;
        let job = DownloadJob::from_episode(cat.get(id, &mut scratch).unwrap().unwrap()).unwrap();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        owner
            .handle(Command::DownloadStart(job), &mut scratch)
            .await
            .unwrap();
        let headers = Command::DownloadHeaders {
            status: 200,
            length: None,
            range: None,
            etag: Default::default(),
            modified: Default::default(),
        };
        owner.handle(headers, &mut scratch).await.unwrap();
        let chunk = Command::DownloadChunk(crate::test_support::audio_chunk(b"part"));
        owner.handle(chunk, &mut scratch).await.unwrap();
        let temp = owner.media.path(id, true);
        assert!(temp.exists(), "the download writes its temp file");

        owner
            .handle(Command::Unfollow(a), &mut scratch)
            .await
            .unwrap();
        let busy = owner.handle(Command::PurgeStep, &mut scratch).await;
        assert!(matches!(busy, Ok(Reply::Busy)), "the episode downloading");
        assert!(temp.exists(), "the writer's file stays");

        owner.handle(Command::Abort, &mut scratch).await.unwrap();
        let mut steps = 0;
        while !matches!(
            owner.handle(Command::PurgeStep, &mut scratch).await,
            Ok(Reply::Done)
        ) {
            steps += 1;
            assert!(steps < 100, "the purge did not end");
        }
        assert!(!temp.exists());
        assert_eq!(owner.catalogue.subscription_rows(a), 0);
    });
}
