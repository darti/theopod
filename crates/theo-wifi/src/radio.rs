//! Pure mappings from the radio driver's reports to the session's terms.
//!
//! The firmware converts esp-radio's types into these plain ones, so the
//! rules stay host-tested.

use core::cmp::Reverse;

use crate::credentials::Ssid;
use crate::known::{Security, Seen};
use crate::session::{Failure, MAX_SEEN};

/// The authentication mode a scan reports, mirroring esp-radio's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthTag {
    /// No authentication.
    Open,
    /// WEP.
    Wep,
    /// WPA alone.
    Wpa,
    /// WPA2 personal.
    Wpa2,
    /// WPA and WPA2 personal.
    WpaWpa2,
    /// WPA2 and WPA3 personal (transition mode).
    Wpa2Wpa3,
    /// WPA3 personal.
    Wpa3,
    /// WAPI personal.
    Wapi,
    /// Any enterprise (802.1X) mode.
    Enterprise,
    /// Not reported, or a mode the pod does not know (OWE, DPP).
    Unknown,
}

/// The security the session joins a network advertising `auth` with.
pub fn security(auth: AuthTag) -> Security {
    match auth {
        AuthTag::Open => Security::Open,
        AuthTag::Wpa2 | AuthTag::WpaWpa2 => Security::Wpa2,
        AuthTag::Wpa2Wpa3 => Security::Wpa2Wpa3,
        AuthTag::Wpa3 => Security::Wpa3,
        AuthTag::Wpa | AuthTag::Wep | AuthTag::Wapi | AuthTag::Enterprise | AuthTag::Unknown => {
            Security::Unsupported
        }
    }
}

/// Disconnect reasons read as a refused passphrase (provisional).
///
/// Codes as esp-radio 1.0.0-beta.1 names them (`DisconnectReason::from_raw`
/// in `src/wifi/mod.rs`): 15 `FourWayHandshakeTimeout`, 202
/// `AuthenticationFailed`, 204 `HandshakeTimeout`. esp-radio names no
/// SAE/WPA3 reason of its own; the blob reports a refused SAE exchange as
/// 202. Not yet confirmed on hardware: 15 and 204 can also mean a weak
/// signal.
const WRONG_PASSWORD_REASONS: [u16; 3] = [15, 202, 204];

/// Why an attempt the driver ended with `reason` failed.
pub fn disconnect_failure(reason: u16) -> Failure {
    if WRONG_PASSWORD_REASONS.contains(&reason) {
        Failure::WrongPassword
    } else {
        Failure::Unreachable
    }
}

/// One access point as the driver reports it.
#[derive(Clone, Copy, Debug)]
pub struct RawAp<'a> {
    /// Name bytes; empty when hidden, possibly not UTF-8.
    pub ssid: &'a [u8],
    /// Signal strength in dBm.
    pub rssi: i8,
    /// Advertised authentication.
    pub auth: AuthTag,
}

/// The usable access points of a scan, the [`MAX_SEEN`] strongest first.
///
/// Hidden (empty) and non-UTF-8 names are dropped.
pub fn scan_results<'a>(raw: impl IntoIterator<Item = RawAp<'a>>) -> heapless::Vec<Seen, MAX_SEEN> {
    let mut seen = heapless::Vec::<Seen, MAX_SEEN>::new();
    for ap in raw {
        let Ok(ssid) = Ssid::from_bytes(ap.ssid) else {
            continue;
        };
        let entry = Seen {
            ssid,
            rssi: ap.rssi,
            security: security(ap.auth),
        };
        if let Err(entry) = seen.push(entry) {
            // Full: the new one replaces the weakest when stronger.
            let weakest = seen
                .iter_mut()
                .min_by_key(|s| s.rssi)
                .filter(|weakest| weakest.rssi < entry.rssi);
            if let Some(weakest) = weakest {
                *weakest = entry;
            }
        }
    }
    seen.sort_unstable_by_key(|s| Reverse(s.rssi));
    seen
}

#[cfg(test)]
#[path = "radio_tests.rs"]
mod radio_tests;
