//! Paramètres › Wi-Fi (t-342): the screen over the fake radio of the
//! simulator, its requests recorded. The fake air holds Maison-Box (stored),
//! Mamie (never answers), Livebox-12AB and Café (open); every secured
//! network's password is `theo1234`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use theo_sim::backend_wifi::{CONNECT_SECONDS, PASSWORD};
use theo_sim::{FakeWifi, Scenario};
use theo_wifi::{Request, Ssid};

use super::*;
use crate::{TextEdit, WifiCopy, WifiScreen, WifiState, bind_keyboard, bind_wifi};

/// A wrong but valid password.
const WRONG: &str = "theo4321";

/// The UI over a fake radio; its Wi-Fi callbacks are recorded, then sent
/// to the radio as the simulator does.
pub(super) struct Air {
    pub(super) ui: Ui,
    wifi: Rc<RefCell<FakeWifi>>,
}

impl Air {
    /// Booted in `scenario` for a while: in `Normal`, on Maison-Box.
    pub(super) fn new(scenario: Scenario) -> Self {
        Self::sized(scenario, PORTRAIT)
    }

    /// As `new`, on a `size` screen.
    pub(super) fn sized(scenario: Scenario, size: PhysicalSize) -> Self {
        let ui = Ui::with(vec![], &[], &[SHOW], size);
        let wifi = Rc::new(RefCell::new(FakeWifi::new(scenario)));
        bind_keyboard::connect_edit(&ui.window.global::<TextEdit>());
        let pod = ui.window.global::<Pod>();
        bind_keyboard::connect_keys(&pod, &ui.window);
        let (log, w) = (ui.calls.clone(), wifi.clone());
        pod.on_wifi_scan(move || {
            log.borrow_mut().push("wifi-scan".to_owned());
            w.borrow_mut().request(Request::Scan);
        });
        let (log, w) = (ui.calls.clone(), wifi.clone());
        pod.on_wifi_connect(move |ssid, password| {
            log.borrow_mut()
                .push(format!("wifi-connect {ssid} {password}"));
            if let Some(request) = theo_wifi::connect_request(&ssid, &password) {
                w.borrow_mut().request(request);
            }
        });
        let (log, w) = (ui.calls.clone(), wifi.clone());
        pod.on_wifi_forget(move |ssid| {
            log.borrow_mut().push(format!("wifi-forget {ssid}"));
            if let Ok(ssid) = Ssid::new(&ssid) {
                w.borrow_mut().request(Request::Forget(ssid));
            }
        });
        let (log, w) = (ui.calls.clone(), wifi.clone());
        pod.on_wifi_cancel(move || {
            log.borrow_mut().push("wifi-cancel".to_owned());
            w.borrow_mut().request(Request::Cancel);
        });
        let (log, w) = (ui.calls.clone(), wifi.clone());
        pod.on_wifi_power(move |on| {
            log.borrow_mut().push(format!("wifi-power {on}"));
            w.borrow_mut().request(Request::Power(on));
        });
        let air = Self { ui, wifi };
        air.run(10);
        air
    }

    /// `seconds` of fake time, then the view pushed into the UI.
    pub(super) fn run(&self, seconds: u64) {
        self.wifi.borrow_mut().advance(Duration::from_secs(seconds));
        self.sync();
    }

    /// Pushes the radio's view, as the simulator's tick does.
    pub(super) fn sync(&self) {
        let (on, view) = (self.wifi.borrow().on(), self.wifi.borrow().view());
        bind_wifi::push(on, &view, &self.ui.window.global::<Pod>());
        mock_elapsed_time(Duration::ZERO);
    }

    /// Paramètres › Wi-Fi, from the Accueil (t-428).
    pub(super) fn open(&self) {
        self.ui.open_settings();
        self.ui.tap_id("Settings::wifi", 0);
        self.sync();
    }

    /// The index of `ssid` in the nearby rows.
    fn row(&self, ssid: &str) -> usize {
        let rows = self.ui.window.global::<Pod>().get_wifi_networks();
        (0..rows.row_count())
            .find(|&i| rows.row_data(i).is_some_and(|row| row.ssid == ssid))
            .unwrap_or_else(|| panic!("no row {ssid}"))
    }

