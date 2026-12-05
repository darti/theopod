use super::*;
use speculoos::prelude::*;

#[test]
fn clock_advance_returns_real_elapsed() {
    let start = Instant::now();
    let mut clock = Clock::new(start);
    assert_that!(clock.advance(start + Duration::from_millis(250)))
        .is_equal_to(Duration::from_millis(250));
    assert_that!(clock.advance(start + Duration::from_millis(750)))
        .is_equal_to(Duration::from_millis(500));
}

#[test]
fn clock_advance_clamps_to_one_second() {
    let start = Instant::now();
    let mut clock = Clock::new(start);
    assert_that!(clock.advance(start + Duration::from_secs(10)))
        .is_equal_to(Duration::from_secs(1));
}

#[test]
fn clock_fast_multiplies_by_thirty() {
    let start = Instant::now();
    let mut clock = Clock::new(start);
    clock.toggle_speed();
    assert_that!(clock.speed()).is_equal_to(30);
    assert_that!(clock.advance(start + Duration::from_millis(250)))
        .is_equal_to(Duration::from_millis(7500));
    clock.toggle_speed();
    assert_that!(clock.speed()).is_equal_to(1);
}
