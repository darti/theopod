//! Wi-Fi networks chosen on the device: requests, view and session loop (t-342).
//!
//! - [`request`]: a non-blocking push from the UI or the setup task.
//! - [`view`]: the latest [`View`], copied for the 250 ms UI tick, with the
//!   ticket of the last request it includes; [`state`] alone for the banner.
//! - [`serve`]: runs the `theo-wifi` [`Session`] against esp-radio.
//!
//! Only this loop touches the controller, one esp-radio call at a time:
//! with the stack it holds at most one of esp-radio's 2 event subscribers
//! (a third panics). Passwords never reach a log line: `Request` and
//! `Action` print them redacted, and the station config is never printed.
use core::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::pin,
    sync::atomic::Ordering,
    task::Poll,
};
use embassy_futures::select::{Either, Either3, select, select3};
use embassy_net::Stack;
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    waitqueue::AtomicWaker,
};
use embassy_time::{Duration, Instant, Ticker, with_deadline, with_timeout};
use embedded_tls::TlsClock;
use esp_radio::wifi::{
    Config, ConnectionError, WifiController, WifiError,
    scan::{ScanConfig, ScanTypeConfig},
};
use theo_podcasts::worker::Error;
use theo_wifi::{
    Action, Actions, Event, KnownNetworks, Passphrase, Request, Security, Session, Ssid, State,
    View,
    queue::{Admission, Queue},
    radio, wipe,
};

use super::{Clock, LINK_UP, LinkState, RF_READY, job, sync};
use crate::device::{
    flash_busy::busy,
    settings::{self, SaveError},
};

mod diag;
mod esp;
use esp::{failure_event, station};

/// Association bound, then DHCP bound, as before t-342.
const JOIN: Duration = Duration::from_secs(20);
/// Scan bound; a timeout reads as a failed scan.
const SCAN: Duration = Duration::from_secs(10);
/// Bound of a disconnect, and of the stack seeing the link go down.
const LEAVE: Duration = Duration::from_secs(5);
/// Period of the time and busy checks; 12 of them make the minute tick.
const HOUSEKEEPING: Duration = Duration::from_secs(5);
/// Access points read from one scan, before the 32 strongest are kept.
const SCAN_MAX: usize = 64;
/// Active scan time per channel. esp-radio's 10-20 ms missed a -70 dBm
/// access point in about half the scans (t-414); ESP-IDF waits up to
/// 120 ms. 13 channels then take about 1.6 s, well under [`SCAN`].
const SCAN_DWELL: ScanTypeConfig = ScanTypeConfig::Active {
    min: esp_hal::time::Duration::from_millis(30),
    max: esp_hal::time::Duration::from_millis(120),
};
static REQUESTS: Mutex<CriticalSectionRawMutex, RefCell<Queue>> =
    Mutex::new(RefCell::new(Queue::new()));
static REQUEST_WAKER: AtomicWaker = AtomicWaker::new();
/// The latest view, and the ticket of the last request it includes.
static VIEW: Mutex<CriticalSectionRawMutex, RefCell<Option<(View, u32)>>> =
    Mutex::new(RefCell::new(None));

/// Queues `request` for the network task; its ticket. Never blocks.
///
/// Full, the queue drops a `Scan`, then the oldest `Connect`; a `Cancel`
/// or a `Power(false)` drops every queued `Connect`; a `Cancel`, a `Power`
/// or a `Forget` is never dropped
/// ([`theo_wifi::queue::admit`]). `None` when a queued request covers it,
/// or when it was dropped.
pub fn request(request: Request) -> Option<u32> {
    match REQUESTS.lock(|queue| queue.borrow_mut().push(request)) {
        Ok(ticket) => {
            REQUEST_WAKER.wake();
            Some(ticket)
        }
        Err(Admission::Refused) => {
            log::warn!("wifi: request queue full; request dropped");
            None
        }
        Err(_) => None,
    }
}

/// The latest session view and the ticket of the last request it includes.
///
/// Offline, ticket 0, until the loop publishes one and after it ends.
pub fn view() -> (View, u32) {
    VIEW.lock(|view| view.borrow().clone()).unwrap_or_else(|| {
        let offline = View {
            current: None,
            attempt: None,
            state: State::Offline,
            scanning: false,
            nearby: heapless::Vec::new(),
            away: heapless::Vec::new(),
            rejected: heapless::Vec::new(),
            last_failure: None,
            attempt_id: 0,
        };
        (offline, 0)
    })
}

