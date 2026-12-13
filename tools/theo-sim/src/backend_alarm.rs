//! Alarm side of the fake backend: rings, snooze and the Wake playlist.
//!
//! A child module of `backend`, so a ring can drive playback directly. The
//! ring lifecycle is `theo_alarm::AlarmClock`; this plays what it rings.

use theo_alarm::{
    AlarmTime, Due, LocalTime, Periodicity, Ring, WakeChoice, WakeEntry, WeekId, Weekday,
    low_battery_risk, pick,
};

use super::{Backend, Download, Episode, Playback};
use crate::alarm::Alarm;

impl Backend {
    /// Rings or ends a ring for the current second; a ring wakes the pod.
    pub(super) fn step_alarm(&mut self) {
        // A ring ends with its episode: finished, paused or replaced.
        if let Some(id) = self.ringing_episode()
            && (self.current != Some(id) || self.playback != Playback::Playing)
        {
            self.alarm.clock_mut().stop(self.now);
        }
        // Without the time, nothing is due (t-338).
        if !self.clock_synced {
            return;
        }
        let choice = match self.alarm.clock().due(self.now) {
            None => return,
            Some(Due::Snooze { choice }) => choice,
            Some(Due::Scheduled { .. }) => self.wake_choice(),
        };
        self.start_ring(choice);
    }

    fn start_ring(&mut self, choice: WakeChoice) {
        self.alarm.clock_mut().ring(self.now, choice);
        match choice {
            WakeChoice::Episode(id) => self.play(id),
            WakeChoice::Tone => self.pause(),
        }
        self.asleep = false;
    }

    /// The episode a ring in progress plays; `None` for the tone or no ring.
    fn ringing_episode(&self) -> Option<u32> {
        match self.alarm.clock().state() {
            Ring::Ringing {
                choice: WakeChoice::Episode(id),
                ..
            } => Some(id),
            Ring::Ringing { .. } | Ring::Idle | Ring::Snoozed { .. } => None,
        }
    }

    /// Pauses the ring's episode if it still plays; other playback is left.
    fn pause_ring(&mut self) {
        if self
            .ringing_episode()
            .is_some_and(|id| self.current == Some(id))
        {
            self.pause();
        }
    }

    /// Ends a ring in progress; a snooze is kept.
    pub(super) fn stop_ringing(&mut self) {
        if matches!(self.alarm.clock().state(), Ring::Ringing { .. }) {
            self.alarm_stop();
        }
    }

    /// What a ring would play now.
    fn wake_choice(&self) -> WakeChoice {
        let entries: Vec<WakeEntry> = self
            .wake_playlist()
            .into_iter()
            .map(|e| WakeEntry {
                id: e.id,
                played: e.played,
                downloaded: e.download == Download::Downloaded,
            })
            .collect();
        pick(&entries, self.alarm.clock().last())
    }

    /// Volume while ringing, ramping up to the set volume.
    pub(super) fn ring_volume(&self) -> Option<u8> {
        self.alarm.clock().ring_volume(self.now, self.volume)
    }

    /// Simulator control: rings at once, even with the master switch off.
    ///
    /// It plays what a scheduled ring would; the next scheduled alarm still
    /// rings.
    pub fn ring_now(&mut self) {
        let choice = self.wake_choice();
        self.start_ring(choice);
    }

    /// Simulator control: moves the clock to the next ring and rings.
    ///
    /// A ring in progress ends first; with no next ring (or no time) nothing
    /// happens.
    /// Playback and downloads do not run over the skipped time.
    pub fn jump_to_next_alarm(&mut self) {
        self.stop_ringing();
        if let Some(next) = self.alarm_next() {
            self.now = self.now.max(next);
            self.step_alarm();
        }
    }

    /// Ends a ring or a snooze and pauses the ring's episode.
    pub fn alarm_stop(&mut self) {
        self.pause_ring();
        self.alarm.clock_mut().stop(self.now);
    }

    /// Snoozes a ring for five minutes; ignored unless ringing.
    pub fn alarm_snooze(&mut self) {
        if matches!(self.alarm.clock().state(), Ring::Ringing { .. }) {
            self.pause_ring();
            self.alarm.clock_mut().snooze(self.now);
        }
    }

    /// Flips the master switch; off ends a ring or a snooze.
    pub fn alarm_toggle(&mut self) {
        if self.alarm.clock().schedule().enabled {
            self.pause_ring();
        }
        self.alarm.clock_mut().toggle(self.now);
    }

    /// Sets the time of one day of one week.
    pub fn alarm_set_day_time(&mut self, week: WeekId, day: Weekday, time: AlarmTime) {
        let now = self.now;
        self.alarm.clock_mut().set_day_time(week, day, time, now);
    }

    /// Enables or disables one day of one week.
    pub fn alarm_toggle_day(&mut self, week: WeekId, day: Weekday) {
        let now = self.now;
        self.alarm.clock_mut().toggle_day(week, day, now);
    }

    /// Copies one day's time and state to Monday to Friday of `week`.
    pub fn alarm_copy_to_school_days(&mut self, week: WeekId, day: Weekday) {
        let now = self.now;
        self.alarm.clock_mut().copy_to_school_days(week, day, now);
    }

    /// Sets how the weeks alternate.
    pub fn alarm_set_periodicity(&mut self, periodicity: Periodicity) {
        let now = self.now;
        self.alarm.clock_mut().set_periodicity(periodicity, now);
    }

    /// Appends an episode to the Wake playlist; unknown ids are ignored.
    pub fn wake_add(&mut self, id: u32) {
        if self.episode(id).is_some() {
            self.alarm.add(id);
        }
    }

    /// Removes an episode from the Wake playlist.
    pub fn wake_remove(&mut self, id: u32) {
        self.alarm.remove(id);
    }

    /// Moves a Wake playlist episode to `index`, clamped.
    pub fn wake_move(&mut self, id: u32, index: usize) {
        self.alarm.move_to(id, index);
    }

    /// Returns the simulated local wall time.
    #[must_use]
    pub fn now(&self) -> LocalTime {
        self.now
    }

    /// Returns the alarm state.
    #[must_use]
    pub fn alarm(&self) -> &Alarm {
        &self.alarm
    }

    /// Returns the next ring, if any; none while the time is not set.
    #[must_use]
    pub fn alarm_next(&self) -> Option<LocalTime> {
        if !self.clock_synced {
            return None;
        }
        self.alarm.clock().next(self.now)
    }

    /// Returns whether the battery may not last until the next ring.
    #[must_use]
    pub fn alarm_low_battery_risk(&self) -> bool {
        low_battery_risk(self.now, self.alarm_next(), self.battery, self.charging)
    }

    /// Returns the Wake playlist episodes, in ring order.
    ///
    /// A switch of scenario reseeds it, so every id resolves.
    #[must_use]
    pub fn wake_playlist(&self) -> Vec<&Episode> {
        self.alarm
            .playlist()
            .iter()
            .filter_map(|&id| self.episode(id))
            .collect()
    }

    /// Returns the episode the next ring plays; `None` for the tone.
    #[must_use]
    pub fn wake_next(&self) -> Option<u32> {
        match self.wake_choice() {
            WakeChoice::Episode(id) => Some(id),
            WakeChoice::Tone => None,
        }
    }
}

#[cfg(test)]
#[path = "backend_alarm_tests.rs"]
mod backend_alarm_tests;
