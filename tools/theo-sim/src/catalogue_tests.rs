use super::*;
use speculoos::prelude::*;
use std::collections::HashSet;

#[test]
fn catalogue_normal_respects_invariants() {
    for scenario in [
        Scenario::Normal,
        Scenario::DownloadFailure,
        Scenario::LowBattery,
        Scenario::NoWifi,
    ] {
        let (shows, episodes) = seed(scenario);
        assert_that!(shows.len()).is_equal_to(4);
        assert_that!(shows.iter().all(|s| !s.title.is_empty())).is_true();
        let ids: HashSet<u32> = episodes.iter().map(|e| e.id).collect();
        assert_that!(ids.len()).is_equal_to(episodes.len());
        let show_ids: HashSet<u32> = shows.iter().map(|s| s.id).collect();
        assert_that!(show_ids.len()).is_equal_to(4);
        for show in &shows {
            let count = episodes.iter().filter(|e| e.show_id == show.id).count();
            // Show 2 outgrows its download window (t-499).
            let most = 1 + usize::from(theo_podcasts::catalogue::AUTO_DOWNLOADS);
            assert_that!((3..=most).contains(&count)).is_true();
        }
        assert_that!(episodes.iter().all(|e| show_ids.contains(&e.show_id))).is_true();
        for e in &episodes {
            assert_that!((8 * 60..=45 * 60).contains(&e.duration_s)).is_true();
            assert_that!(e.position_s <= e.duration_s).is_true();
        }
        let has = |f: fn(&Download) -> bool| episodes.iter().any(|e| f(&e.download));
        assert_that!(has(|d| matches!(d, Download::Downloaded))).is_true();
        assert_that!(has(|d| matches!(d, Download::Downloading(_)))).is_true();
        assert_that!(has(|d| matches!(d, Download::Queued))).is_true();
        let partial: Vec<_> = episodes
            .iter()
            .filter(|e| e.position_s > 0 && e.position_s < e.duration_s)
            .collect();
        assert_that!(partial.len()).is_equal_to(1);
        assert_that!(partial[0].download).is_equal_to(Download::Downloaded);
    }
}

#[test]
fn catalogue_empty_and_no_card_are_empty() {
    for scenario in [Scenario::EmptyLibrary, Scenario::NoCard] {
        let (shows, episodes) = seed(scenario);
        assert_that!(shows.is_empty()).is_true();
        assert_that!(episodes.is_empty()).is_true();
    }
}

#[test]
fn scenario_from_index_maps_one_to_six() {
    for (i, scenario) in Scenario::ALL.into_iter().enumerate() {
        let index = i32::try_from(i + 1).unwrap_or(0);
        assert_that!(Scenario::from_index(index)).is_equal_to(Some(scenario));
    }
}

#[test]
fn scenario_from_index_out_of_range_is_none() {
    for index in [i32::MIN, -1, 0, 7, i32::MAX] {
        assert_that!(Scenario::from_index(index)).is_none();
    }
}
