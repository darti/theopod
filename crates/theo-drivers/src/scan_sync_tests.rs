use speculoos::prelude::*;

use crate::scan_sync::{ScanEdge, ScanSync, scan_edge};

// Regression (t-484): the board's TE is high 0.5 ms in a 16.7 ms period;
// the scan starts as it falls.
#[test]
fn scan_edge_short_high_pulse_is_falling() {
    assert_that!(scan_edge(16_745, 512)).is_equal_to(Some(ScanEdge::Falling));
}

#[test]
fn scan_edge_short_low_pulse_is_rising() {
    assert_that!(scan_edge(16_745, 16_233)).is_equal_to(Some(ScanEdge::Rising));
}

// Regression (t-484): a floating TE line gives noise, not a refresh.
#[test]
fn scan_edge_period_outside_a_refresh_is_none() {
    assert_that!(scan_edge(2_000, 500)).is_none();
    assert_that!(scan_edge(45_000, 500)).is_none();
    assert_that!(scan_edge(0, 0)).is_none();
}

#[test]
fn scan_edge_pulse_without_width_is_none() {
    assert_that!(scan_edge(16_745, 0)).is_none();
    assert_that!(scan_edge(16_745, 16_745)).is_none();
}

#[test]
fn edge_while_found_is_the_measured_one() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    let _ = sync.waited(false, 0);
    let _ = sync.waited(true, 20);

    assert_that!(sync.edge(40)).is_equal_to(Some(ScanEdge::Falling));
}

#[test]
fn waited_misses_below_the_limit_keep_waiting() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    for at in 0..u64::from(ScanSync::MAX_MISSES) - 1 {
        assert_that!(sync.waited(false, at * 25)).is_false();
    }

    assert_that!(sync.edge(100)).is_equal_to(Some(ScanEdge::Falling));
}

#[test]
fn waited_success_resets_the_misses() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    let _ = sync.waited(false, 0);
    let _ = sync.waited(false, 25);
    let _ = sync.waited(true, 50);

    assert_that!(sync.waited(false, 75)).is_false();
    assert_that!(sync.edge(100)).is_equal_to(Some(ScanEdge::Falling));
}

#[test]
fn waited_misses_up_to_the_limit_go_silent_once() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    let _ = sync.waited(false, 0);
    let _ = sync.waited(false, 25);

    assert_that!(sync.waited(false, 50)).is_true();
    assert_that!(sync.edge(51)).is_none();
}

// Regression (t-484): three misses no longer end the sync for the boot.
#[test]
fn edge_while_silent_comes_back_after_the_retry_delay() {
    let mut sync = ScanSync::new(ScanEdge::Rising);
    for at in [0, 25, 50] {
        let _ = sync.waited(false, at);
    }

    assert_that!(sync.edge(50 + ScanSync::RETRY_MS - 1)).is_none();
    assert_that!(sync.edge(50 + ScanSync::RETRY_MS)).is_equal_to(Some(ScanEdge::Rising));
}

#[test]
fn waited_retry_miss_stays_silent_without_a_new_report() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    for at in [0, 25, 50] {
        let _ = sync.waited(false, at);
    }
    let retry = 50 + ScanSync::RETRY_MS;

    assert_that!(sync.waited(false, retry)).is_false();
    assert_that!(sync.edge(retry + 1)).is_none();
    assert_that!(sync.edge(retry + ScanSync::RETRY_MS)).is_equal_to(Some(ScanEdge::Falling));
}

#[test]
fn waited_retry_success_syncs_again() {
    let mut sync = ScanSync::new(ScanEdge::Falling);
    for at in [0, 25, 50] {
        let _ = sync.waited(false, at);
    }
    let retry = 50 + ScanSync::RETRY_MS;
    let _ = sync.waited(true, retry);

    assert_that!(sync.edge(retry + 1)).is_equal_to(Some(ScanEdge::Falling));
}
