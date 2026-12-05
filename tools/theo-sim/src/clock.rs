//! Wall clock scaled by the simulator speed.

use std::time::{Duration, Instant};

/// Longest real interval counted by one [`Clock::advance`].
const MAX_STEP: Duration = Duration::from_secs(1);
/// Fast-forward factor.
const FAST: u32 = 30;

/// Converts real time into simulated time at speed 1 or 30.
#[derive(Debug)]
pub struct Clock {
    fast: bool,
    last: Instant,
}

impl Clock {
    /// Starts a clock at normal speed.
    #[must_use]
    pub fn new(now: Instant) -> Self {
        Self {
            fast: false,
            last: now,
        }
    }

    /// Switches between speed 1 and speed 30.
    pub fn toggle_speed(&mut self) {
        self.fast = !self.fast;
    }

    /// Returns the current speed factor.
    #[must_use]
    pub fn speed(&self) -> u32 {
        if self.fast { FAST } else { 1 }
    }

    /// Returns the simulated time elapsed since the previous call.
    ///
    /// The real interval is clamped to one second (a stalled event loop must
    /// not jump the simulation) before the speed is applied.
    pub fn advance(&mut self, now: Instant) -> Duration {
        let real = now.saturating_duration_since(self.last).min(MAX_STEP);
        self.last = now;
        real * self.speed()
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod clock_tests;
