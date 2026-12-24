//! Connection session: the Wi-Fi rules shared by the simulator and firmware.

use core::fmt;

use crate::credentials::{Passphrase, Ssid};
use crate::known::{KnownNetworks, MAX_KNOWN, Security, Seen};
use crate::nearby::{Away, MAX_NEARBY, Nearby};

/// Most access points one scan reports.
pub const MAX_SEEN: usize = 32;

/// Deaf scans in a row, offline, before the radio restarts.
///
/// After a drop the radio once stayed deaf for over 30 minutes, its own
/// network included (t-453); offline, scans run once a minute, so a deaf
/// radio restarts within three. Where nothing is in range, it restarts
/// every three minutes, which costs a scan's time.
///
/// A scan that fails or hears nothing is deaf. One that hears only
/// networks not stored is deaf after a drop or once a stored network was
/// heard, until a restart: a half-deaf radio heard a few distant networks
/// but not its own at -47 dBm (t-464), while a pod away from home hears
/// strangers on a healthy radio.
pub const DEAF_SCANS: u8 = 3;

/// Refusals of a stored secret, without a join between them, before its
/// network is rejected.
///
/// Only one network is counted at a time: a refusal of another network
/// starts the count again.
///
/// A router answers a busy or rate-limited join with the same handshake
/// timeout as a wrong passphrase: one refusal after 16 good joins locked
/// the home network out until the passphrase was retyped (t-455).
///
/// A half-deaf radio times out the handshake with its own router (t-464):
/// a refusal restarts the radio, and the first after a join is not
/// counted, so a changed passphrase is rejected at the fourth refusal.
pub const REFUSALS_BEFORE_REJECT: u8 = 3;

/// Minutes after the last rejection before every rejected network is tried
/// again on its own (one timer for all of them).
pub const REJECT_MINUTES: u8 = 10;

/// Connection state shown by the Settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not connected and not trying.
    Offline,
    /// An attempt is in progress.
    Connecting,
    /// Associated with an address.
    Connected,
    /// Connected, the clock not yet set (shown as connected).
    WaitingForTime,
    /// The last attempt was refused for its passphrase.
    WrongPassword,
    /// The last attempt found no network or timed out.
    Unreachable,
}

/// What the user asks for.
#[derive(Clone)]
pub enum Request {
    /// Scan for nearby networks.
    Scan,
    /// Join `ssid`; `None` uses the stored passphrase, or none if open.
    Connect {
        /// Network to join.
        ssid: Ssid,
        /// Typed passphrase.
        passphrase: Option<Passphrase>,
    },
    /// Forget a known network.
    Forget(Ssid),
    /// Abandon the attempt in progress.
    Cancel,
    /// Switch the radio on or off (t-493).
    Power(bool),
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scan => f.write_str("Scan"),
            Self::Connect { ssid, passphrase } => f
                .debug_struct("Connect")
                .field("ssid", ssid)
                .field("passphrase", &passphrase.as_ref().map(|_| "***"))
                .finish(),
            Self::Forget(ssid) => f.debug_tuple("Forget").field(ssid).finish(),
            Self::Cancel => f.write_str("Cancel"),
            Self::Power(on) => f.debug_tuple("Power").field(on).finish(),
        }
    }
}

/// What the radio, the clock or the flash reports.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "no allocator to box the scan; one event is moved per scan"
)]
pub enum Event {
    /// A scan finished.
    ScanDone(heapless::Vec<Seen, MAX_SEEN>),
    /// A scan failed.
    ScanFailed,
    /// The attempt associated with its access point.
    Associated,
    /// DHCP gave the attempt an address.
    DhcpUp,
    /// The access point refused the passphrase.
    AuthFailed,
    /// The attempt took too long.
    TimedOut,
    /// The connection was lost.
    Dropped,
    /// Connected, the clock is not set yet.
    TimeUnknown,
    /// The clock is set.
    TimeKnown,
    /// Whether the flash is busy (a download holds it).
    Busy(bool),
    /// The known networks were written.
    Saved,
    /// Writing the known networks failed.
    SaveFailed,
    /// The driver held a `Save` back: the flash is busy until `Busy(false)`.
    SaveDeferred,
}

