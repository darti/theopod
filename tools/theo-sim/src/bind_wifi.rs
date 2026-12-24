//! Maps the fake Wi-Fi radio onto the `Pod` Wi-Fi members (t-342).
//!
//! `push` copies [`Shown`], the mapping shared with the firmware; the
//! callbacks turn the UI's strings into [`Request`]s. Passwords are never printed.

use std::cell::RefCell;
use std::rc::Rc;

use slint::{Model, ModelRc, VecModel};
use theo_sim::backend as fake;
use theo_wifi::{Request, Row, Shade, Shown, Ssid, View};

use crate::bind::sync;
use crate::{Pod, WifiNetwork, WifiState};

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

/// A row's id for `sync`, shared with the firmware.
fn network_key(row: &WifiNetwork) -> i32 {
    theo_wifi::row_key(&row.ssid)
}

/// Writes the switch and the session's view into the `Pod` Wi-Fi members ([`Shown`]).
///
/// The networks model installed by the first push is updated in place
/// afterwards, so a bound list keeps its scroll position.
pub fn push(on: bool, view: &View, pod: &Pod<'_>) {
    let shown = Shown::of(view);
    pod.set_wifi_on(on);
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
        Some(model) => sync(model, rows, network_key),
        None => pod.set_wifi_networks(ModelRc::from(Rc::new(VecModel::from(rows)))),
    }
}

/// Registers the `Pod` Wi-Fi callbacks; the next tick pushes the result.
pub fn connect(backend: &Rc<RefCell<fake::Backend>>, pod: &Pod<'_>) {
    let request = move |backend: &Rc<RefCell<fake::Backend>>, request: Option<Request>| {
        if let Some(request) = request {
            backend.borrow_mut().wifi_request(request);
        }
    };
    let b = backend.clone();
    pod.on_wifi_scan(move || request(&b, Some(Request::Scan)));
    let b = backend.clone();
    pod.on_wifi_connect(move |ssid, password| {
        request(&b, theo_wifi::connect_request(&ssid, &password))
    });
    let b = backend.clone();
    pod.on_wifi_forget(move |ssid| request(&b, Ssid::new(&ssid).ok().map(Request::Forget)));
    let b = backend.clone();
    pod.on_wifi_cancel(move || request(&b, Some(Request::Cancel)));
    let b = backend.clone();
    pod.on_wifi_power(move |on| request(&b, Some(Request::Power(on))));
}

/// Fills a gallery's `Pod` Wi-Fi members: a password just refused.
///
/// Offline in a new place, so the refused network is the first row, on
/// screen below the gallery's own header.
pub fn gallery_sample(pod: &Pod<'_>) {
    let row = |ssid: &str, secured, bars| WifiNetwork {
        ssid: ssid.into(),
        secured,
        known: false,
        rejected: false,
        bars,
    };
    pod.set_wifi_state(WifiState::Offline);
    pod.set_wifi_failed_ssid("Livebox-12AB".into());
    pod.set_wifi_failure(WifiState::WrongPassword);
    pod.set_wifi_networks(ModelRc::from(Rc::new(VecModel::from(vec![
        row("Livebox-12AB", true, 3),
        row("Café", false, 1),
    ]))));
}

#[cfg(test)]
#[path = "bind_wifi_tests.rs"]
mod bind_wifi_tests;
