use super::*;
use crate::{
    cover::{COVER_BYTES, COVER_CHUNK, COVER_CHUNKS},
    media_test_support::{HostMedia, root_for},
    sync::Checkpoint,
    test_support::Image,
};
use futures::executor::block_on;
use speculoos::prelude::*;
use std::vec::Vec as StdVec;

const URL: &str = "https://www.radiofrance.fr/s3/cover.jpg";

/// A runtime over a fresh catalogue with one show whose checkpoint carries
/// `URL` as its cover.
fn owner() -> (Runtime<HostMedia>, SubscriptionId) {
    let image = Image::new();
    let mut cat = image.create();
    let feed = "https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-000000000001";
    let id = cat.follow(feed).unwrap();
    let checkpoint = Checkpoint {
        feed: String::try_from(feed).unwrap(),
        etag: String::new(),
        last_modified: String::new(),
        pages: 1,
        generation: 1,
        title: String::new(),
        cover: String::try_from(URL).unwrap(),
        current: true,
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.save_sync_checkpoint(id, &checkpoint, &mut scratch)
        .unwrap();
    let media = HostMedia::new(root_for(&image));
    // The image must outlive the runtime's files.
    std::mem::forget(image);
    let mut owner = Runtime::new(cat, media);
    owner.set_chunk_allocator(&allocator_api2::alloc::Global);
    (owner, id)
}

fn pixels() -> StdVec<u8> {
    (0..COVER_BYTES).map(|i| (i % 251) as u8).collect()
}

async fn store(owner: &mut Runtime<HostMedia>, show: SubscriptionId, scratch: &mut [u8]) {
    let reply = owner
        .handle(Command::CoverStart(show), scratch)
        .await
        .unwrap();
    assert!(matches!(reply, Reply::Done));
    for (index, chunk) in pixels().chunks(COVER_CHUNK).enumerate() {
        let command = Command::CoverChunk {
            show,
            index: u8::try_from(index).unwrap(),
            bytes: audio_chunk(chunk, &allocator_api2::alloc::Global).unwrap(),
        };
        let reply = owner.handle(command, scratch).await.unwrap();
        assert!(matches!(reply, Reply::Done));
    }
    let end = Command::CoverEnd {
        show,
        url: String::try_from(URL).unwrap(),
    };
    let reply = owner.handle(end, scratch).await.unwrap();
    assert!(matches!(reply, Reply::Done));
}

#[test]
fn runtime_next_cover_offers_the_show_whose_cover_is_not_stored() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let reply = owner
            .handle(Command::NextCover(None), &mut scratch)
            .await
            .unwrap();
        let Reply::Cover(scan) = reply else {
            panic!("expected a cover scan, got {}", reply.name())
        };
        assert_that!(scan.job).is_equal_to(Some((id, String::try_from(URL).unwrap())));
    });
}

#[test]
fn runtime_cover_start_removes_a_stored_cover() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        store(&mut owner, id, &mut scratch).await;
        let reply = owner
            .handle(Command::CoverStart(id), &mut scratch)
            .await
            .unwrap();
        assert!(matches!(reply, Reply::Done));
        let reply = owner
            .handle(Command::ReadCover { show: id, index: 0 }, &mut scratch)
            .await
            .unwrap();
        assert!(matches!(reply, Reply::CoverChunk(None)));
    });
}

#[test]
fn runtime_cover_chunk_stores_one_chunk() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        owner
            .handle(Command::CoverStart(id), &mut scratch)
            .await
            .unwrap();
        let command = Command::CoverChunk {
            show: id,
            index: 0,
            bytes: audio_chunk(&[7; COVER_CHUNK], &allocator_api2::alloc::Global).unwrap(),
        };
        let reply = owner.handle(command, &mut scratch).await.unwrap();
        assert!(matches!(reply, Reply::Done));
        // Only chunk 0 is in, so the end is refused.
        let end = Command::CoverEnd {
            show: id,
            url: String::try_from(URL).unwrap(),
        };
        assert_that!(owner.handle(end, &mut scratch).await.err()).is_equal_to(Some(Error::Invalid));
    });
}