    /// A tap on the row of `ssid`.
    pub(super) fn tap_row(&self, ssid: &str) {
        self.ui.tap_id("Wifi::row", self.row(ssid));
        self.sync();
    }

    /// Types `text` (lowercase letters and digits) on the keyboard: a
    /// group, then its key, a pause past the debounce after each tap, so
    /// the key events of the bridge reach the field (t-390).
    pub(super) fn type_text(&self, text: &str) {
        const GROUPS: [&str; 4] = ["abcdefghi", "jklmnopqr", "stuvwxyz", "1234567890"];
        let tap = |id: &str, nth: usize| {
            self.ui.tap_id(id, nth);
            for _ in 0..3 {
                mock_elapsed_time(Duration::from_millis(10));
            }
        };
        for c in text.chars() {
            let (group, nth) = GROUPS
                .iter()
                .enumerate()
                .find_map(|(g, keys)| keys.chars().position(|k| k == c).map(|n| (g, n)))
                .unwrap_or_else(|| panic!("no key for {c:?}"));
            tap("Keyboard::cell", group);
            if group == 3 && nth == 9 {
                tap("Keyboard::second", 0);
            } else {
                tap("Keyboard::cell", nth);
            }
        }
    }

    /// Taps OK on the keyboard.
    pub(super) fn ok(&self) {
        self.ui.tap_id("Keyboard::ok", 0);
        self.sync();
    }

    /// Whether the password keyboard is shown.
    fn keyboard(&self) -> bool {
        ElementHandle::find_by_element_id(&self.ui.window, "Keyboard::ok").count() == 1
    }

    fn screen(&self) -> WifiScreen<'_> {
        self.ui.window.global::<WifiScreen>()
    }

    /// Joins `ssid` (open, or stored) outside the screen.
    pub(super) fn join(&self, ssid: &str) {
        if let Some(request) = theo_wifi::connect_request(ssid, "") {
            self.wifi.borrow_mut().request(request);
        }
        self.run(CONNECT_SECONDS + 1);
    }
}

pub(super) fn calls(list: &[&str]) -> Vec<String> {
    list.iter().map(|&c| c.to_owned()).collect()
}

#[test]
fn wifi_settings_row_opens_wifi_screen_and_scans() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.ui.boot(); // No focus: nothing.
    air.ui.pwr(); // Paramètres.
    air.ui.pwr(); // The Accueil (t-428).
    air.ui.boot(); // Podcasts.
    air.ui.boot();

    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "select-show 1"]));
}

#[test]
fn wifi_tap_unknown_secured_opens_keyboard_with_ssid_title() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");

    assert_that!(air.keyboard()).is_true();
    assert_that!(air.screen().get_network()).is_equal_to(SharedString::from("Livebox-12AB"));
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan"]));
}

#[test]
fn wifi_tap_known_connects_without_keyboard() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();
    air.tap_row("Maison-Box");

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-connect Maison-Box "]));
}

#[test]
fn wifi_short_password_ok_does_not_connect() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("theo");
    air.ok();
    air.ui.boot();

    assert_that!(air.keyboard()).is_true();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::from("theo"));
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan"]));
}

#[test]
fn wifi_right_password_ok_connects_and_closes_keyboard() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    air.ui.boot();
    air.run(CONNECT_SECONDS + 1);

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
    assert_that!(air.ui.window.global::<Pod>().get_wifi_current())
        .is_equal_to(SharedString::from("Livebox-12AB"));
    assert_that!(air.ui.calls())
        .is_equal_to(calls(&["wifi-scan", "wifi-connect Livebox-12AB theo1234"]));
}

#[test]
fn wifi_wrong_password_reopens_keyboard_with_text_kept() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    let closed = !air.keyboard();
    air.run(CONNECT_SECONDS + 1);

    assert_that!(closed).is_true();
    assert_that!(air.keyboard()).is_true();
    assert_that!(air.screen().get_network()).is_equal_to(SharedString::from("Livebox-12AB"));
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::from(WRONG));
}