/// The latest connection state, without copying the whole view.
pub fn state() -> State {
    VIEW.lock(|view| {
        view.borrow()
            .as_ref()
            .map_or(State::Offline, |(view, _)| view.state)
    })
}

/// Drops the published view and the queued requests once the loop has
/// ended: offline from now on, and no typed passphrase outlives the task.
///
/// A screen still waiting for a request gives up after its own bound
/// (`theo_wifi::Held`): a stopped loop handles nothing.
pub(super) fn clear() {
    VIEW.lock(|view| *view.borrow_mut() = None);
    // Tickets keep counting: a restarted loop never reuses one.
    REQUESTS.lock(|queue| queue.borrow_mut().clear());
}

/// The next queued request, with its ticket.
fn next_request() -> impl Future<Output = (u32, Request)> {
    poll_fn(|cx| {
        REQUEST_WAKER.register(cx.waker());
        let next = REQUESTS.lock(|queue| queue.borrow_mut().pop());
        match next {
            Some(request) => Poll::Ready(request),
            None => Poll::Pending,
        }
    })
}

/// Where the current association stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    /// Neither associated nor trying.
    Down,
    /// Associated, waiting for DHCP until the deadline.
    Dhcp(Instant),
    /// Associated with an address.
    Up,
}

/// Hands `session`'s view to the screen, with the last ticket it handled.
fn publish(session: &Session, handled: u32) {
    let view = session.view();
    VIEW.lock(|slot| *slot.borrow_mut() = Some((view, handled)));
}

/// The session and the radio it drives.
struct Radio<'a, 'c> {
    controller: &'a mut WifiController<'c>,
    stack: Stack<'a>,
    session: Session,
    link: Link,
    /// Actions not run yet, in order ([`enqueue`]).
    pending: heapless::Vec<Action, 8>,
    /// Last `Busy` fed to the session.
    busy: bool,
    /// Last time trust fed to the session.
    time: Option<bool>,
    /// Ticket of the last request handed to the session.
    handled: u32,
    /// The radio was stopped ([`Radio::stop`]): only a reinit starts it.
    stopped: bool,
}

/// Appends `actions` to `pending`, coalescing `StartScan`, `Save`,
/// `RestartRadio` and `StopRadio`. A `StopRadio` drops the radio actions
/// before it: none may run once the user switched Wi-Fi off (t-493).
fn enqueue(pending: &mut heapless::Vec<Action, 8>, actions: Actions) {
    for action in actions {
        let duplicate = match action {
            Action::StartScan => pending.iter().any(|a| matches!(a, Action::StartScan)),
            Action::Save => pending.iter().any(|a| matches!(a, Action::Save)),
            Action::RestartRadio => {
                // A scan queued before the restart would run on the deaf
                // radio and swallow the rescan the session sends after it.
                pending.retain(|a| !matches!(a, Action::StartScan));
                pending.iter().any(|a| matches!(a, Action::RestartRadio))
            }
            Action::StopRadio => {
                // `wipe::remove`: no copy of a `Connect`'s passphrase stays.
                while let Some(index) = pending
                    .iter()
                    .position(|a| !matches!(a, Action::Save | Action::StopRadio))
                {
                    drop(wipe::remove(pending, index));
                }
                pending.iter().any(|a| matches!(a, Action::StopRadio))
            }
            _ => false,
        };
        if duplicate {
            log::debug!("wifi: {action:?} coalesced");
        } else if pending.push(action).is_err() {
            log::error!("wifi: action queue full; action dropped");
        }
    }
}

/// Runs the session loop for the whole session; never returns.
///
/// STOP ends it from outside: the catalogue returns and the task's select
/// drops this future.
pub(super) async fn serve(
    controller: &mut WifiController<'_>,
    stack: Stack<'_>,
) -> Result<(), Error> {
    diag::install();
    let (session, first_scan) = start(settings::load_networks().await);
    let mut radio = Radio {
        controller,
        stack,
        session,
        link: Link::Down,
        pending: heapless::Vec::new(),
        busy: false,
        time: None,
        handled: 0,
        stopped: false,
    };
    // Switched off before this start: the driver, started by its init,
    // stops before any scan (t-493).
    let first = if settings::wifi_on() {
        first_scan.then_some(Request::Scan)
    } else {
        Some(Request::Power(false))
    };
    if let Some(request) = first {
        let actions = radio.session.request(request);
        enqueue(&mut radio.pending, actions);
    }
    radio.run().await
}

