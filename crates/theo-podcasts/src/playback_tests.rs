use super::*;
use crate::{
    catalogue::{EpisodeMetadata, MAX_RECORD_BYTES, SubscriptionId},
    test_support::Image,
};

fn episode(cat: &mut Catalogue, guid: &str) -> EpisodeId {
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.upsert(
        SubscriptionId(1),
        EpisodeMetadata {
            guid: Some(guid),
            title: guid,
            enclosure: "https://cdn.example/audio",
            description: None,
            published: Some(1),
            enclosure_bytes: None,
            duration_seconds: None,
        },
        &mut scratch,
    )
    .unwrap()
    .id
}

// Regression (t-199): a catalogue created before the table existed (the
// table is only made by a write) validates, reads position 0, and a later
// reopen still opens it.
#[test]
fn playback_position_without_table_reads_zero_and_still_validates() {
    let image = Image::new();
    let mut cat = image.create();
    let id = episode(&mut cat, "one");
    assert_eq!(cat.playback_position(id).unwrap(), 0);
    drop(cat);
    let mut cat = image.reopen();
    assert_eq!(cat.playback_position(id).unwrap(), 0);
}

#[test]
fn save_playback_position_across_reopen_restores_it() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let (one, two) = (episode(&mut cat, "one"), episode(&mut cat, "two"));
    let commits = cat.commits();
    cat.save_playback_position(one, 1234, &mut scratch).unwrap();
    assert_eq!(cat.commits(), commits + 1);
    cat.save_playback_position(two, 9, &mut scratch).unwrap();
    drop(cat);
    let mut cat = image.reopen();
    assert_eq!(cat.playback_position(one).unwrap(), 1234);
    assert_eq!(cat.playback_position(two).unwrap(), 9);
}

#[test]
fn save_playback_position_zero_removes_the_entry() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = episode(&mut cat, "one");
    cat.save_playback_position(id, 5, &mut scratch).unwrap();
    cat.save_playback_position(id, 0, &mut scratch).unwrap();
    assert_eq!(cat.playback_position(id).unwrap(), 0);
}

#[test]
fn save_playback_position_unknown_episode_is_not_found() {
    let image = Image::new();
    let mut cat = image.create();
    let mut scratch = [0; MAX_RECORD_BYTES];
    assert!(matches!(
        cat.save_playback_position(EpisodeId(77), 5, &mut scratch),
        Err(Error::NotFound)
    ));
    assert_eq!(cat.playback_position(EpisodeId(77)).unwrap(), 0);
}