#[test]
fn wifi_wrong_password_copy_stays_after_fallback_connects() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(30); // Refused, then back on Maison-Box.
    air.ui.pwr(); // The keyboard back to the list.
    mock_elapsed_time(Duration::ZERO);

    let pod = air.ui.window.global::<Pod>();
    let row = air.ui.element("Wifi::row", air.row("Livebox-12AB"));
    let failures: Vec<_> = ElementHandle::find_by_element_id(&air.ui.window, "Wifi::failure")
        .map(|f| f.absolute_position().y)
        .collect();
    let (top, height) = (row.absolute_position().y, row.size().height);
    assert_that!(pod.get_wifi_current()).is_equal_to(SharedString::from("Maison-Box"));
    assert_that!(failures.len()).is_equal_to(1);
    assert_that!(failures[0]).is_greater_than_or_equal_to(top);
    assert_that!(failures[0]).is_less_than(top + height);
    assert_that!(
        air.ui
            .window
            .global::<WifiCopy>()
            .invoke_failure(pod.get_wifi_failure())
    )
    .is_equal_to(SharedString::from("Mot de passe incorrect"));
}

#[test]
fn wifi_pwr_while_connecting_cancels() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    air.ok();
    air.ui.pwr(); // Connexion…: cancels, stays.
    air.ui.boot(); // Still the list: nothing.

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-connect Livebox-12AB theo1234",
        "wifi-cancel",
    ]));
}

#[test]
fn wifi_header_back_while_connecting_cancels() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    air.ok();
    air.ui.tap_id("Wifi::header", 0); // Connexion…: cancels, stays.
    air.ui.boot();

    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-connect Livebox-12AB theo1234",
        "wifi-cancel",
    ]));
}

#[test]
fn wifi_leaving_screen_drops_password() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(30); // Refused (the keyboard back with the text), then home.
    air.ui.pwr(); // The list.
    air.ui.pwr(); // Paramètres.
    let left = air.screen().get_password();
    air.ui.tap_id("Settings::wifi", 0);
    air.run(30);

    assert_that!(left).is_equal_to(SharedString::new());
    assert_that!(air.keyboard()).is_false();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
}

#[test]
fn wifi_forget_known_row_calls_forget() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();
    air.ui.tap_id("Wifi::forget", 0);

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-forget Maison-Box"]));
}

#[test]
fn wifi_forget_current_calls_forget() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.ui.tap_id("Wifi::forget-current", 0);

    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-forget Maison-Box"]));
}

#[test]
fn wifi_forget_targets_are_at_least_48_px() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();

    for id in ["Wifi::forget", "Wifi::forget-current"] {
        let size = air.ui.element(id, 0).size();
        assert_that!(size.width).is_greater_than_or_equal_to(48.0);
        assert_that!(size.height).is_greater_than_or_equal_to(48.0);
    }
}

#[test]
fn wifi_no_networks_shows_aucun_reseau_trouve() {
    let air = Air::new(Scenario::NoWifi);
    air.open();
    air.run(5);

    let empty = ElementHandle::find_by_element_id(&air.ui.window, "Wifi::no-networks").count();
    assert_that!(empty).is_equal_to(1);
    assert_that!(air.ui.window.global::<WifiCopy>().invoke_nearby(false, 0))
        .is_equal_to(SharedString::from("Aucun réseau trouvé"));
}

#[test]
fn wifi_networks_in_range_hide_aucun_reseau_trouve() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.run(5);

    let empty = ElementHandle::find_by_element_id(&air.ui.window, "Wifi::no-networks").count();
    assert_that!(empty).is_equal_to(0);
}

#[test]
fn wifi_copy_reads_every_state() {
    let air = Air::new(Scenario::Normal);
    let copy = air.ui.window.global::<WifiCopy>();
    let state = |state, current: &str| copy.invoke_state(state, current.into()).to_string();

    assert_that!(state(WifiState::Connecting, "")).is_equal_to("Connexion…".to_owned());
    assert_that!(state(WifiState::Connected, "Maison-Box")).is_equal_to("Connecté".to_owned());
    assert_that!(state(WifiState::Offline, "")).is_equal_to("Hors ligne".to_owned());
    assert_that!(state(WifiState::WrongPassword, "")).is_equal_to("Hors ligne".to_owned());
    assert_that!(copy.invoke_failure(WifiState::Unreachable).to_string())
        .is_equal_to("Réseau injoignable".to_owned());
    assert_that!(copy.invoke_failure(WifiState::Offline).to_string()).is_equal_to(String::new());
    assert_that!(copy.invoke_nearby(true, 0).to_string()).is_equal_to("Recherche…".to_owned());
    assert_that!(copy.invoke_nearby(false, 3).to_string()).is_equal_to(String::new());
}