/// The session over the stored networks (`None`: no store), and whether
/// to scan first.
///
/// Not inlined in [`serve`]: a list borrowed there stays in its future
/// across the session loop's await.
fn start(loaded: Option<KnownNetworks>) -> (Session, bool) {
    let has_store = loaded.is_some();
    let known = loaded.unwrap_or_default();
    log::info!("wifi: {} known network(s)", known.iter().count());
    let first_scan = !known.is_empty();
    (Session::new(known, has_store), first_scan)
}

/// Minute ticks are counted in [`HOUSEKEEPING`] periods.
const TICKS_PER_MINUTE: u8 = 12;

impl Radio<'_, '_> {
    async fn run(&mut self) -> Result<(), Error> {
        let mut ticker = Ticker::every(HOUSEKEEPING);
        let mut ticks = 0u8;
        #[cfg(feature = "wifi-scan-stress")]
        let mut drops = 0u8;
        loop {
            self.housekeeping();
            while !self.pending.is_empty() {
                // No copy of a `Connect`'s passphrase stays in `pending`.
                let action = wipe::remove(&mut self.pending, 0);
                // The screen sees the state this action starts from
                // (scanning, connecting) while it runs.
                publish(&self.session, self.handled);
                self.perform(action).await;
                self.housekeeping();
            }
            publish(&self.session, self.handled);
            match select3(next_request(), self.link_event(), ticker.next()).await {
                Either3::First((ticket, request)) => self.request(ticket, request),
                Either3::Second(event) => self.link_changed(event).await,
                Either3::Third(()) => {
                    ticks += 1;
                    #[cfg(feature = "wifi-scan-stress")]
                    if ticks.is_multiple_of(diag::STRESS_TICKS) && matches!(self.link, Link::Up) {
                        drops += 1;
                        if drops >= diag::STRESS_RESTART_DROPS {
                            drops = 0;
                            // The restart a deaf radio gets, on a hearing
                            // one: the rescan and rejoin must follow it.
                            // `RestartRadio` leaves the network itself.
                            log::warn!("wifi: stress restart");
                            self.link_changed(Event::Dropped).await;
                            self.perform(Action::RestartRadio).await;
                        } else {
                            // Dropped by the link watch, as a router's drop.
                            log::warn!("wifi: stress drop");
                            let _ = with_timeout(LEAVE, self.controller.disconnect_async()).await;
                        }
                    }
                    if ticks >= TICKS_PER_MINUTE {
                        ticks = 0;
                        let actions = self.session.tick_minute();
                        enqueue(&mut self.pending, actions);
                    }
                }
            }
        }
    }

    /// Hands `request` to the session; the next publish includes it.
    fn request(&mut self, ticket: u32, request: Request) {
        log::info!("wifi: {request:?}");
        self.handled = ticket;
        let actions = self.session.request(request);
        enqueue(&mut self.pending, actions);
    }

    fn feed(&mut self, event: Event) {
        match &event {
            Event::ScanDone(seen) => log::info!("wifi: scan done, {} usable", seen.len()),
            event => log::debug!("wifi: {event:?}"),
        }
        let actions = self.session.event(event);
        enqueue(&mut self.pending, actions);
    }

    /// Feeds the time trust and `Busy` when they change.
    fn housekeeping(&mut self) {
        let time = Clock::now().is_some();
        if self.time != Some(time) {
            self.time = Some(time);
            self.feed(if time {
                Event::TimeKnown
            } else {
                Event::TimeUnknown
            });
        }
        let busy = busy();
        if self.busy != busy {
            self.busy = busy;
            self.feed(Event::Busy(busy));
        }
    }

    /// The next event of the current association.
    async fn link_event(&self) -> Event {
        let controller: &WifiController<'_> = self.controller;
        match self.link {
            Link::Down => core::future::pending().await,
            Link::Dhcp(deadline) => {
                match select(
                    with_deadline(deadline, self.stack.wait_config_up()),
                    controller.wait_for_disconnect_async(),
                )
                .await
                {
                    Either::First(Ok(())) => Event::DhcpUp,
                    Either::First(Err(_)) => {
                        log::warn!(
                            "wifi: DHCP timeout ({} s); {}",
                            JOIN.as_secs(),
                            LinkState(controller, self.stack)
                        );
                        Event::TimedOut
                    }
                    Either::Second(Ok(info)) => {
                        log::warn!(
                            "wifi: dropped before DHCP: {:?}, rssi {}",
                            info.reason,
                            info.rssi
                        );
                        failure_event(info.reason)
                    }
                    Either::Second(Err(error)) => {
                        log::warn!("wifi: disconnect watch {error:?}");
                        Event::TimedOut
                    }
                }
            }
            Link::Up => {
                match controller.wait_for_disconnect_async().await {
                    Ok(info) => log::warn!(
                        "wifi: disconnected: {:?}, rssi {}; {}",
                        info.reason,
                        info.rssi,
                        LinkState(controller, self.stack)
                    ),
                    Err(error) => log::warn!("wifi: disconnect watch {error:?}"),
                }
                Event::Dropped
            }
        }
    }

