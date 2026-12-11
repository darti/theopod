use super::*;
use crate::{
    catalogue::{EpisodeMetadata, MAX_SCAN_RECORDS},
    media_test_support::{HostMedia, root_for},
    test_support::Image,
};
use futures::executor::block_on;
use std::format;

// Regression (t-289): after the schema 4 migration the owner fills the show
// index through `Pending` steps; a listing asked before is refused without
// taking storage offline.
#[test]
fn index_shows_steps_until_done_and_an_early_listing_is_not_fatal() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        for n in 0..80 {
            let guid = format!("g{n}");
            let url = format!("https://x/{n}.mp3");
            let metadata = EpisodeMetadata {
                guid: Some(&guid),
                title: "t",
                enclosure: &url,
                description: None,
                published: Some(n),
                enclosure_bytes: None,
                duration_seconds: None,
            };
            cat.upsert(SubscriptionId(1), metadata, &mut scratch)
                .unwrap();
        }
        cat.drop_show_index();
        drop(cat);
        let cat = image.reopen();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        let early = owner.handle(Command::Shows(None), &mut scratch).await;
        assert!(matches!(early, Err(Error::Invalid)), "early listing");
        let mut pending = 0;
        loop {
            match owner.handle(Command::IndexShows, &mut scratch).await {
                Ok(Reply::Pending) => pending += 1,
                Ok(Reply::Done) => break,
                Ok(other) => panic!("{}", other.name()),
                Err(e) => panic!("{e:?}"),
            }
        }
        assert!(pending >= 2, "bounded steps: {pending}");
        let Reply::ShowEpisodes(page) = owner
            .handle(
                Command::ShowEpisodes {
                    show: SubscriptionId(1),
                    period: None,
                    before: None,
                },
                &mut scratch,
            )
            .await
            .unwrap()
        else {
            panic!("expected episode rows")
        };
        assert_eq!(page.rows.len(), MAX_SCAN_RECORDS);
        assert_eq!(page.rows[0].published, Some(79));
        assert!(page.resume.is_some());
    });
}
