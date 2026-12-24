//! Fake Wi-Fi radio running the shared connection rules (t-342).
//!
//! [`FakeWifi`] wraps the `theo-wifi` [`Session`] the firmware runs, executes
//! its [`Action`]s against a fixed fake air and feeds the radio's [`Event`]s
//! back at fake times. Time is injected through [`FakeWifi::advance`]; the
//! known networks live in memory. Passwords are never printed.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use theo_wifi::{
    Action, Actions, Event, KnownNetworks, MAX_SEEN, Passphrase, Request, Security, Seen, Session,
    Ssid, State, View,
};

use crate::backend::Scenario;

/// Seconds from `Connect` to association and address (or refusal).
pub const CONNECT_SECONDS: u64 = 3;
/// Seconds a scan takes.
pub const SCAN_SECONDS: u64 = 2;
/// Seconds an access point that never answers takes to time out.
pub const TIMEOUT_SECONDS: u64 = 20;
/// The password of every secured fake network.
pub const PASSWORD: &str = "theo1234";
/// The network stored at boot.
const HOME: &str = "Maison-Box";
/// Also stored at boot, never in the fake air: out of range (t-389).
const AWAY: &str = "Bureau";
/// Seconds between two `tick_minute` calls.
const MINUTE: Duration = Duration::from_secs(60);

/// One fake access point.
struct Station {
    /// Broadcast name; empty for a hidden network.
    ssid: &'static str,
    rssi: i8,
    security: Security,
    /// Whether it answers a `Connect`; one that does not times out.
    answers: bool,
}

/// The fake air of every scenario but [`Scenario::NoWifi`].
const AIR: [Station; 6] = [
    Station {
        ssid: HOME,
        rssi: -55,
        security: Security::Wpa2,
        answers: true,
    },
    Station {
        ssid: "Mamie",
        rssi: -68,
        security: Security::Wpa2,
        answers: false,
    },
    Station {
        ssid: "Livebox-12AB",
        rssi: -72,
        security: Security::Wpa2,
        answers: true,
    },
    Station {
        ssid: "Café",
        rssi: -80,
        security: Security::Open,
        answers: true,
    },
    // Enterprise: the pod cannot join it, the list hides it.
    Station {
        ssid: "Labo",
        rssi: -64,
        security: Security::Unsupported,
        answers: true,
    },
    // Hidden: an empty SSID is not a valid `Ssid`, the scan drops it.
    Station {
        ssid: "",
        rssi: -75,
        security: Security::Wpa2,
        answers: true,
    },
];

/// One step of a `Connect` outcome, as the radio reports it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Associated,
    DhcpUp,
    AuthFailed,
    TimedOut,
}

/// A radio report due at a fake time.
enum Report {
    /// The scan ends; its result is read from the air when it is due.
    Scan,
    /// The outcome of the current `Connect`; `Disconnect` cancels it.
    Attempt(Outcome),
}

/// A report and when it is due.
struct Pending {
    at: Duration,
    report: Report,
}

/// The fake radio, its air and the connection session.
pub struct FakeWifi {
    session: Session,
    /// The in-memory store: `Save` copies the session's networks here.
    stored: KnownNetworks,
    /// Whether the fake air is on (the simulator's Wi-Fi switch).
    air: bool,
    now: Duration,
    next_minute: Duration,
    /// Reports in due order (equal times keep their issue order).
    pending: VecDeque<Pending>,
}

impl fmt::Debug for FakeWifi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FakeWifi")
            .field("view", &self.session.view())
            .field("stored", &self.stored)
            .field("air", &self.air)
            .field("now", &self.now)
            .field("pending", &self.pending.len())
            .finish()
    }
}

/// The boot store: Maison-Box, the most recent, and Bureau, out of range,
/// both with the fake password.
fn boot_store() -> KnownNetworks {
    let mut known = KnownNetworks::new();
    for name in [AWAY, HOME] {
        if let (Ok(ssid), Ok(passphrase)) = (Ssid::new(name), Passphrase::new(PASSWORD)) {
            known.remember(ssid, passphrase, Security::Wpa2);
        }
    }
    known
}

impl FakeWifi {
    /// Boots the radio: Maison-Box and Bureau are stored and a first scan starts.
    ///
    /// [`Scenario::NoWifi`] starts with the air off.
    #[must_use]
    pub fn new(scenario: Scenario) -> Self {
        let stored = boot_store();
        let mut wifi = Self {
            session: Session::new(stored.clone(), true),
            stored,
            air: scenario != Scenario::NoWifi,
            now: Duration::ZERO,
            next_minute: MINUTE,
            pending: VecDeque::new(),
        };
        wifi.request(Request::Scan);
        wifi
    }

    /// Hands a user request to the session and runs its actions.
    pub fn request(&mut self, request: Request) {
        let actions = self.session.request(request);
        self.run(actions);
    }