    /// Applies a link event to [`LINK_UP`], then feeds it.
    async fn link_changed(&mut self, event: Event) {
        match event {
            Event::DhcpUp => {
                // An association proves the radio runs, even when the end of
                // a `reinit` failed: TLS asserts this once the link is up.
                RF_READY.store(true, Ordering::Release);
                LINK_UP.store(true, Ordering::Release);
                self.link = Link::Up;
                log::info!("wifi: DHCP up; {}", LinkState(self.controller, self.stack));
                // A new link synchronizes, and wakes a catalogue waiting for it.
                sync();
                // `Connected` becomes `WaitingForTime` only on a time event.
                self.time = None;
            }
            Event::Dropped => {
                LINK_UP.store(false, Ordering::Release);
                self.link = Link::Down;
            }
            // The attempt failed while associated: leave before the next.
            _ => self.leave().await,
        }
        self.feed(event);
    }

    async fn perform(&mut self, action: Action) {
        log::info!("wifi: {action:?}");
        match action {
            Action::Save => {
                // `self.busy` is up to one housekeeping period old: playback
                // started since would stall on the flash write (core 1
                // parks), so the owner checks again right before writing.
                let event = match settings::save_networks(self.session.known()).await {
                    Ok(()) => Event::Saved,
                    Err(SaveError::Busy) => {
                        log::info!("wifi: flash busy; save deferred");
                        self.busy = true;
                        Event::SaveDeferred
                    }
                    Err(SaveError::Failed | SaveError::NoStore) => Event::SaveFailed,
                };
                self.feed(event);
            }
            Action::StartScan => {
                let _cut = job::abort_job().await;
                let event = self.scan().await;
                self.feed(event);
            }
            Action::Disconnect => {
                let _cut = job::abort_job().await;
                self.leave().await;
            }
            Action::RestartRadio => {
                let _cut = job::abort_job().await;
                self.leave().await;
                if self.stopped {
                    self.reinit();
                } else {
                    // The reinit of a running radio panicked the SD core
                    // in the radio's timer task, the SD card lost until
                    // reboot (t-497): a deaf radio waits for the reboot.
                    log::warn!("wifi: radio restart skipped (t-497)");
                }
            }
            Action::StopRadio => {
                let _cut = job::abort_job().await;
                self.leave().await;
                self.stop();
            }
            Action::Connect {
                ssid,
                passphrase,
                security,
            } => {
                let _cut = job::abort_job().await;
                self.join(&ssid, &passphrase, security).await;
            }
        }
    }

    /// One bounded scan, as a session event.
    async fn scan(&mut self) -> Event {
        let config = ScanConfig::default()
            .with_max(SCAN_MAX)
            .with_scan_type(SCAN_DWELL);
        log::debug!("wifi: scan start");
        match with_timeout(SCAN, self.controller.scan_async(&config)).await {
            Ok(Ok(found)) => {
                log::info!("wifi: scan found {} access point(s)", found.len());
                // Names only, never a secret: shows why a network is missed (t-414).
                for ap in found.iter() {
                    log::info!(
                        "wifi:   {:?} ch {} rssi {} {:?}",
                        ap.ssid.as_str(),
                        ap.channel,
                        ap.signal_strength,
                        ap.auth_method
                    );
                }
                Event::ScanDone(radio::scan_results(found.iter().map(esp::raw_ap)))
            }
            Ok(Err(error)) => {
                log::warn!("wifi: scan failed: {error:?}");
                Event::ScanFailed
            }
            Err(_) => {
                log::warn!("wifi: scan timeout ({} s)", SCAN.as_secs());
                Event::ScanFailed
            }
        }
    }

    /// Stops the radio, to save power while Wi-Fi is off (t-493).
    ///
    /// A failure leaves it idle but powered; [`Self::reinit`] recovers both.
    fn stop(&mut self) {
        // The hardware RNG draws on the radio's noise: no TLS until it is
        // back. Nothing asks for any, the link being down.
        RF_READY.store(false, Ordering::Release);
        // Even a failed stop asks for the reinit, which recovers it.
        self.stopped = true;
        match self.controller.stop() {
            Ok(()) => log::info!("wifi: radio stopped"),
            Err(error) => log::warn!("wifi: radio not stopped: {error:?}"),
        }
    }

