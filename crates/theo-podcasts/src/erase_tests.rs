use super::*;
use crate::{
    catalogue::*,
    download::{ChunkOutcome, DownloadOutcome, Start},
    media::MediaStore,
    media_test_support::{HostMedia, available, queued, root_for, start_all},
    reclaim::Reclaim,
    resume::Resume,
    test_support::Image,
};
use futures::executor::block_on;
use std::format;

/// Run erase steps until done, each at most one commit; returns the steps.
fn erase_to_end(cat: &mut Catalogue, media: &mut HostMedia) -> usize {
    let mut scratch = [0; MAX_RECORD_BYTES];
    for steps in 1..10_000 {
        let commits = cat.commits();
        let step = block_on(erase_step(cat, media, None, &mut scratch)).unwrap();
        assert!(cat.commits() - commits <= 1, "one commit per step");
        match step {
            EraseStep::Done => return steps,
            EraseStep::Pending => {}
            EraseStep::Busy => panic!("unexpected busy step"),
        }
    }
    panic!("the erase did not end");
}

fn state(cat: &mut Catalogue, id: EpisodeId) -> EpisodeState {
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.get(id, &mut scratch).unwrap().unwrap().state
}

/// An unread episode `guid` without audio, `Queued` if `queue`.
fn missing(cat: &mut Catalogue, guid: &str, queue: bool) -> EpisodeId {
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = queued(cat, guid, None, &mut scratch).id;
    if !queue {
        cat.transition_audio(id, AudioState::Missing, &mut scratch)
            .unwrap();
    }
    id
}

#[test]
fn erase_step_without_an_erase_is_done_and_commits_nothing() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    missing(&mut cat, "m", false);
    let commits = cat.commits();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Done);
    assert_eq!(cat.commits(), commits);
}

#[test]
fn erase_marks_every_episode_read_and_deletes_every_audio_file() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut files = std::vec::Vec::new();
    // More than one step of each kind, with and without audio.
    for n in 0..12 {
        let read = n % 3 == 0;
        let guid = format!("a{n}");
        files.push(available(
            &mut cat,
            &mut media,
            &guid,
            Some(n),
            read,
            b"abc",
            &mut scratch,
        ));
    }
    let unread = missing(&mut cat, "m", false);
    let waiting = missing(&mut cat, "q", true);
    let commits = cat.commits();
    cat.erase_all().unwrap();
    assert_eq!(cat.commits() - commits, 1);
    erase_to_end(&mut cat, &mut media);
    for &id in &files {
        let state = state(&mut cat, id);
        assert!(state.read);
        assert_eq!(state.audio, AudioState::Reclaimed);
        assert!(!media.path(id, false).exists());
    }
    for id in [unread, waiting] {
        let state = state(&mut cat, id);
        assert!(state.read);
        assert_eq!(state.audio, AudioState::Missing);
    }
    for id in files.iter().copied().chain([unread, waiting]) {
        assert!(!cat.erasing(id).unwrap());
    }
    assert_eq!(cat.unplayed(SubscriptionId(1)).unwrap(), 0);
    assert_eq!(cat.first_evictable(|_| false).unwrap(), None);
}

#[test]
fn an_episode_imported_after_the_request_is_kept_and_downloads() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let old = missing(&mut cat, "old", true);
    cat.erase_all().unwrap();
    let new = missing(&mut cat, "new", true);
    assert!(cat.erasing(old).unwrap());
    assert!(!cat.erasing(new).unwrap());
    erase_to_end(&mut cat, &mut media);
    assert_eq!(
        state(&mut cat, old),
        EpisodeState {
            audio: AudioState::Missing,
            read: true
        }
    );
    assert_eq!(
        state(&mut cat, new),
        EpisodeState {
            audio: AudioState::Queued,
            read: false
        }
    );
    assert!(!cat.erasing(old).unwrap());
}

