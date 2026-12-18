//! What the screens show of the session: the banner, the Wi-Fi screen.
//!
//! Shared by the simulator and the firmware bindings of `ui/pod.slint`.

use crate::credentials::{Passphrase, Ssid};
use crate::known::MAX_KNOWN;
use crate::known::Security;
use crate::nearby::{Away, MAX_NEARBY, Nearby};
use crate::session::{Failure, Request, State, View};

/// Coarse network state shown by the banner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Neither joined nor trying.
    Offline,
    /// An attempt is in progress.
    Connecting,
    /// Joined, the clock set or not.
    Online,
}

/// The banner's [`Link`] for a session state.
///
/// Only the radio counts: joined without an SD card is still online.
pub fn link(state: State) -> Link {
    match state {
        State::Connected | State::WaitingForTime => Link::Online,
        State::Connecting => Link::Connecting,
        State::Offline | State::WrongPassword | State::Unreachable => Link::Offline,
    }
}

/// A state as the Wi-Fi screen shows it: `WifiState` in `ui/pod.slint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shade {
    /// Not joined, or no failure.
    Offline,
    /// An attempt is in progress.
    Connecting,
    /// Joined, the clock set or not.
    Connected,
    /// The password was refused.
    WrongPassword,
    /// The network did not answer.
    Unreachable,
}

/// One row of the nearby list: a `WifiNetwork` in `ui/pod.slint`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// Network name.
    pub ssid: &'a str,
    /// Whether it asks for a password.
    pub secured: bool,
    /// Whether a password is stored.
    pub known: bool,
    /// Whether its stored password was refused this session.
    pub rejected: bool,
    /// Signal bars, 1 to 3; 0 when the network is out of range.
    pub bars: i32,
}

/// Most rows of `wifi-networks`: a full nearby list and every stored network.
pub const MAX_ROWS: usize = MAX_NEARBY + MAX_KNOWN;

/// The `Pod` Wi-Fi members for a [`View`]; bindings only copy the fields.
///
/// Shared by the firmware and the simulator, so both show a view alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    /// `wifi-current`: the joined network, "" when none.
    pub current: &'a str,
    /// `wifi-attempt`: the network being tried, "" when none.
    pub attempt: &'a str,
    /// `wifi-state`: waiting for the clock shows as connected.
    pub state: Shade,
    /// `wifi-scanning`.
    pub scanning: bool,
    /// `wifi-failed-ssid`: the last failed network, "" when none.
    pub failed_ssid: &'a str,
    /// `wifi-failure`: why it failed, `Offline` when nothing failed.
    pub failure: Shade,
    /// `wifi-attempt-id`, saturated to a Slint `int`.
    pub attempt_id: i32,
    /// `wifi-networks`: the nearby networks, then the stored ones out of range
    /// (`bars` 0), each in the view's order.
    pub rows: heapless::Vec<Row<'a>, MAX_ROWS>,
}

impl<'a> Shown<'a> {
    /// Projects `view` onto the screen's members.
    pub fn of(view: &'a View) -> Self {
        let name = |ssid: Option<&'a Ssid>| ssid.map_or("", Ssid::as_str);
        let (failed, failure) = match &view.last_failure {
            Some((ssid, why)) => (Some(ssid), failure_shade(*why)),
            None => (None, Shade::Offline),
        };
        let mut rows = heapless::Vec::new();
        for nearby in &view.nearby {
            // `MAX_ROWS` holds both lists whole: always fits.
            let _ = rows.push(row(nearby, &view.rejected));
        }
        for away in &view.away {
            // `MAX_ROWS` holds both lists whole: always fits.
            let _ = rows.push(away_row(away, &view.rejected));
        }
        Self {
            current: name(view.current.as_ref()),
            attempt: name(view.attempt.as_ref()),
            state: state_shade(view.state),
            scanning: view.scanning,
            failed_ssid: name(failed),
            failure,
            attempt_id: i32::try_from(view.attempt_id).unwrap_or(i32::MAX),
            rows,
        }
    }
}

