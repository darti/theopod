//! esp-radio's reports in `theo_wifi::radio` terms, and its station config.
use esp_radio::wifi::{
    AuthenticationMethod, AuthenticationMethodConfig, DisconnectReason,
    ap::AccessPointInfo,
    sta::{ScanMethod, StationConfig},
};
use theo_wifi::{
    Event, Failure, Passphrase, Security, Ssid,
    radio::{self, AuthTag, RawAp},
};

/// Stands for a name esp-radio's `Ssid::as_str` truncated (not UTF-8).
const NOT_UTF8: &[u8] = &[0xFF];

/// One scanned access point; a name `as_str` truncated reads as not UTF-8.
pub(super) fn raw_ap(ap: &AccessPointInfo) -> RawAp<'_> {
    let name = ap.ssid.as_str();
    RawAp {
        ssid: if name.len() == ap.ssid.len() {
            name.as_bytes()
        } else {
            NOT_UTF8
        },
        rssi: ap.signal_strength,
        auth: auth_tag(ap.auth_method),
    }
}

/// The session's view of esp-radio's authentication mode.
fn auth_tag(method: Option<AuthenticationMethod>) -> AuthTag {
    match method {
        Some(AuthenticationMethod::None) => AuthTag::Open,
        Some(AuthenticationMethod::Wep) => AuthTag::Wep,
        Some(AuthenticationMethod::Wpa) => AuthTag::Wpa,
        Some(AuthenticationMethod::Wpa2Personal) => AuthTag::Wpa2,
        Some(AuthenticationMethod::WpaWpa2Personal) => AuthTag::WpaWpa2,
        Some(AuthenticationMethod::Wpa2Wpa3Personal) => AuthTag::Wpa2Wpa3,
        // esp-radio says both extended PSK modes behave as WPA3 personal.
        Some(
            AuthenticationMethod::Wpa3Personal
            | AuthenticationMethod::Wpa3ExtPsk
            | AuthenticationMethod::Wpa3ExtPskMixed,
        ) => AuthTag::Wpa3,
        Some(AuthenticationMethod::WapiPersonal) => AuthTag::Wapi,
        Some(
            AuthenticationMethod::Wpa2Enterprise
            | AuthenticationMethod::Wpa3EntSuiteB192Bit
            | AuthenticationMethod::Wpa3Enterprise
            | AuthenticationMethod::Wpa2Wpa3Enterprise
            | AuthenticationMethod::WpaEnterprise,
        ) => AuthTag::Enterprise,
        // OWE, DPP, not reported, or added later.
        _ => AuthTag::Unknown,
    }
}

/// The driver's code for `reason`, as `theo_wifi::radio` classifies it.
///
/// esp-radio keeps its `from_raw` private; only the codes the
/// classification or the logs distinguish are restored, the rest read as
/// 1 (unspecified). Codes from `DisconnectReason::from_raw`.
fn reason_code(reason: DisconnectReason) -> u16 {
    match reason {
        DisconnectReason::FourWayHandshakeTimeout => 15,
        DisconnectReason::BeaconTimeout => 200,
        DisconnectReason::NoAccessPointFound => 201,
        DisconnectReason::AuthenticationFailed => 202,
        DisconnectReason::AssociationFailed => 203,
        DisconnectReason::HandshakeTimeout => 204,
        DisconnectReason::ConnectionFailed => 205,
        _ => 1,
    }
}

/// The session event for an attempt the driver ended with `reason`.
pub(super) fn failure_event(reason: DisconnectReason) -> Event {
    match radio::disconnect_failure(reason_code(reason)) {
        Failure::WrongPassword => Event::AuthFailed,
        Failure::Unreachable => Event::TimedOut,
    }
}

/// The station config joining `ssid`.
///
/// esp-radio 1.0.0-beta.1 has no WPA3 config: its `Wpa2Personal` sets the
/// minimum accepted mode, and the driver (PMF capable, SAE H2E and
/// hunt-and-peck) also joins WPA2/WPA3 and WPA3 access points with it. A
/// 64-hex passphrase is handed over as is: the driver reads it as a PSK.
///
/// Evil-twin risk, accepted (ADR-0051): a network saved as WPA3
/// is joined at a WPA2 floor, so an access point that copies its name and
/// offers WPA2 with the same passphrase is accepted, without SAE's
/// protection against offline guessing of a captured handshake.
pub(super) fn station(
    ssid: &Ssid,
    passphrase: &Passphrase,
    security: Security,
) -> Option<StationConfig> {
    let authentication = match security {
        Security::Open => AuthenticationMethodConfig::Open,
        Security::Wpa2 | Security::Wpa2Wpa3 | Security::Wpa3 => {
            AuthenticationMethodConfig::Wpa2Personal(passphrase.expose().try_into().ok()?)
        }
        Security::Unsupported => return None,
    };
    Some(
        StationConfig::default()
            .with_ssid(ssid.as_str().try_into().ok()?)
            .with_authentication(authentication)
            // A fast scan joins the first access point of the network found,
            // in channel order: a mesh's weakest one timed out at -82 dBm
            // with -60 dBm in range. All channels let the driver sort by
            // signal (t-496).
            .with_scan_method(ScanMethod::AllChannels),
    )
}
