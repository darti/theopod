//! Fake alarm: the `theo-alarm` clock and the Wake playlist (t-232).
//!
//! The rules and the ring lifecycle are `theo_alarm::AlarmClock`, which the
//! firmware will share (t-233); this adds the playlist the firmware keeps
//! in its store. Playback is the backend's: see `backend_alarm`.

use theo_alarm::{AlarmClock, AlarmTime, LocalTime, Schedule, WAKE_PLAYLIST_MAX, WeekId, Weekday};

/// Simulated start: Monday 2026-12-07 16:00, local time.
pub const START: LocalTime = LocalTime::at(20_794, 16 * 60);
/// Seed Wake playlist: three downloaded episodes and one downloading.
const SEED_PLAYLIST: [u32; 4] = [102, 201, 401, 103];
/// Seed time of week A: 07:00.
const SEED_A: AlarmTime = AlarmTime::SEVEN;
/// Seed time of week B: 07:30.
const SEED_B: AlarmTime = match AlarmTime::from_hm(7, 30) {
    Some(time) => time,
    None => panic!("07:30 is a valid time"),
};

/// Alarm state of the simulated pod.
#[derive(Debug)]
pub struct Alarm {
    clock: AlarmClock,
    playlist: Vec<u32>,
}

impl Alarm {
    /// Seed state: on, weekdays at 07:00 (A) / 07:30 (B), every week.
    ///
    /// Alarms before [`START`] are handled. The Wake playlist is seeded only
    /// when the catalogue has episodes.
    #[must_use]
    pub fn seed(library: bool) -> Self {
        let mut schedule = Schedule {
            enabled: true,
            ..Schedule::default()
        };
        for day in Weekday::ALL.iter().take(5) {
            for (week, time) in [(WeekId::A, SEED_A), (WeekId::B, SEED_B)] {
                let week = schedule.week_mut(week);
                week.set_time(*day, time);
                week.set_enabled(*day, true);
            }
        }
        Self {
            clock: AlarmClock::new(schedule, Some(START)),
            playlist: if library {
                SEED_PLAYLIST.to_vec()
            } else {
                Vec::new()
            },
        }
    }

    /// Returns the schedule and ring state.
    #[must_use]
    pub fn clock(&self) -> &AlarmClock {
        &self.clock
    }

    /// Returns the schedule and ring state for changes.
    pub fn clock_mut(&mut self) -> &mut AlarmClock {
        &mut self.clock
    }

    /// Returns the Wake playlist, in ring order.
    #[must_use]
    pub fn playlist(&self) -> &[u32] {
        &self.playlist
    }

    /// Appends an episode; ignored if listed or the playlist is full.
    ///
    /// The caller checks that the episode exists.
    pub fn add(&mut self, id: u32) {
        if self.playlist.len() < WAKE_PLAYLIST_MAX && !self.playlist.contains(&id) {
            self.playlist.push(id);
        }
    }

    /// Removes an episode; unknown ids are ignored.
    pub fn remove(&mut self, id: u32) {
        self.playlist.retain(|&listed| listed != id);
    }

    /// Moves an episode to `index`, clamped to the playlist.
    pub fn move_to(&mut self, id: u32, index: usize) {
        if let Some(from) = self.playlist.iter().position(|&listed| listed == id) {
            self.playlist.remove(from);
            let to = index.min(self.playlist.len());
            self.playlist.insert(to, id);
        }
    }
}

#[cfg(test)]
#[path = "alarm_tests.rs"]
mod alarm_tests;