/// Waiting for the clock shows as connected.
fn state_shade(state: State) -> Shade {
    match state {
        State::Offline => Shade::Offline,
        State::Connecting => Shade::Connecting,
        State::Connected | State::WaitingForTime => Shade::Connected,
        State::WrongPassword => Shade::WrongPassword,
        State::Unreachable => Shade::Unreachable,
    }
}

/// A failure shows as the state it leaves.
fn failure_shade(failure: Failure) -> Shade {
    match failure {
        Failure::WrongPassword => Shade::WrongPassword,
        Failure::Unreachable => Shade::Unreachable,
    }
}

/// The row of one nearby network; `rejected` lists refused known ones.
fn row<'a>(nearby: &'a Nearby, rejected: &[Ssid]) -> Row<'a> {
    Row {
        ssid: nearby.ssid.as_str(),
        secured: nearby.security != Security::Open,
        known: nearby.known,
        rejected: rejected.contains(&nearby.ssid),
        bars: i32::from(nearby.bars),
    }
}

/// The row of a stored network out of range: no signal.
fn away_row<'a>(away: &'a Away, rejected: &[Ssid]) -> Row<'a> {
    Row {
        ssid: away.ssid.as_str(),
        secured: away.security != Security::Open,
        known: true,
        rejected: rejected.contains(&away.ssid),
        bars: 0,
    }
}

/// Converts `wifi-connect(ssid, password)`; `None` when either is invalid.
///
/// An empty password uses the stored one (or none when open). An invalid
/// one is refused here, before the session, as the UI only offers to join
/// a valid one.
pub fn connect_request(ssid: &str, password: &str) -> Option<Request> {
    let ssid = Ssid::new(ssid).ok()?;
    let passphrase = if password.is_empty() {
        None
    } else {
        Some(Passphrase::new(password).ok()?)
    };
    Some(Request::Connect { ssid, passphrase })
}

/// A network row's id for a list model: its SSID folded into one `int`.
///
/// A collision only resets a list's scroll position when it would have
/// been kept.
pub fn row_key(ssid: &str) -> i32 {
    ssid.bytes().fold(0_i32, |key, byte| {
        key.wrapping_mul(31).wrapping_add(i32::from(byte))
    })
}

/// Holds the screen's view back while its `Connect` waits in the queue.
///
/// The screen reads an attempt id that changed since it sent `Connect` as
/// that attempt's outcome. Queued, the request is not handled yet: a view
/// published meanwhile (an automatic attempt) would read as its outcome.
/// Until the network task has taken the request's ticket, the screen
/// keeps the last view it was shown, whole, so an id never comes without
/// its failure. A cancel, opening the screen or `max_pushes` pushes
/// release it.
#[derive(Debug)]
pub struct Held {
    shown: Option<View>,
    /// The awaited ticket and the pushes left before giving up on it.
    awaited: Option<(u32, u16)>,
    max_pushes: u16,
}

/// Whether ticket `handled` was taken at or after `ticket` (wrapping).
fn reached(handled: u32, ticket: u32) -> bool {
    handled.wrapping_sub(ticket) < u32::MAX / 2
}

impl Held {
    /// Nothing shown or awaited; a wait ends after `max_pushes` pushes.
    pub const fn new(max_pushes: u16) -> Self {
        Self {
            shown: None,
            awaited: None,
            max_pushes,
        }
    }

    /// The screen sent a `Connect` that got `ticket`.
    pub fn sent(&mut self, ticket: u32) {
        self.awaited = Some((ticket, self.max_pushes));
    }

    /// The screen no longer waits for an outcome: it cancelled, or opened.
    pub fn release(&mut self) {
        self.awaited = None;
    }

    /// The view to push, given the latest one and the last ticket handled.
    ///
    /// `None` when the screen already shows it.
    pub fn next(&mut self, latest: View, handled: u32) -> Option<&View> {
        if let Some((ticket, left)) = self.awaited {
            if reached(handled, ticket) || left == 0 {
                self.awaited = None;
            } else {
                self.awaited = Some((ticket, left - 1));
                if self.shown.is_some() {
                    return None;
                }
            }
        }
        if self.shown.as_ref() == Some(&latest) {
            return None;
        }
        self.shown = Some(latest);
        self.shown.as_ref()
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod screen_tests;