#[test]
fn runtime_cover_end_commits_and_stops_the_offer() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        store(&mut owner, id, &mut scratch).await;
        let reply = owner
            .handle(Command::NextCover(None), &mut scratch)
            .await
            .unwrap();
        let Reply::Cover(scan) = reply else {
            panic!("expected a cover scan, got {}", reply.name())
        };
        assert_that!(scan.job).is_none();
    });
}

#[test]
fn runtime_read_cover_returns_every_stored_chunk() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        store(&mut owner, id, &mut scratch).await;
        let mut read = StdVec::new();
        for index in 0..COVER_CHUNKS {
            let command = Command::ReadCover {
                show: id,
                index: u8::try_from(index).unwrap(),
            };
            let reply = owner.handle(command, &mut scratch).await.unwrap();
            let Reply::CoverChunk(Some(chunk)) = reply else {
                panic!("chunk {index}: {}", reply.name())
            };
            read.extend_from_slice(&chunk);
        }
        assert_that!(read).is_equal_to(pixels());
    });
}

#[test]
fn runtime_read_cover_without_a_chunk_allocator_is_rejected() {
    block_on(async {
        let (mut owner, id) = owner();
        owner.chunks = None;
        let mut scratch = [0; MAX_RECORD_BYTES];
        let read = Command::ReadCover { show: id, index: 0 };
        assert_that!(owner.handle(read, &mut scratch).await.err())
            .is_equal_to(Some(Error::Invalid));
    });
}

#[test]
fn runtime_read_cover_without_a_cover_is_none() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let reply = owner
            .handle(Command::ReadCover { show: id, index: 0 }, &mut scratch)
            .await
            .unwrap();
        assert!(matches!(reply, Reply::CoverChunk(None)));
    });
}

// Regression (t-265): an index past the last chunk is a refused request, not
// a storage fault: the runtime stays enabled.
#[test]
fn runtime_cover_chunk_bad_index_is_rejected() {
    block_on(async {
        let (mut owner, id) = owner();
        let mut scratch = [0; MAX_RECORD_BYTES];
        let past = u8::try_from(COVER_CHUNKS).unwrap();
        let command = Command::CoverChunk {
            show: id,
            index: past,
            bytes: audio_chunk(&[1; 8], &allocator_api2::alloc::Global).unwrap(),
        };
        assert_that!(owner.handle(command, &mut scratch).await.err())
            .is_equal_to(Some(Error::Invalid));
        let read = Command::ReadCover {
            show: id,
            index: past,
        };
        assert_that!(owner.handle(read, &mut scratch).await.err())
            .is_equal_to(Some(Error::Invalid));
        let reply = owner
            .handle(Command::CoverStart(id), &mut scratch)
            .await
            .unwrap();
        assert!(matches!(reply, Reply::Done));
    });
}

#[test]
fn command_name_cover_variants_return_their_variant_names() {
    let id = SubscriptionId(1);
    let commands = [
        (Command::NextCover(None), "NextCover"),
        (Command::CoverStart(id), "CoverStart"),
        (
            Command::CoverChunk {
                show: id,
                index: 0,
                bytes: audio_chunk(b"", &allocator_api2::alloc::Global).unwrap(),
            },
            "CoverChunk",
        ),
        (
            Command::CoverEnd {
                show: id,
                url: String::new(),
            },
            "CoverEnd",
        ),
        (Command::ReadCover { show: id, index: 0 }, "ReadCover"),
    ];
    for (command, name) in commands {
        assert_that!(command.name()).is_equal_to(name);
    }
    assert_that!(Reply::Cover(Default::default()).name()).is_equal_to("Cover");
    assert_that!(Reply::CoverChunk(None).name()).is_equal_to("CoverChunk");
}

// Regression (t-265): cover chunks are out of line, so the enum stays at the
// size `SyncChunk` gives it (4112 bytes on the host before covers). Inline
// cover pixels grew core0's network frames past their bound (`just
// frame-check`).
#[test]
fn command_size_stays_bounded() {
    assert_that!(size_of::<Command>()).is_less_than_or_equal_to(4112);
}
