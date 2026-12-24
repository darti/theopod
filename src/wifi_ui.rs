//! Binds the `Pod` Wi-Fi members and `TextEdit` to the network task (t-342).
//!
//! The mapping is `theo_wifi::Shown`, shared with the simulator. The
//! callbacks only queue a request ([`wifi::request`], never blocks); the
//! 250 ms tick pushes the network task's view ([`wifi::view`], a copy).
//! While a `Connect` from the screen waits in the queue, [`Held`] keeps
//! the screen on the view it had, so it never reads another attempt as the
//! outcome of its own. Passwords are never logged.
use alloc::{rc::Rc, vec::Vec};
use core::cell::RefCell;

use slint::{Model, ModelRc, VecModel};
use theo_wifi::{Held, Passphrase, Request, Row, Shade, Shown, Ssid, View};

use crate::{
    Pod, TextEdit, WifiNetwork, WifiState,
    device::{network::wifi, settings},
};

/// Pushes a screen `Connect` waits for, at most: 90 s at 4 a second. The
/// network task takes a request within about 50 s (a cut job, a leave and
/// a scan, each bounded).
const HOLD_PUSHES: u16 = 360;

/// The screen's view and its waits, shared by the callbacks and the tick.
pub struct Screen {
    held: RefCell<Held>,
}

impl Screen {
    /// Nothing shown yet.
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            held: RefCell::new(Held::new(HOLD_PUSHES)),
        })
    }
}

/// The screen's state; `Shade` is `WifiState` field for field.
fn state(shade: Shade) -> WifiState {
    match shade {
        Shade::Offline => WifiState::Offline,
        Shade::Connecting => WifiState::Connecting,
        Shade::Connected => WifiState::Connected,
        Shade::WrongPassword => WifiState::WrongPassword,
        Shade::Unreachable => WifiState::Unreachable,
    }
}

/// A nearby row, copied field for field.
fn network_row(row: &Row<'_>) -> WifiNetwork {
    WifiNetwork {
        ssid: row.ssid.into(),
        secured: row.secured,
        known: row.known,
        rejected: row.rejected,
        bars: row.bars,
    }
}

/// Pushes the network task's view, unless the screen must keep its own.
///
/// The attempt, its id and the failure go in one push, from one view. The
/// toggle shows the choice, not the radio, which may take seconds to follow.
pub fn push(pod: &Pod<'_>, screen: &Screen) {
    pod.set_wifi_on(settings::wifi_on());
    let (latest, handled) = wifi::view();
    let mut held = screen.held.borrow_mut();
    if let Some(view) = held.next(latest, handled) {
        show(pod, view);
    }
}

/// Writes `view` into the `Pod` Wi-Fi members ([`Shown`]).
///
/// The networks model installed by the first push is updated in place
/// afterwards, so the list keeps its scroll position.
fn show(pod: &Pod<'_>, view: &View) {
    let shown = Shown::of(view);
    pod.set_wifi_current(shown.current.into());
    pod.set_wifi_attempt(shown.attempt.into());
    pod.set_wifi_state(state(shown.state));
    pod.set_wifi_scanning(shown.scanning);
    pod.set_wifi_failed_ssid(shown.failed_ssid.into());
    pod.set_wifi_failure(state(shown.failure));
    pod.set_wifi_attempt_id(shown.attempt_id);

    let rows: Vec<WifiNetwork> = shown.rows.iter().map(network_row).collect();
    let current = pod.get_wifi_networks();
    match current.as_any().downcast_ref::<VecModel<WifiNetwork>>() {
        Some(model) => crate::pod::sync(model, rows, |row| theo_wifi::row_key(&row.ssid)),
        None => pod.set_wifi_networks(ModelRc::from(Rc::new(VecModel::from(rows)))),
    }
}

/// Registers the `Pod` Wi-Fi callbacks; the next tick pushes the result.
///
/// The switch alone is written at once, so a second quick tap undoes the
/// first instead of repeating it.
pub fn connect(pod: &Pod<'_>, screen: &Rc<Screen>, window: slint::Weak<crate::MainWindow>) {
    let s = screen.clone();
    pod.on_wifi_scan(move || {
        // The screen scans when it opens, and never while its `Connect`
        // waits (the rescan button is off): no outcome is awaited.
        s.held.borrow_mut().release();
        wifi::request(Request::Scan);
    });
    let s = screen.clone();
    pod.on_wifi_connect(move |ssid, password| {
        // Invalid input is ignored: the screen only offers a valid one.
        if let Some(request) = theo_wifi::connect_request(&ssid, &password)
            && let Some(ticket) = wifi::request(request)
        {
            s.held.borrow_mut().sent(ticket);
        }
    });
    pod.on_wifi_forget(|ssid| {
        if let Ok(ssid) = Ssid::new(&ssid) {
            wifi::request(Request::Forget(ssid));
        }
    });
    let s = screen.clone();
    pod.on_wifi_cancel(move || {
        s.held.borrow_mut().release();
        wifi::request(Request::Cancel);
    });
    let s = screen.clone();
    pod.on_wifi_power(move |on| {
        // Off drops a waiting `Connect`: no outcome is awaited.
        s.held.borrow_mut().release();
        settings::choose_wifi(on);
        wifi::request(Request::Power(on));
        if let Some(window) = window.upgrade() {
            slint::ComponentHandle::global::<Pod>(&window).set_wifi_on(on);
        }
    });
}

/// Binds the `TextEdit` global; pure, nothing logged: the text may be a
/// password.
pub fn connect_edit(edit: &TextEdit<'_>) {
    edit.on_passphrase_valid(|text| Passphrase::new(&text).is_ok());
}