#[test]
fn wifi_rows_fit_in_landscape() {
    let air = Air::new(Scenario::Normal);
    air.ui.window.window().set_size(LANDSCAPE);
    air.open();

    let row = air.ui.element("Wifi::row", 0);
    let right = row.absolute_position().x + row.size().width;
    assert_that!(row.size().height).is_equal_to(80.0);
    assert_that!(right).is_less_than_or_equal_to(f32::from(448_u16));
}

/// The gallery's two Wi-Fi pages: the list with a refused password, then
/// the keyboard for that network.
#[test]
fn gallery_wifi_pages_show_list_then_keyboard() {
    install_backend();
    let gallery = crate::GalleryWindow::new().expect("create the gallery");
    gallery.window().set_size(PORTRAIT);
    bind_keyboard::connect_keys(&gallery.global::<Pod>(), &gallery);
    bind_wifi::gallery_sample(&gallery.global::<Pod>());
    gallery.show().expect("show the gallery");
    let count = |id: &str| ElementHandle::find_by_element_id(&gallery, id).count();
    gallery.set_page(gallery.get_wifi_page() - 1);

    gallery.invoke_next_page();
    mock_elapsed_time(Duration::ZERO);
    assert_that!(count("Wifi::failure")).is_equal_to(1);
    assert_that!(count("Keyboard::ok")).is_equal_to(0);

    gallery.invoke_next_page();
    mock_elapsed_time(Duration::ZERO);
    let screen = gallery.global::<WifiScreen>();
    assert_that!(screen.get_asking()).is_true();
    assert_that!(screen.get_network().to_string()).is_equal_to("Livebox-12AB".to_string());
    assert_that!(count("Keyboard::ok")).is_equal_to(1);

    gallery.invoke_next_page();
    assert_that!(gallery.get_page()).is_equal_to(0);
}

/// Replaces the nearby rows, as a scan pushed by the backend would.
fn scanned(air: &Air, rows: Vec<crate::WifiNetwork>) {
    let pod = air.ui.window.global::<Pod>();
    pod.set_wifi_networks(slint::ModelRc::from(Rc::new(slint::VecModel::from(rows))));
    mock_elapsed_time(Duration::ZERO);
}

fn network(ssid: &str, secured: bool, known: bool, rejected: bool) -> crate::WifiNetwork {
    crate::WifiNetwork {
        ssid: ssid.into(),
        secured,
        known,
        rejected,
        bars: 3,
    }
}

fn count(air: &Air, id: &str) -> usize {
    ElementHandle::find_by_element_id(&air.ui.window, id).count()
}

#[test]
fn wifi_wrong_password_keyboard_shows_failure_copy() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    let before = count(&air, "Wifi::keyboard-failure");
    air.type_text(WRONG);
    air.ok();
    air.run(CONNECT_SECONDS + 1);

    let pod = air.ui.window.global::<Pod>();
    assert_that!(before).is_equal_to(0);
    assert_that!(air.keyboard()).is_true();
    assert_that!(count(&air, "Wifi::keyboard-failure")).is_equal_to(1);
    assert_that!(pod.get_wifi_failed_ssid()).is_equal_to(SharedString::from("Livebox-12AB"));
    assert_that!(pod.get_wifi_failure()).is_equal_to(WifiState::WrongPassword);
}

#[test]
fn wifi_unreachable_network_gone_from_scan_still_shows_copy() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Mamie");
    air.type_text(PASSWORD);
    air.ok();
    air.run(60); // Times out, then back on Maison-Box.
    scanned(&air, vec![network("Maison-Box", true, true, false)]);

    let pod = air.ui.window.global::<Pod>();
    assert_that!(pod.get_wifi_current()).is_equal_to(SharedString::from("Maison-Box"));
    assert_that!(pod.get_wifi_failed_ssid()).is_equal_to(SharedString::from("Mamie"));
    assert_that!(pod.get_wifi_failure()).is_equal_to(WifiState::Unreachable);
    assert_that!(count(&air, "Wifi::failure")).is_equal_to(0);
    assert_that!(count(&air, "Wifi::card-failure")).is_equal_to(1);
}

