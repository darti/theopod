use super::*;
use slint::ComponentHandle;
use speculoos::prelude::*;

fn backend() -> fake::Backend {
    let mut b = fake::Backend::new(fake::Scenario::Normal);
    b.tick(std::time::Duration::from_secs(5));
    b
}

fn fake_episode() -> fake::Episode {
    fake::Episode {
        id: 7,
        show_id: 3,
        title: "Titre".into(),
        duration_s: 600,
        position_s: 42,
        played: true,
        download: fake::Download::Downloading(35),
        published: (2026, 3),
    }
}

#[test]
fn download_state_maps_all_five_states() {
    assert_that!(download_state(&fake::Download::Queued, true))
        .is_equal_to((DownloadState::Queued, 0));
    assert_that!(download_state(&fake::Download::Queued, false))
        .is_equal_to((DownloadState::Remote, 0));
    assert_that!(download_state(&fake::Download::Downloading(35), false))
        .is_equal_to((DownloadState::Downloading, 35));
    assert_that!(download_state(&fake::Download::Downloaded, false))
        .is_equal_to((DownloadState::Downloaded, 100));
    assert_that!(download_state(&fake::Download::Failed, true))
        .is_equal_to((DownloadState::Failed, 0));
}

// Regression (t-474): an episode off the pod and not lined up looked
// queued for download.
#[test]
fn episode_row_off_the_window_is_remote() {
    let mut b = backend();
    b.select_show(2);
    b.select_month(Some(9));
    let queued: Vec<(bool, DownloadState)> = b
        .episodes_of_selected()
        .into_iter()
        .filter(|e| e.download == fake::Download::Queued)
        .map(|e| (b.lined_up(e.id), episode_row(&b, e).download))
        .collect();

    assert_that!(queued.iter().any(|(lined, _)| !lined)).is_true();
    for (lined, state) in queued {
        let expected = if lined {
            DownloadState::Queued
        } else {
            DownloadState::Remote
        };
        assert_that!(state).is_equal_to(expected);
    }
}

#[test]
fn episode_row_maps_every_field() {
    let row = episode_row(&backend(), &fake_episode());
    assert_that!(row).is_equal_to(Episode {
        id: 7,
        show_id: 3,
        title: "Titre".into(),
        duration_s: 600,
        position_s: 42,
        played: true,
        download: DownloadState::Downloading,
        download_percent: 35,
    });
}

#[test]
fn show_row_counts_unplayed() {
    let mut b = backend();
    let show = b.shows()[0].clone();
    let total = b.unplayed(show.id);
    b.mark_played(101);
    let row = show_row(&b, &show);
    assert_that!(row.id).is_equal_to(1);
    assert_that!(row.title.as_str()).is_equal_to(show.title.as_str());
    assert_that!(usize::try_from(row.unplayed).ok()).is_equal_to(Some(total - 1));
}

#[test]
fn rows_saturate_large_ids() {
    let mut episode = fake_episode();
    episode.id = u32::MAX;
    episode.show_id = u32::MAX;
    let row = episode_row(&backend(), &episode);
    assert_that!(row.id).is_equal_to(i32::MAX);
    assert_that!(row.show_id).is_equal_to(i32::MAX);
    let show = fake::Show {
        id: u32::MAX,
        title: "x".into(),
        cover_rgb: [0; 3],
    };
    assert_that!(show_row(&backend(), &show).id).is_equal_to(i32::MAX);
}

#[test]
fn apply_maps_each_intent_to_its_backend_method() {
    let mut b = backend();
    apply(&mut b, Intent::SelectShow(1));
    assert_that!(b.selected_show()).is_equal_to(Some(1));
    apply(&mut b, Intent::SelectYear(2026));
    assert_that!(b.selected_year()).is_equal_to(Some(2026));
    apply(&mut b, Intent::SelectMonth(11));
    assert_that!(b.selected_month()).is_equal_to(Some(11));
    apply(&mut b, Intent::SelectMonth(-1));
    assert_that!(b.selected_month()).is_none();
    apply(&mut b, Intent::SelectYear(-1));
    assert_that!(b.selected_year()).is_none();
    apply(&mut b, Intent::SelectShow(2));
    assert_that!(b.selected_show()).is_equal_to(Some(2));
    apply(&mut b, Intent::Play(101));
    assert_that!(b.playback()).is_equal_to(fake::Playback::Playing);
    apply(&mut b, Intent::Pause);
    assert_that!(b.playback()).is_equal_to(fake::Playback::Paused);
    apply(&mut b, Intent::Resume);
    assert_that!(b.playback()).is_equal_to(fake::Playback::Playing);
    apply(&mut b, Intent::SeekBy(30));
    assert_that!(b.now_playing().map(|e| e.position_s)).is_equal_to(Some(30));
    let volume = b.volume();
    apply(&mut b, Intent::VolumeDown);
    assert_that!(b.volume()).is_less_than(volume);
    apply(&mut b, Intent::VolumeUp);
    assert_that!(b.volume()).is_equal_to(volume);
    apply(&mut b, Intent::VolumeSet(42));
    assert_that!(b.volume()).is_equal_to(42);
    apply(&mut b, Intent::MarkPlayed(101));
    assert_that!(b.episode(101).map(|e| e.played)).is_equal_to(Some(true));
    apply(&mut b, Intent::EraseAll);
    assert_that!(b.episode(201).map(|e| e.played)).is_equal_to(Some(true));
    apply(&mut b, Intent::Unfollow(1));
    assert_that!(b.episode(101)).is_none();
}