/// What the driver must do next.
#[derive(Clone)]
pub enum Action {
    /// Start a scan.
    StartScan,
    /// Join a network.
    Connect {
        /// Network to join.
        ssid: Ssid,
        /// Secret, empty when open.
        passphrase: Passphrase,
        /// Security advertised by the access point.
        security: Security,
    },
    /// Leave the current network or attempt.
    Disconnect,
    /// Write the known networks to flash.
    Save,
    /// Stop and start the radio: [`DEAF_SCANS`] deaf scans, a refused
    /// stored secret (t-464), or a radio switched back on (t-493).
    RestartRadio,
    /// Leave any network and stop the radio until `RestartRadio` (t-493).
    ///
    /// The driver drops the radio actions queued before it.
    StopRadio,
}

impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StartScan => f.write_str("StartScan"),
            Self::Connect { ssid, security, .. } => f
                .debug_struct("Connect")
                .field("ssid", ssid)
                .field("passphrase", &"***")
                .field("security", security)
                .finish(),
            Self::Disconnect => f.write_str("Disconnect"),
            Self::Save => f.write_str("Save"),
            Self::RestartRadio => f.write_str("RestartRadio"),
            Self::StopRadio => f.write_str("StopRadio"),
        }
    }
}

/// The actions one input produces, in order.
pub type Actions = heapless::Vec<Action, 3>;

/// Why the last failed attempt failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The passphrase was refused.
    WrongPassword,
    /// Not in range, or timed out.
    Unreachable,
}

/// What the Settings screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// Network joined.
    pub current: Option<Ssid>,
    /// Network being tried.
    pub attempt: Option<Ssid>,
    /// Connection state.
    pub state: State,
    /// Whether a scan is running.
    pub scanning: bool,
    /// Nearby networks, the current one excluded.
    pub nearby: heapless::Vec<Nearby, MAX_NEARBY>,
    /// Stored networks the last completed scan did not find, the joined and
    /// tried ones excluded, most recent first. Empty before a first scan.
    pub away: heapless::Vec<Away, MAX_KNOWN>,
    /// Known networks whose passphrase was refused this session.
    pub rejected: heapless::Vec<Ssid, MAX_KNOWN>,
    /// The last failure, kept until a manual attempt or its network joins.
    pub last_failure: Option<(Ssid, Failure)>,
    /// Number of attempts started.
    pub attempt_id: u32,
}

/// How far an attempt went.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for a scan to find the target.
    Scanning,
    /// `Connect` issued, not associated yet.
    Joining,
    /// Associated, waiting for DHCP.
    Associated,
}

/// The one attempt in progress.
struct Attempt {
    ssid: Ssid,
    /// Typed passphrase; `None` uses the stored one, or open.
    passphrase: Option<Passphrase>,
    /// Security the attempt joins with, once the target was seen.
    security: Security,
    /// From `Request::Connect` (stored on success), else from `choose`.
    manual: bool,
    phase: Phase,
}

/// The connection rules.
///
/// Inputs (requests, events, ticks) return the [`Actions`] the driver runs
/// in order. Events carry no attempt id: an event that arrives when no
/// attempt is in the matching phase is stale and ignored.
pub struct Session {
    known: KnownNetworks,
    storable: bool,
    state: State,
    current: Option<Ssid>,
    attempt: Option<Attempt>,
    attempt_id: u32,
    scanning: bool,
    last_seen: heapless::Vec<Seen, MAX_SEEN>,
    /// A scan has completed: `last_seen` is a real answer.
    scanned: bool,
    rejected: heapless::Vec<Ssid, MAX_KNOWN>,
    last_failure: Option<(Ssid, Failure)>,
    busy: bool,
    /// A save waits for the flash to be free (`Busy(false)`).
    save_deferred: bool,
    /// A save failed and is retried on the next minute tick.
    save_retry: bool,
    /// Scans in a row, while offline, that failed or heard no stored
    /// network.
    deaf_scans: u8,
    /// The radio restarted (or booted) since the last join or refusal: a
    /// refusal now is the router's answer, not a half-deaf radio's (t-464).
    restarted: bool,
    /// Scans hearing only networks not stored count as deaf: set by a drop
    /// or a heard stored network, cleared by a deaf restart (t-464).
    deaf_armed: bool,
    /// Refusals of one network's stored secret since its last join, below
    /// the rejection.
    refusals: Option<(Ssid, u8)>,
    /// Minutes since the last rejection, while any network is rejected.
    rejected_minutes: u8,
    /// Whether the user wants the radio on (t-493).
    on: bool,
}

/// Appends `action`; three slots cover the longest lists (Disconnect, Save,
/// StartScan; RestartRadio, Connect, StartScan).
fn push(actions: &mut Actions, action: Action) {
    let pushed = actions.push(action);
    debug_assert!(pushed.is_ok(), "more than three actions for one input");
}

