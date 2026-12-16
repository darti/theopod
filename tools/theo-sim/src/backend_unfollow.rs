//! Unfollowing a show (t-374, ADR-0052): the fake catalogue forgets it at
//! once, where the firmware purges its storage in background steps.

use super::{Backend, Playback};

impl Backend {
    /// Stops following a show: its episodes leave the catalogue, the
    /// selection and the Wake playlist, and its playback stops. Unknown ids
    /// are ignored.
    pub fn unfollow(&mut self, show: u32) {
        let Some(index) = self.shows.iter().position(|s| s.id == show) else {
            return;
        };
        self.shows.remove(index);
        if self.now_playing().is_some_and(|e| e.show_id == show) {
            self.current = None;
            self.playback = Playback::Stopped;
        }
        if self.selected == Some(show) {
            self.selected = None;
            self.select_year(None);
        }
        for e in self.episodes.iter().filter(|e| e.show_id == show) {
            self.alarm.remove(e.id);
        }
        self.episodes.retain(|e| e.show_id != show);
    }
}

#[cfg(test)]
#[path = "backend_unfollow_tests.rs"]
mod backend_unfollow_tests;