#[test]
fn wifi_card_failure_hidden_while_connecting() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(30); // Refused, then back on Maison-Box.
    air.ui.pwr(); // The keyboard back to the list.
    mock_elapsed_time(Duration::ZERO);
    let after = count(&air, "Wifi::card-failure");
    scanned(&air, vec![network("Café", false, false, false)]);
    air.ui.tap_id("Wifi::row", 0);
    air.run(1);

    let pod = air.ui.window.global::<Pod>();
    assert_that!(after).is_equal_to(1);
    assert_that!(pod.get_wifi_state()).is_equal_to(WifiState::Connecting);
    assert_that!(count(&air, "Wifi::card-failure")).is_equal_to(0);
}

#[test]
fn wifi_tap_known_rejected_opens_keyboard() {
    let air = Air::new(Scenario::Normal);
    air.open();
    scanned(&air, vec![network("Maison-Box", true, true, true)]);
    air.ui.tap_id("Wifi::row", 0);
    mock_elapsed_time(Duration::ZERO);

    assert_that!(air.keyboard()).is_true();
    assert_that!(air.screen().get_network()).is_equal_to(SharedString::from("Maison-Box"));
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan"]));
}

#[test]
fn wifi_tap_open_connects_without_keyboard() {
    let air = Air::new(Scenario::Normal);
    air.open();
    scanned(&air, vec![network("Café", false, false, false)]);
    air.ui.tap_id("Wifi::row", 0);
    mock_elapsed_time(Duration::ZERO);

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-connect Café "]));
}

/// The text sent from the keyboard goes with the cancelled attempt: no
/// keyboard comes back, and leaving then returning starts empty.
#[test]
fn wifi_leaving_list_after_sending_drops_text() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.ui.pwr(); // Connexion…: cancels, stays on the list.
    air.sync();
    air.ui.pwr(); // Paramètres.
    air.run(30);
    let reopened = air.keyboard();
    air.ui.tap_id("Settings::wifi", 0);
    air.run(5);
    air.tap_row("Livebox-12AB");

    assert_that!(reopened).is_false();
    assert_that!(air.keyboard()).is_true();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
}

/// A tap on the row of `ssid`, the view not pushed yet: the firmware's
/// `Connect` still waits in its queue.
fn tap_row_queued(air: &Air, ssid: &str) {
    air.ui.tap_id("Wifi::row", air.row(ssid));
    mock_elapsed_time(Duration::ZERO);
}

#[test]
fn wifi_row_connect_queued_shows_connexion_at_once() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();
    let joined = count(&air, "Wifi::forget-current");
    tap_row_queued(&air, "Maison-Box");

    // « Oublier » on the current card is the joined state's: gone.
    assert_that!(joined).is_equal_to(1);
    assert_that!(count(&air, "Wifi::forget-current")).is_equal_to(0);
    assert_that!(air.ui.window.global::<Pod>().get_wifi_state()).is_equal_to(WifiState::Connected);
}

// Regression (t-342): a row's `Connect` still queued did not count as
// « Connexion… »: PWR left the screen and the attempt went on.
#[test]
fn wifi_pwr_with_row_connect_queued_cancels_and_stays() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();
    tap_row_queued(&air, "Maison-Box");
    air.ui.pwr(); // Connexion…: cancels, stays.
    air.ui.pwr(); // Paramètres.
    air.ui.pwr(); // The Accueil (t-428).
    air.ui.boot(); // Podcasts.
    air.ui.boot();

    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-connect Maison-Box ",
        "wifi-cancel",
        "select-show 1",
    ]));
}

#[test]
fn wifi_leaving_after_success_does_not_cancel() {
    let air = Air::new(Scenario::Normal);
    air.join("Café");
    air.open();
    air.tap_row("Maison-Box");
    air.run(CONNECT_SECONDS + 1);
    let joined = air.ui.window.global::<Pod>().get_wifi_current();
    air.ui.pwr(); // Paramètres.
    air.ui.pwr(); // The Accueil (t-428).
    air.ui.boot(); // Podcasts.
    air.ui.boot();

    assert_that!(joined).is_equal_to(SharedString::from("Maison-Box"));
    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-connect Maison-Box ",
        "select-show 1",
    ]));
}

