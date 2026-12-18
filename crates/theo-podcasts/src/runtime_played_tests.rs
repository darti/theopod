use super::*;
use crate::{
    media_test_support::{HostMedia, available, root_for},
    test_support::Image,
};
use futures::executor::block_on;

/// An owner holding one downloaded, unread episode.
fn one_episode(image: &Image) -> (Runtime<HostMedia>, EpisodeId) {
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "a",
        Some(1),
        false,
        b"audio",
        &mut scratch,
    );
    let mut owner = Runtime::new(cat, media);
    owner.set_chunk_allocator(&allocator_api2::alloc::Global);
    (owner, id)
}

async fn stop(owner: &mut Runtime<HostMedia>, id: EpisodeId, position: u64, finished: bool) {
    let mut scratch = [0; MAX_RECORD_BYTES];
    owner
        .handle(Command::PlayStart(Some(id)), &mut scratch)
        .await
        .unwrap();
    let reply = owner
        .handle(
            Command::PlayStop {
                id,
                position,
                finished,
            },
            &mut scratch,
        )
        .await;
    assert!(matches!(reply, Ok(Reply::Done)));
}

fn is_read(image: &Image, id: EpisodeId) -> bool {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut cat = image.reopen();
    cat.get(id, &mut scratch).unwrap().unwrap().state.read
}

#[test]
fn play_stop_finished_saves_the_position_and_marks_the_episode_read() {
    // Regression (t-388): the end of an episode saved position 0 but left
    // it unread, so a fully heard episode stayed in the unplayed counts.
    block_on(async {
        let image = Image::new();
        let (mut owner, id) = one_episode(&image);
        stop(&mut owner, id, 0, true).await;
        assert!(!owner.media.active(id), "the lease is released");
        drop(owner);
        assert!(is_read(&image, id));
        assert_eq!(image.reopen().playback_position(id).unwrap(), 0);
    });
}

#[test]
fn play_stop_unfinished_leaves_the_episode_unread() {
    block_on(async {
        let image = Image::new();
        let (mut owner, id) = one_episode(&image);
        stop(&mut owner, id, 3, false).await;
        drop(owner);
        assert!(!is_read(&image, id));
        assert_eq!(image.reopen().playback_position(id).unwrap(), 3);
    });
}
