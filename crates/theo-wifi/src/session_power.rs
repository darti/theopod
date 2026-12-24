//! Switching the radio on and off, to save energy (t-493).

use super::{Action, Actions, Session, State, push};

impl Session {
    /// Whether the user wants the radio on.
    pub fn on(&self) -> bool {
        self.on
    }

    /// Switches the radio; asking for its present state does nothing.
    ///
    /// Off, the session keeps the stored networks, which can still be
    /// forgotten and saved, and ignores scans and joins. On, it starts as
    /// after a boot: a full restart, then a scan.
    pub(super) fn power(&mut self, on: bool, actions: &mut Actions) {
        if self.on == on {
            return;
        }
        self.on = on;
        if on {
            self.restart_radio(actions);
            self.scan(actions);
            return;
        }
        self.state = State::Offline;
        self.current = None;
        self.attempt = None;
        self.scanning = false;
        // What it heard goes stale while it is off.
        self.last_seen.clear();
        self.scanned = false;
        self.rejected.clear();
        self.rejected_minutes = 0;
        self.refusals = None;
        self.last_failure = None;
        self.deaf_scans = 0;
        self.deaf_armed = false;
        push(actions, Action::StopRadio);
    }
}