impl Session {
    /// A session over the stored networks, the radio on; `storable` is
    /// false without flash.
    pub fn new(known: KnownNetworks, storable: bool) -> Self {
        Self {
            known,
            storable,
            state: State::Offline,
            current: None,
            attempt: None,
            attempt_id: 0,
            scanning: false,
            last_seen: heapless::Vec::new(),
            scanned: false,
            rejected: heapless::Vec::new(),
            last_failure: None,
            busy: false,
            save_deferred: false,
            save_retry: false,
            deaf_scans: 0,
            restarted: true,
            deaf_armed: false,
            refusals: None,
            rejected_minutes: 0,
            on: true,
        }
    }

    /// Handles a user request.
    pub fn request(&mut self, request: Request) -> Actions {
        let mut actions = Actions::new();
        match request {
            // The radio is off: nothing to scan or join with.
            Request::Scan | Request::Connect { .. } if !self.on => {}
            Request::Scan => {
                if !self.scanning {
                    self.scan(&mut actions);
                }
            }
            Request::Connect { ssid, passphrase } => self.connect(ssid, passphrase, &mut actions),
            Request::Forget(ssid) => self.forget(&ssid, &mut actions),
            Request::Cancel => {
                if let Some(attempt) = self.attempt.take() {
                    self.state = State::Offline;
                    // A scan already runs for an attempt still waiting for one.
                    if attempt.phase != Phase::Scanning {
                        push(&mut actions, Action::Disconnect);
                        self.rescan(&mut actions);
                    }
                }
            }
            Request::Power(on) => self.power(on, &mut actions),
        }
        actions
    }

    /// Handles a radio, clock or flash event.
    pub fn event(&mut self, event: Event) -> Actions {
        let mut actions = Actions::new();
        match event {
            // Stale: the radio was switched off meanwhile. The other radio
            // events need an attempt or a network, and there is none.
            Event::ScanDone(_) | Event::ScanFailed if !self.on => {}
            Event::ScanDone(seen) => {
                let deaf = self.deaf_scan(&seen);
                let restart = self.deaf(deaf, &mut actions);
                self.scan_done(seen, &mut actions);
                if restart {
                    self.rescan(&mut actions);
                }
            }
            Event::ScanFailed => {
                let restart = self.deaf(true, &mut actions);
                self.scanning = false;
                // Without a scan the target cannot be found.
                if self.in_phase(&[Phase::Scanning]) {
                    self.fail(Failure::Unreachable);
                }
                if restart {
                    self.rescan(&mut actions);
                }
            }
            Event::Associated => {
                if let Some(attempt) = self.attempt.as_mut()
                    && attempt.phase == Phase::Joining
                {
                    attempt.phase = Phase::Associated;
                }
            }
            Event::DhcpUp => {
                if self.in_phase(&[Phase::Associated]) {
                    self.joined(&mut actions);
                }
            }
            Event::AuthFailed => {
                if self.in_phase(&[Phase::Joining, Phase::Associated]) {
                    // A half-deaf radio times out the handshake with its own
                    // router: restart it before the retry (t-464).
                    if self.fail(Failure::WrongPassword) {
                        self.restart_radio(&mut actions);
                    }
                    self.rescan(&mut actions);
                }
            }
            Event::TimedOut => {
                if self.in_phase(&[Phase::Joining, Phase::Associated]) {
                    self.fail(Failure::Unreachable);
                    self.rescan(&mut actions);
                }
            }
            Event::Dropped => {
                if self.current.take().is_some() {
                    self.state = State::Offline;
                    self.deaf_armed = true;
                    self.scan(&mut actions);
                }
            }
            Event::TimeUnknown => {
                if self.state == State::Connected {
                    self.state = State::WaitingForTime;
                }
            }
            Event::TimeKnown => {
                if self.state == State::WaitingForTime {
                    self.state = State::Connected;
                }
            }
            Event::Busy(busy) => {
                self.busy = busy;
                if !busy && self.save_deferred {
                    self.save_deferred = false;
                    push(&mut actions, Action::Save);
                }
            }
            Event::Saved => {}
            Event::SaveFailed => self.save_retry = self.storable,
            Event::SaveDeferred => {
                self.busy = true;
                self.save_deferred = self.storable;
            }
        }
        actions
    }