    /// Reinitializes the driver of a deaf or stopped radio.
    ///
    /// A stop and start, even with the station's network cleared, left it
    /// deaf; a full deinit and init cured it (t-453, ADR-0064). A failure
    /// leaves the driver down: scans then fail, count as deaf, and the
    /// session asks for the next reinit.
    fn reinit(&mut self) {
        match self.controller.reinit(&super::controller_config()) {
            Ok(()) => {
                RF_READY.store(true, Ordering::Release);
                self.stopped = false;
                log::warn!("wifi: radio reinitialized");
            }
            Err(error) => log::warn!("wifi: radio not reinitialized: {error:?}"),
        }
    }

    /// Leaves the current association, then waits for the stack to see it.
    ///
    /// Once the link is down the stack has reset DHCP, so the next
    /// association cannot reuse this one's lease (R6).
    async fn leave(&mut self) {
        LINK_UP.store(false, Ordering::Release);
        self.link = Link::Down;
        match with_timeout(LEAVE, self.controller.disconnect_async()).await {
            Ok(Ok(_)) | Ok(Err(WifiError::NotConnected)) => (),
            Ok(Err(error)) => log::warn!("wifi: disconnect failed: {error:?}"),
            Err(_) => log::warn!("wifi: disconnect timeout ({} s)", LEAVE.as_secs()),
        }
        if with_timeout(LEAVE, self.stack.wait_link_down())
            .await
            .is_err()
        {
            log::warn!("wifi: link still up {} s after leaving", LEAVE.as_secs());
        }
    }

    /// Joins `ssid`, feeding the outcome; a request asking to leave cuts it.
    async fn join(&mut self, ssid: &Ssid, passphrase: &Passphrase, security: Security) {
        // Also ends an attempt the driver may still be making.
        self.leave().await;
        let Some(station) = station(ssid, passphrase, security) else {
            log::warn!("wifi: {ssid:?} not joinable as {security:?}");
            self.feed(Event::TimedOut);
            return;
        };
        if let Err(error) = self.controller.set_config(&Config::Station(station)) {
            log::warn!("wifi: station config refused: {error:?}");
            self.feed(Event::TimedOut);
            return;
        }
        let outcome = {
            let mut connect = pin!(with_timeout(JOIN, self.controller.connect_async()));
            loop {
                match select(connect.as_mut(), next_request()).await {
                    Either::First(outcome) => break Some(outcome),
                    Either::Second((ticket, request)) => {
                        log::info!("wifi: {request:?}");
                        self.handled = ticket;
                        let actions = self.session.request(request);
                        let cut = actions
                            .iter()
                            .any(|a| matches!(a, Action::Disconnect | Action::StopRadio));
                        enqueue(&mut self.pending, actions);
                        publish(&self.session, self.handled);
                        if cut {
                            break None;
                        }
                    }
                }
            }
        };
        match outcome {
            None => {
                log::info!("wifi: attempt on {ssid:?} cut");
                // Leave now: a queued scan must not run while the driver
                // is still connecting. The queued `Disconnect` or
                // `StopRadio` then finds nothing to end.
                self.leave().await;
            }
            Some(Ok(Ok(info))) => {
                log::info!("wifi: associated with {ssid:?}, channel {}", info.channel);
                self.link = Link::Dhcp(Instant::now() + JOIN);
                self.feed(Event::Associated);
            }
            Some(Ok(Err(ConnectionError::Failed(info)))) => {
                log::warn!(
                    "wifi: {ssid:?} refused: {:?}, rssi {}",
                    info.reason,
                    info.rssi
                );
                // Already off; this only waits for the stack to see it.
                self.leave().await;
                self.feed(failure_event(info.reason));
            }
            Some(Ok(Err(error))) => {
                log::warn!("wifi: connect to {ssid:?} failed: {error:?}");
                self.leave().await;
                self.feed(Event::TimedOut);
            }
            Some(Err(_)) => {
                log::warn!(
                    "wifi: connect to {ssid:?} timeout ({} s); {}",
                    JOIN.as_secs(),
                    LinkState(self.controller, self.stack)
                );
                self.leave().await;
                self.feed(Event::TimedOut);
            }
        }
    }
}