#[test]
fn the_erase_resumes_from_its_cursor_after_a_reopen() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let ids: std::vec::Vec<_> = (0..10)
        .map(|n| missing(&mut cat, &format!("m{n}"), false))
        .collect();
    cat.erase_all().unwrap();
    let mut scratch = [0; MAX_RECORD_BYTES];
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Pending);
    drop(cat);
    let mut cat = image.reopen();
    // The first step's episodes are done; the walk goes on from there.
    assert!(state(&mut cat, ids[0]).read);
    assert!(!state(&mut cat, ids[9]).read);
    assert!(cat.erasing(ids[9]).unwrap());
    assert!(!cat.erasing(ids[0]).unwrap());
    erase_to_end(&mut cat, &mut media);
    for id in ids {
        assert!(state(&mut cat, id).read);
    }
}

#[test]
fn a_leased_or_downloading_episode_makes_the_step_busy_without_a_commit() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let playing = available(
        &mut cat,
        &mut media,
        "p",
        Some(1),
        false,
        b"abc",
        &mut scratch,
    );
    cat.erase_all().unwrap();
    media.lease(Some(playing));
    let commits = cat.commits();
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Busy);
    let step = block_on(erase_step(
        &mut cat,
        &mut media,
        Some(playing),
        &mut scratch,
    ))
    .unwrap();
    assert_eq!(step, EraseStep::Busy);
    assert_eq!(cat.commits(), commits);
    assert!(media.path(playing, false).exists());
    media.lease(None);
    erase_to_end(&mut cat, &mut media);
    assert_eq!(state(&mut cat, playing).audio, AudioState::Reclaimed);
    assert!(!media.path(playing, false).exists());
}

#[test]
fn an_episode_without_audio_before_a_busy_one_is_still_erased() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = missing(&mut cat, "m", false);
    let playing = available(
        &mut cat,
        &mut media,
        "p",
        Some(1),
        false,
        b"abc",
        &mut scratch,
    );
    cat.erase_all().unwrap();
    media.lease(Some(playing));
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Pending);
    assert!(state(&mut cat, first).read);
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Busy);
}

// Regression (t-381): a download admitted or ending during the erase would
// bring back audio the user deleted.
#[test]
fn downloads_are_skipped_or_left_to_the_erase() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = block_on(async {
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
        let outcome = session
            .push(
                &mut cat,
                &mut media,
                &mut Reclaim::new(),
                b"abc",
                &mut scratch,
            )
            .await
            .unwrap();
        assert_eq!(outcome, ChunkOutcome::Written);
        cat.erase_all().unwrap();
        assert!(matches!(
            start_all(&mut cat, &mut media, waiting, &mut scratch).await,
            Ok(Start::Skip)
        ));
        let outcome = session
            .finish(&mut cat, &mut media, true, &mut scratch)
            .await
            .unwrap();
        assert_eq!(outcome, DownloadOutcome::RetryLater);
        assert!(!media.path(id, false).exists(), "not published");
        assert!(media.path(id, true).exists(), "the erase takes the temp");
        assert_eq!(state(&mut cat, id).audio, AudioState::Downloading);
        // The catalogue refuses the end too, should a caller skip the check.
        let commits = cat.commits();
        assert_eq!(
            cat.finish_download(id, 3, &mut scratch),
            Err(Error::InvalidState)
        );
        assert_eq!(cat.commits(), commits);
        id
    });
    let step = block_on(erase_step(&mut cat, &mut media, Some(id), &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Busy);
    erase_to_end(&mut cat, &mut media);
    assert!(!media.path(id, true).exists());
    assert_eq!(
        state(&mut cat, id),
        EpisodeState {
            audio: AudioState::Missing,
            read: true
        }
    );
}

#[test]
fn a_step_rewrites_at_most_two_episodes_and_one_with_audio_alone() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let first = missing(&mut cat, "m1", false);
    let second = missing(&mut cat, "m2", true);
    missing(&mut cat, "m3", false);
    let held = available(
        &mut cat,
        &mut media,
        "a",
        Some(1),
        false,
        b"abc",
        &mut scratch,
    );
    missing(&mut cat, "m5", false);
    cat.erase_all().unwrap();
    let Erase::Step {
        episodes,
        media: owner,
        next,
    } = cat.erase_plan(|_| false).unwrap()
    else {
        panic!("no step")
    };
    assert_eq!(episodes.as_slice(), &[first, second]);
    assert_eq!((owner, next), (None, second.0 + 1));
    // [m1, m2], [m3], [a] alone, [m5] ending the walk, then done.
    assert_eq!(erase_to_end(&mut cat, &mut media), 5);
    assert_eq!(state(&mut cat, held).audio, AudioState::Reclaimed);
}