    /// Called once a minute: background rescans, save retries and the
    /// expiry of rejections after [`REJECT_MINUTES`].
    pub fn tick_minute(&mut self) -> Actions {
        let mut actions = Actions::new();
        if !self.rejected.is_empty() {
            self.rejected_minutes = self.rejected_minutes.saturating_add(1);
            if self.rejected_minutes >= REJECT_MINUTES {
                self.rejected.clear();
                self.rejected_minutes = 0;
            }
        }
        if self.save_retry {
            self.save_retry = false;
            self.save(&mut actions);
        }
        if self.on && self.current.is_none() && self.attempt.is_none() && !self.known.is_empty() {
            self.scan(&mut actions);
        }
        actions
    }

    /// What the screen shows.
    pub fn view(&self) -> View {
        View {
            current: self.current.clone(),
            attempt: self.attempt.as_ref().map(|a| a.ssid.clone()),
            state: self.state,
            scanning: self.scanning,
            nearby: crate::nearby::nearby(&self.last_seen, &self.known, self.current.as_ref()),
            away: self.away(),
            rejected: self.rejected.clone(),
            last_failure: self.last_failure.clone(),
            attempt_id: self.attempt_id,
        }
    }

    /// Stored networks out of range; none until a scan has completed.
    fn away(&self) -> heapless::Vec<Away, MAX_KNOWN> {
        if !self.scanned {
            return heapless::Vec::new();
        }
        let tried = self.attempt.as_ref().map(|a| &a.ssid);
        let skip: heapless::Vec<&Ssid, 2> = self.current.iter().chain(tried).collect();
        crate::nearby::away(&self.last_seen, &self.known, &skip)
    }

    /// The known networks.
    pub fn known(&self) -> &KnownNetworks {
        &self.known
    }

    fn in_phase(&self, phases: &[Phase]) -> bool {
        self.attempt
            .as_ref()
            .is_some_and(|a| phases.contains(&a.phase))
    }

    fn scan(&mut self, actions: &mut Actions) {
        self.scanning = true;
        push(actions, Action::StartScan);
    }

    /// Scans unless a scan already runs (its result serves the caller).
    fn rescan(&mut self, actions: &mut Actions) {
        if !self.scanning {
            self.scan(actions);
        }
    }

    /// Whether `seen` is a deaf scan (see [`DEAF_SCANS`]); a stored network
    /// in it arms the count of scans hearing only strangers.
    ///
    /// The attempt's target is heard too: a typed network is not stored.
    fn deaf_scan(&mut self, seen: &[Seen]) -> bool {
        if seen.is_empty() {
            return true;
        }
        let stored = seen.iter().any(|s| self.known.find(&s.ssid).is_some());
        self.deaf_armed |= stored;
        let target = self
            .attempt
            .as_ref()
            .is_some_and(|a| seen.iter().any(|s| s.ssid == a.ssid));
        self.deaf_armed && !stored && !target
    }

    /// Counts a scan that heard no stored network; emits `RestartRadio` at
    /// [`DEAF_SCANS`] in a row, and says so (the caller rescans after).
    ///
    /// Only offline: while joined the radio hears its network, and a
    /// restart would cut a working link for a busy or timed-out scan. Not
    /// during a join either, which the restart would cut.
    fn deaf(&mut self, deaf_scan: bool, actions: &mut Actions) -> bool {
        if !deaf_scan || self.current.is_some() {
            self.deaf_scans = 0;
            return false;
        }
        if self.in_phase(&[Phase::Joining, Phase::Associated]) {
            return false;
        }
        self.deaf_scans = self.deaf_scans.saturating_add(1);
        if self.deaf_scans < DEAF_SCANS {
            return false;
        }
        self.deaf_armed = false;
        self.restart_radio(actions);
        true
    }

    /// Emits `RestartRadio`. The driver cuts the running scan and drops one
    /// queued before it (`enqueue` in `src/device/network/wifi.rs`), so
    /// `scanning` clears and the caller's rescan goes out.
    fn restart_radio(&mut self, actions: &mut Actions) {
        self.deaf_scans = 0;
        self.restarted = true;
        self.scanning = false;
        push(actions, Action::RestartRadio);
    }

    /// Emits `Save` now, after `Busy(false)`, or never without flash.
    fn save(&mut self, actions: &mut Actions) {
        if !self.storable {
            return;
        }
        if self.busy {
            self.save_deferred = true;
        } else {
            push(actions, Action::Save);
        }
    }
}

#[path = "session_power.rs"]
mod power;
#[path = "session_rules.rs"]
mod rules;

#[cfg(test)]
#[path = "session_tests.rs"]
mod session_tests;