#[test]
fn apply_negative_id_is_ignored() {
    let mut b = backend();
    apply(&mut b, Intent::SelectShow(-1));
    apply(&mut b, Intent::Play(-1));
    apply(&mut b, Intent::MarkPlayed(-1));
    apply(&mut b, Intent::Unfollow(-1));
    assert_that!(b.selected_show()).is_none();
    assert_that!(b.playback()).is_equal_to(fake::Playback::Stopped);
    assert_that!(b.episode(101).map(|e| e.played)).is_equal_to(Some(false));
}

#[test]
fn summary_names_scenario_network_battery_playback() {
    let mut b = backend();
    apply(&mut b, Intent::Play(101));
    let text = summary(&b, 30);
    assert_that!(text.contains("Normal")).is_true();
    assert_that!(text.contains("online")).is_true();
    assert_that!(text.contains("80%")).is_true();
    assert_that!(text.contains("playing")).is_true();
    assert_that!(text.contains("x30")).is_true();
}

fn pixel(image: &slint::Image, x: u32, y: u32) -> Option<[u8; 3]> {
    let buffer = image.to_rgb8()?;
    let width = usize::try_from(buffer.width()).ok()?;
    let at = usize::try_from(y).ok()? * width + usize::try_from(x).ok()?;
    let p = buffer.as_slice().get(at)?;
    Some([p.r, p.g, p.b])
}

#[test]
fn bind_now_playing_cover_matches_playing_show() {
    let mut b = backend();
    assert_that!(now_playing_cover(&b).size().width).is_equal_to(0);
    let show2 = b.shows()[1].cover_rgb;
    let show3 = b.shows()[2].cover_rgb;
    assert_that!(show2).is_not_equal_to(show3);
    apply(&mut b, Intent::Play(201));
    // Browsing another show in the Library does not change the cover.
    apply(&mut b, Intent::SelectShow(3));
    let image = now_playing_cover(&b);
    assert_that!(image.size().width).is_equal_to(96);
    assert_that!(image.size().height).is_equal_to(96);
    assert_that!(pixel(&image, 0, 0)).is_equal_to(Some(show2));
    assert_that!(pixel(&image, 95, 95)).is_equal_to(Some(show2));
}

#[test]
fn erase_state_maps_all_three_states() {
    assert_that!(erase_state(fake::EraseStatus::Idle)).is_equal_to(EraseState::Idle);
    assert_that!(erase_state(fake::EraseStatus::Erasing)).is_equal_to(EraseState::Erasing);
    assert_that!(erase_state(fake::EraseStatus::Failed)).is_equal_to(EraseState::Failed);
}

#[test]
fn erase_state_after_erase_all_is_erasing() {
    let mut b = backend();
    b.erase_all();
    assert_that!(erase_state(b.erase_status())).is_equal_to(EraseState::Erasing);
}

// Regression (t-415): the language chosen in the UI is kept by the backend,
// pushed back to `Pod.language`, and survives a scenario switch.
#[test]
fn language_maps_both_ways_and_survives_a_scenario_switch() {
    let mut b = backend();
    assert_that!(language(b.language())).is_equal_to(Language::Fr);

    let (stored, name) = stored_language(Language::En);
    b.set_language(stored);
    b.set_scenario(fake::Scenario::NoWifi);

    assert_that!(name).is_equal_to("en");
    assert_that!(language(b.language())).is_equal_to(Language::En);
}

// Regression (t-428): the badge total never overflows the contract's `int`.
#[test]
fn unplayed_total_saturates_at_i32_max() {
    let rows = [
        Show {
            id: 1,
            title: "A".into(),
            unplayed: i32::MAX,
        },
        Show {
            id: 2,
            title: "B".into(),
            unplayed: i32::MAX,
        },
    ];
    assert_that!(unplayed_total(&rows)).is_equal_to(i32::MAX);
}

// Regression (t-428)
#[test]
fn bind_push_sets_unplayed_total() {
    slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
        i_slint_backend_testing::TestingBackendOptions {
            mock_time: true,
            threading: false,
            renderer_name: Some("software".into()),
        },
    )))
    .expect("install the testing backend");
    let window = crate::MainWindow::new().expect("create the main window");
    let pod = window.global::<Pod>();
    let models = PodModels::install(&pod);
    let b = backend();
    let expected: usize = b.shows().iter().map(|s| b.unplayed(s.id)).sum();
    assert_that!(expected).is_greater_than(0);
    push(&b, &models, &pod);
    assert_that!(usize::try_from(pod.get_unplayed_total()).ok()).is_equal_to(Some(expected));
}

// Regression (t-486): the cloud of a remote episode had no binding.
#[test]
fn apply_download_lines_a_remote_episode_up() {
    let mut b = backend();
    let remote = (100..400).find(|&id| {
        b.episode(id)
            .is_some_and(|e| !e.played && e.download == fake::Download::Queued)
            && !b.lined_up(id)
    });
    let Some(id) = remote else {
        panic!("no remote episode in the normal scenario");
    };
    apply(&mut b, Intent::Download(i32::try_from(id).unwrap_or(-1)));
    assert_that!(b.lined_up(id)).is_true();
    assert_that!(b.play_pending()).is_none();
}
