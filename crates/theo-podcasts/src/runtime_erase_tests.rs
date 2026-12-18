use super::*;
use crate::{
    media_test_support::{HostMedia, available, root_for},
    test_support::Image,
};
use futures::executor::block_on;

const FEED: &str = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001";

/// Send `EraseStep` until `Done`; panics on anything but `Pending`.
async fn erase_to_end<M: MediaStore>(owner: &mut Runtime<M>, scratch: &mut [u8]) {
    let mut steps = 0;
    loop {
        match owner.handle(Command::EraseStep, scratch).await {
            Ok(Reply::Pending) => steps += 1,
            Ok(Reply::Done) => return,
            Ok(other) => panic!("{}", other.name()),
            Err(e) => panic!("{e:?}"),
        }
        assert!(steps < 100, "the erase did not end");
    }
}

fn state(owner: &mut Runtime<HostMedia>, id: EpisodeId) -> EpisodeState {
    let mut scratch = [0; MAX_RECORD_BYTES];
    owner
        .catalogue
        .get(id, &mut scratch)
        .unwrap()
        .unwrap()
        .state
}

#[test]
fn erase_step_without_a_request_is_done() {
    block_on(async {
        let image = Image::new();
        let cat = image.create();
        let mut owner = Runtime::new(cat, HostMedia::new(root_for(&image)));
        let mut scratch = [0; MAX_RECORD_BYTES];
        let reply = owner.handle(Command::EraseStep, &mut scratch).await;
        assert!(matches!(reply, Ok(Reply::Done)));
    });
}

#[test]
fn erase_all_waits_for_playback_then_deletes_the_audio_and_marks_it_read() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut media = HostMedia::new(root_for(&image));
        let mut scratch = [0; MAX_RECORD_BYTES];
        cat.follow(FEED).unwrap();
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

        let reply = owner.handle(Command::EraseAll, &mut scratch).await;
        assert!(matches!(reply, Ok(Reply::Done)));
        let busy = owner.handle(Command::EraseStep, &mut scratch).await;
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
        erase_to_end(&mut owner, &mut scratch).await;
        assert!(!path.exists());
        let erased = state(&mut owner, id);
        assert!(erased.read);
        assert_eq!(erased.audio, AudioState::Reclaimed);
        let done = owner.handle(Command::EraseStep, &mut scratch).await;
        assert!(matches!(done, Ok(Reply::Done)), "nothing left");
    });
}

// Regression (t-382): the owner hands its download in flight to the erase,
// which waits for it instead of unlinking the temp file under the writer.
#[test]
fn erase_step_is_busy_while_the_owner_downloads_an_episode() {
    block_on(async {
        let image = Image::new();
        let mut cat = image.create();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let show = cat.follow(FEED).unwrap();
        let id = cat
            .upsert(
                show,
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

        owner.handle(Command::EraseAll, &mut scratch).await.unwrap();
        let busy = owner.handle(Command::EraseStep, &mut scratch).await;
        assert!(matches!(busy, Ok(Reply::Busy)), "the episode downloading");
        assert!(temp.exists(), "the writer's file stays");

        owner.handle(Command::Abort, &mut scratch).await.unwrap();
        erase_to_end(&mut owner, &mut scratch).await;
        assert!(!temp.exists());
        let erased = state(&mut owner, id);
        assert!(erased.read);
        assert_eq!(erased.audio, AudioState::Missing);
    });
}