fn bottom_edge_tap_accepts(size: PhysicalSize) {
    let air = Air::sized(Scenario::Normal, size);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    let (x, _) = air.ui.centre("Keyboard::ok", 0);
    air.ui.tap(x, size.height as f32 - 1.0);
    air.sync();
    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        &format!("wifi-connect Livebox-12AB {PASSWORD}"),
    ]));
}

// Regression (t-380): the keyboard's bottom row missed taps on the board.
#[test]
fn wifi_keyboard_bottom_edge_tap_accepts_portrait() {
    bottom_edge_tap_accepts(PORTRAIT);
}

// Regression (t-380): the keyboard's bottom row missed taps on the board.
#[test]
fn wifi_keyboard_bottom_edge_tap_accepts_landscape() {
    bottom_edge_tap_accepts(LANDSCAPE);
}

/// In landscape the failure line would leave 41 px keys: it stays on the
/// network's row only (t-380).
// Regression (t-380): in landscape a refused password brought the keyboard
// back with no message (the network's row is hidden under the keyboard).
#[test]
fn wifi_landscape_refused_password_says_so_in_the_header() {
    let air = Air::sized(Scenario::Normal, LANDSCAPE);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(CONNECT_SECONDS + 1);

    let pod = air.ui.window.global::<Pod>();
    assert_that!(pod.get_wifi_failed_ssid()).is_equal_to(SharedString::from("Livebox-12AB"));
    assert_that!(air.keyboard()).is_true();
    assert_that!(count(&air, "Wifi::keyboard-failure")).is_equal_to(1);
    let header = air.ui.element("Wifi::header", 0);
    let line = air.ui.element("Wifi::keyboard-failure", 0);
    let (hy, hh) = (header.absolute_position().y, header.size().height);
    let (ly, lh) = (line.absolute_position().y, line.size().height);
    assert_that!(ly).is_greater_than_or_equal_to(hy);
    assert_that!(ly + lh).is_less_than_or_equal_to(hy + hh);
    assert_that!(line.size().width).is_greater_than(0.0);
    assert_that!(air.ui.element("Keyboard::cell", 0).size().height)
        .is_greater_than_or_equal_to(48.0);
}

#[test]
fn wifi_password_crosses_groups_and_digits() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("az09n");
    air.type_text("b");
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::from("az09nb"));
}

/// The stored network the fake air does not have (t-389).
const AWAY: &str = "Bureau";
/// Tall enough for the away row, last of four: a row under the window's
/// edge is not an element of the tree.
const TALL: PhysicalSize = PhysicalSize::new(368, 640);

#[test]
fn wifi_away_row_is_out_of_range_and_can_be_forgotten() {
    let air = Air::sized(Scenario::Normal, TALL);
    air.open();

    let rows = air.ui.window.global::<Pod>().get_wifi_networks();
    let row = rows.row_data(air.row(AWAY)).expect("the away row");
    assert_that!(row.bars).is_equal_to(0);
    assert_that!(row.known).is_true();
    assert_that!(count(&air, "Wifi::out-of-range")).is_equal_to(1);
    let line = air.ui.element("Wifi::out-of-range", 0);
    let away = air.ui.element("Wifi::row", air.row(AWAY));
    let (top, bottom) = (
        away.absolute_position().y,
        away.absolute_position().y + away.size().height,
    );
    assert_that!(line.absolute_position().y).is_greater_than_or_equal_to(top);
    assert_that!(line.absolute_position().y + line.size().height).is_less_than_or_equal_to(bottom);
    assert_that!(count(&air, "Wifi::signal")).is_equal_to(rows.row_count() - 1);
    assert_that!(count(&air, "Wifi::forget")).is_equal_to(1);
    assert_that!(air.ui.element("Wifi::forget", 0).size().height).is_greater_than_or_equal_to(48.0);
}

// Regression (t-414): a stored network a scan missed became an away row
// that ignored taps, so after « Réseau injoignable » it could not be retried;
// a tap now asks to join it (the session scans first).
#[test]
fn wifi_tap_away_row_retries_without_keyboard() {
    let air = Air::sized(Scenario::Normal, TALL);
    air.open();
    air.tap_row(AWAY);

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-connect Bureau "]));
}

