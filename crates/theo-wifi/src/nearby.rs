//! The nearby-networks list shown by the Settings screen.

use crate::credentials::Ssid;
use crate::known::{KnownNetworks, MAX_KNOWN, Security, Seen};

/// Most rows of the nearby list.
pub const MAX_NEARBY: usize = 12;

/// One row of the nearby list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    /// Network name.
    pub ssid: Ssid,
    /// Advertised security.
    pub security: Security,
    /// Whether the network is already known.
    pub known: bool,
    /// Signal bars, 1..=3.
    pub bars: u8,
}

/// A stored network the last scan did not find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    /// Network name.
    pub ssid: Ssid,
    /// Stored security.
    pub security: Security,
}

/// Signal bars: RSSI >= -60 dBm is 3, >= -70 is 2, else 1.
pub fn bars(rssi: i8) -> u8 {
    match rssi {
        -60..=i8::MAX => 3,
        -70..=-61 => 2,
        _ => 1,
    }
}

/// Builds the nearby list from a scan.
///
/// Drops unsupported networks and `current`, keeps the strongest of duplicate
/// SSIDs, lists known networks first then by falling RSSI, capped at
/// [`MAX_NEARBY`].
pub fn nearby(
    seen: &[Seen],
    known: &KnownNetworks,
    current: Option<&Ssid>,
) -> heapless::Vec<Nearby, MAX_NEARBY> {
    // (row, rssi), best first.
    let mut rows: heapless::Vec<(Nearby, i8), MAX_NEARBY> = heapless::Vec::new();
    for (i, ap) in seen.iter().enumerate() {
        if ap.security == Security::Unsupported || current == Some(&ap.ssid) {
            continue;
        }
        // Keep one access point per SSID: the strongest, the first on a tie.
        let beaten = seen.iter().enumerate().any(|(j, other)| {
            other.ssid == ap.ssid
                && other.security != Security::Unsupported
                && (other.rssi > ap.rssi || (other.rssi == ap.rssi && j < i))
        });
        if beaten {
            continue;
        }
        let is_known = known.find(&ap.ssid).is_some();
        let pos = rows
            .iter()
            .position(|(row, rssi)| (is_known, ap.rssi) > (row.known, *rssi))
            .unwrap_or(rows.len());
        if rows.is_full() {
            if pos == rows.len() {
                continue;
            }
            rows.pop();
        }
        let row = Nearby {
            ssid: ap.ssid.clone(),
            security: ap.security,
            known: is_known,
            bars: bars(ap.rssi),
        };
        // Cannot fail: room was made above.
        let _ = rows.insert(pos, (row, ap.rssi));
    }
    rows.into_iter().map(|(row, _)| row).collect()
}

/// The stored networks absent from `seen`, most recent first.
///
/// `skip` lists the joined and tried networks, which are shown elsewhere.
/// An unsupported access point is not listed by [`nearby`], so it does not
/// count as seen: the network stays forgettable.
pub fn away(
    seen: &[Seen],
    known: &KnownNetworks,
    skip: &[&Ssid],
) -> heapless::Vec<Away, MAX_KNOWN> {
    known
        .iter()
        .rev()
        .filter(|k| {
            !skip.contains(&&k.ssid)
                && !seen
                    .iter()
                    .any(|ap| ap.ssid == k.ssid && ap.security != Security::Unsupported)
        })
        .map(|k| Away {
            ssid: k.ssid.clone(),
            security: k.security,
        })
        .collect()
}

#[cfg(test)]
#[path = "nearby_tests.rs"]
mod nearby_tests;