#[test]
fn a_step_over_episodes_needing_nothing_only_moves_the_cursor() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    for n in 0..20 {
        let id = missing(&mut cat, &format!("r{n}"), false);
        cat.mark_read(id, &mut scratch).unwrap();
    }
    let last = missing(&mut cat, "u", false);
    cat.erase_all().unwrap();
    let commits = cat.commits();
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Pending);
    assert_eq!(cat.commits() - commits, 1);
    assert!(!state(&mut cat, last).read);
    // The rest of the scan, then done.
    assert_eq!(erase_to_end(&mut cat, &mut media), 2);
    assert!(state(&mut cat, last).read);
}

#[test]
fn a_deleting_episode_is_reclaimed_and_its_file_deleted() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "d",
        Some(1),
        true,
        b"abc",
        &mut scratch,
    );
    cat.transition_audio(id, AudioState::Deleting, &mut scratch)
        .unwrap();
    cat.erase_all().unwrap();
    erase_to_end(&mut cat, &mut media);
    assert_eq!(state(&mut cat, id).audio, AudioState::Reclaimed);
    assert!(!media.path(id, false).exists());
}

#[test]
fn the_erase_keeps_entries_and_playback_positions() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let id = available(
        &mut cat,
        &mut media,
        "p",
        Some(1),
        false,
        b"abc",
        &mut scratch,
    );
    cat.save_playback_position(id, 42, &mut scratch).unwrap();
    cat.erase_all().unwrap();
    erase_to_end(&mut cat, &mut media);
    assert_eq!(cat.playback_position(id).unwrap(), 42);
    assert!(cat.get(id, &mut scratch).unwrap().is_some());
}

#[test]
fn an_erase_request_before_any_import_commits_nothing() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let commits = cat.commits();
    cat.erase_all().unwrap();
    assert_eq!(cat.commits(), commits);
    assert_eq!(erase_to_end(&mut cat, &mut media), 1);
}

#[test]
fn a_new_request_restarts_the_walk_and_covers_later_imports() {
    let image = Image::new();
    let mut cat = image.create();
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let old = missing(&mut cat, "old", false);
    missing(&mut cat, "old2", false);
    missing(&mut cat, "old3", false);
    cat.erase_all().unwrap();
    let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
    assert_eq!(step, EraseStep::Pending);
    assert!(!cat.erasing(old).unwrap());
    let new = missing(&mut cat, "new", true);
    assert!(!cat.erasing(new).unwrap());
    cat.erase_all().unwrap();
    assert!(cat.erasing(old).unwrap());
    assert!(cat.erasing(new).unwrap());
    erase_to_end(&mut cat, &mut media);
    assert_eq!(
        state(&mut cat, new),
        EpisodeState {
            audio: AudioState::Missing,
            read: true
        }
    );
}

// Regression (t-381): erasing the 5,000-episode scale target, every step a
// podcast request's budget on a cold cache.
#[test]
#[cfg_attr(debug_assertions, ignore = "sector bounds are release-only")]
fn erase_steps_stay_within_the_io_budget() {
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
    let image = fill_dated(4);
    let mut cat = chill(&image);
    image.disk.reset_counters();
    cat.erase_all().unwrap();
    within_budget("erase request", &image);
    drop(cat);
    let mut media = HostMedia::new(root_for(&image));
    let mut scratch = [0; MAX_RECORD_BYTES];
    let mut steps = 0u32;
    loop {
        let cold = steps < 3 || steps.is_multiple_of(64);
        let mut cat = if cold { chill(&image) } else { image.reopen() };
        image.disk.reset_counters();
        let step = block_on(erase_step(&mut cat, &mut media, None, &mut scratch)).unwrap();
        if cold {
            within_budget(&format!("erase step {steps}"), &image);
        }
        steps += 1;
        match step {
            EraseStep::Done => break,
            EraseStep::Pending => {}
            EraseStep::Busy => panic!("unexpected busy step"),
        }
    }
    std::eprintln!("erase of 5,000 episodes: {steps} steps");
    let mut cat = image.reopen();
    for sub in 1..=4 {
        assert_eq!(cat.unplayed(SubscriptionId(sub)).unwrap(), 0);
    }
}