    /// Advances fake time, delivering every report and minute tick due.
    pub fn advance(&mut self, elapsed: Duration) {
        let target = self.now.saturating_add(elapsed);
        loop {
            let report = self
                .pending
                .front()
                .map(|p| p.at)
                .filter(|at| *at <= target);
            let minute = Some(self.next_minute).filter(|at| *at <= target);
            match (report, minute) {
                (Some(at), minute) if minute.is_none_or(|m| at <= m) => {
                    self.now = at;
                    if let Some(due) = self.pending.pop_front() {
                        self.deliver(due.report);
                    }
                }
                (_, Some(at)) => {
                    self.now = at;
                    self.next_minute = at.saturating_add(MINUTE);
                    let actions = self.session.tick_minute();
                    self.run(actions);
                }
                (_, None) => break,
            }
        }
        self.now = target;
    }

    /// Simulator control: the fake air comes on or goes off.
    ///
    /// Off drops the connection; on starts a scan.
    pub fn set_air(&mut self, on: bool) {
        if self.air == on {
            return;
        }
        self.air = on;
        if on {
            self.request(Request::Scan);
        } else {
            self.feed(Event::Dropped);
        }
    }

    /// Whether the fake air is on.
    #[must_use]
    pub fn air(&self) -> bool {
        self.air
    }

    /// What the Settings screen shows.
    #[must_use]
    pub fn view(&self) -> View {
        self.session.view()
    }

    /// Whether the user has Wi-Fi on; not the fake air ([`FakeWifi::air`]).
    #[must_use]
    pub fn on(&self) -> bool {
        self.session.on()
    }

    /// The connection state.
    #[must_use]
    pub fn state(&self) -> State {
        self.session.view().state
    }

    /// The in-memory store, as last saved.
    #[must_use]
    pub fn stored(&self) -> &KnownNetworks {
        &self.stored
    }

    fn feed(&mut self, event: Event) {
        let actions = self.session.event(event);
        self.run(actions);
    }

    /// Runs `actions` in order, then those they lead to.
    fn run(&mut self, actions: Actions) {
        for action in actions {
            match action {
                Action::StartScan => self.schedule(SCAN_SECONDS, Report::Scan),
                Action::Connect {
                    ssid, passphrase, ..
                } => self.join(&ssid, &passphrase),
                // R6: events carry no attempt id, so the radio drops the
                // outcome of the attempt it leaves. The simulated radio
                // never goes deaf.
                Action::Disconnect => self
                    .pending
                    .retain(|p| !matches!(p.report, Report::Attempt(_))),
                // A stopped or restarted radio also loses its scan.
                Action::StopRadio | Action::RestartRadio => self.pending.clear(),
                Action::Save => {
                    self.stored = self.session.known().clone();
                    self.feed(Event::Saved);
                }
            }
        }
    }

    /// Schedules the outcome of joining `ssid` with `passphrase`.
    fn join(&mut self, ssid: &Ssid, passphrase: &Passphrase) {
        let station = self.on_air().find(|s| s.answers && s.ssid == ssid.as_str());
        let Some(station) = station else {
            self.schedule(TIMEOUT_SECONDS, Report::Attempt(Outcome::TimedOut));
            return;
        };
        if station.security == Security::Open || passphrase.expose() == PASSWORD {
            self.schedule(CONNECT_SECONDS, Report::Attempt(Outcome::Associated));
            self.schedule(CONNECT_SECONDS, Report::Attempt(Outcome::DhcpUp));
        } else {
            self.schedule(CONNECT_SECONDS, Report::Attempt(Outcome::AuthFailed));
        }
    }

    /// Queues `report` in `seconds`, after the reports due no later.
    fn schedule(&mut self, seconds: u64, report: Report) {
        let at = self.now.saturating_add(Duration::from_secs(seconds));
        let index = self.pending.partition_point(|p| p.at <= at);
        self.pending.insert(index, Pending { at, report });
    }

    fn deliver(&mut self, report: Report) {
        let event = match report {
            Report::Scan => Event::ScanDone(self.scan()),
            // The air went off since the `Connect`: nothing answers.
            Report::Attempt(Outcome::Associated | Outcome::DhcpUp) if !self.air => Event::TimedOut,
            Report::Attempt(Outcome::Associated) => Event::Associated,
            Report::Attempt(Outcome::DhcpUp) => Event::DhcpUp,
            Report::Attempt(Outcome::AuthFailed) => Event::AuthFailed,
            Report::Attempt(Outcome::TimedOut) => Event::TimedOut,
        };
        self.feed(event);
    }

    /// The stations on the air now.
    fn on_air(&self) -> impl Iterator<Item = &'static Station> {
        let air: &'static [Station] = if self.air { &AIR } else { &[] };
        air.iter()
    }

    /// What a scan reports: hidden (empty) names are dropped.
    fn scan(&self) -> heapless::Vec<Seen, MAX_SEEN> {
        self.on_air()
            .filter_map(|station| {
                Some(Seen {
                    ssid: Ssid::new(station.ssid).ok()?,
                    rssi: station.rssi,
                    security: station.security,
                })
            })
            .take(MAX_SEEN)
            .collect()
    }
}

#[cfg(test)]
#[path = "backend_wifi_tests.rs"]
mod backend_wifi_tests;