#[test]
fn wifi_forget_away_row_removes_it() {
    let air = Air::sized(Scenario::Normal, TALL);
    air.open();
    air.ui.tap_id("Wifi::forget", 0);
    air.sync();

    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-forget Bureau"]));
    let rows = air.ui.window.global::<Pod>().get_wifi_networks();
    let left: Vec<String> = (0..rows.row_count())
        .filter_map(|i| rows.row_data(i))
        .map(|row| row.ssid.to_string())
        .collect();
    assert_that!(left.contains(&AWAY.to_owned())).is_false();
    assert_that!(count(&air, "Wifi::forget")).is_equal_to(0);
}

// Regression (t-389): « Aucun réseau trouvé » was keyed on the model being
// empty, so stored networks out of range hid it; it shows above them.
#[test]
fn wifi_away_rows_do_not_hide_aucun_reseau_trouve_and_come_below_it() {
    let air = Air::new(Scenario::NoWifi);
    air.open();
    air.run(5);

    assert_that!(count(&air, "Wifi::no-networks")).is_equal_to(1);
    let notice = air.ui.element("Wifi::no-networks", 0);
    let first = air.ui.element("Wifi::row", 0);
    assert_that!(first.absolute_position().y)
        .is_greater_than_or_equal_to(notice.absolute_position().y + notice.size().height);
}

// Regression (t-390): BOOT with the field focused reaches the keyboard's
// `accepted` once, not twice through the root scope.
#[test]
fn wifi_boot_on_the_keyboard_accepts_once() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    air.ui.boot();
    air.sync();

    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        &format!("wifi-connect Livebox-12AB {PASSWORD}"),
    ]));
}

// PWR on the field: the keyboard's own scope turns Escape into `cancelled`
// (the root scope is a sibling), which closes it and drops the text.
#[test]
fn wifi_pwr_on_the_keyboard_closes_it() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("theo");
    air.ui.pwr();

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
}

// Regression (t-390): a refused password comes back with the cursor at the
// end, so the next key appends.
#[test]
fn wifi_refused_password_reopens_with_the_cursor_at_the_end() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(WRONG);
    air.ok();
    air.run(CONNECT_SECONDS + 1);
    air.type_text("a");

    assert_that!(air.screen().get_password()).is_equal_to(SharedString::from(format!("{WRONG}a")));
}

// Regression (t-390): a ringing alarm takes BOOT and PWR back from an open
// keyboard: it closes, the text is dropped, and BOOT reaches the alarm.
#[test]
fn wifi_alarm_ringing_closes_the_keyboard_and_returns_the_buttons() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("theo");
    air.ui
        .window
        .global::<Pod>()
        .set_alarm_ring(AlarmRing::Ringing);
    mock_elapsed_time(Duration::from_millis(100));

    assert_that!(air.keyboard()).is_false();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
}

/// The status bar's house (t-428) leaves Wi-Fi from any state: the attempt is
/// cancelled, the keyboard and the typed text are gone on the way back.
#[test]
fn wifi_house_while_connecting_cancels_and_leaves_clean() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text(PASSWORD);
    air.ok(); // Connexion…
    air.ui.tap_id("StatusBar::home-tap", 0);

    assert_that!(air.ui.home_shown()).is_true();
    assert_that!(air.ui.calls()).is_equal_to(calls(&[
        "wifi-scan",
        "wifi-connect Livebox-12AB theo1234",
        "wifi-cancel",
    ]));
    air.open();
    assert_that!(air.keyboard()).is_false();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
}

#[test]
fn wifi_house_with_the_keyboard_open_drops_it() {
    let air = Air::new(Scenario::Normal);
    air.open();
    air.tap_row("Livebox-12AB");
    air.type_text("abc");
    assert_that!(air.keyboard()).is_true();
    air.ui.tap_id("StatusBar::home-tap", 0);

    assert_that!(air.ui.home_shown()).is_true();
    assert_that!(air.screen().get_password()).is_equal_to(SharedString::new());
    air.open();
    assert_that!(air.keyboard()).is_false();
    assert_that!(air.ui.calls()).is_equal_to(calls(&["wifi-scan", "wifi-scan"]));
}
