//! Known networks: the credentials the pod may join, ranked by recency.

use core::fmt;

use crate::credentials::{Passphrase, Ssid};
use crate::wipe;

/// Most known networks kept.
pub const MAX_KNOWN: usize = 5;

/// The security a network advertises or was stored with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// No encryption.
    Open,
    /// WPA2 personal.
    Wpa2,
    /// WPA2 and WPA3 transition mode.
    Wpa2Wpa3,
    /// WPA3 personal.
    Wpa3,
    /// Enterprise, WEP or anything the pod cannot join.
    Unsupported,
}

impl Security {
    /// Strength order: Open 0 < Wpa2 1 < Wpa2Wpa3 2 = Wpa3 2.
    ///
    /// `Unsupported` has no place in the order and reads 0; callers refuse
    /// it before comparing.
    pub fn strength(self) -> u8 {
        match self {
            Self::Open | Self::Unsupported => 0,
            Self::Wpa2 => 1,
            Self::Wpa2Wpa3 | Self::Wpa3 => 2,
        }
    }
}

/// One access point of a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// Network name.
    pub ssid: Ssid,
    /// Signal strength in dBm.
    pub rssi: i8,
    /// Advertised security.
    pub security: Security,
}

/// A stored network. `Debug` hides the passphrase.
#[derive(Clone)]
pub struct KnownNetwork {
    /// Network name.
    pub ssid: Ssid,
    /// Secret, zeroed on drop.
    pub passphrase: Passphrase,
    /// Security it was stored with.
    pub security: Security,
    /// Recency: the highest rank is the most recent.
    pub rank: u32,
}

impl fmt::Debug for KnownNetwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KnownNetwork")
            .field("ssid", &self.ssid)
            .field("passphrase", &"***")
            .field("security", &self.security)
            .field("rank", &self.rank)
            .finish()
    }
}

/// At most [`MAX_KNOWN`] networks, kept sorted by ascending rank.
#[derive(Clone, Debug, Default)]
pub struct KnownNetworks {
    entries: heapless::Vec<KnownNetwork, MAX_KNOWN>,
}

impl KnownNetworks {
    /// An empty list.
    pub const fn new() -> Self {
        Self {
            entries: heapless::Vec::new(),
        }
    }

    /// Rebuilds the list from the store, oldest first, ranks 1..=n.
    ///
    /// Entries beyond [`MAX_KNOWN`] are dropped.
    #[cfg_attr(
        not(any(test, feature = "store")),
        expect(dead_code, reason = "used by the flash store (feature `store`, t-342)")
    )]
    pub(crate) fn from_entries(
        entries: impl IntoIterator<Item = (Ssid, Passphrase, Security)>,
    ) -> Self {
        let mut list = Self::new();
        for (ssid, passphrase, security) in entries {
            let rank = u32::try_from(list.entries.len()).unwrap_or(u32::MAX) + 1;
            let entry = KnownNetwork {
                ssid,
                passphrase,
                security,
                rank,
            };
            if list.entries.push(entry).is_err() {
                break;
            }
        }
        list
    }

    /// Stores `ssid` as the most recent network.
    ///
    /// Replaces an entry of the same name, else evicts the oldest when full.
    pub fn remember(&mut self, ssid: Ssid, passphrase: Passphrase, security: Security) {
        self.forget(&ssid);
        if self.entries.is_full() {
            wipe::remove(&mut self.entries, 0);
        }
        let max = self.entries.last().map_or(0, |e| e.rank);
        let rank = match max.checked_add(1) {
            Some(rank) => rank,
            None => {
                self.renumber();
                self.entries.last().map_or(0, |e| e.rank) + 1
            }
        };
        // Cannot fail: an entry was removed above when full.
        let _ = self.entries.push(KnownNetwork {
            ssid,
            passphrase,
            security,
            rank,
        });
    }

    fn renumber(&mut self) {
        for (i, entry) in self.entries.iter_mut().enumerate() {
            entry.rank = u32::try_from(i).unwrap_or(u32::MAX) + 1;
        }
    }

    /// Removes `ssid`; whether it was known.
    pub fn forget(&mut self, ssid: &Ssid) -> bool {
        match self.entries.iter().position(|e| e.ssid == *ssid) {
            Some(index) => {
                // Dropped here, zeroing its passphrase; no copy stays behind.
                wipe::remove(&mut self.entries, index);
                true
            }
            None => false,
        }
    }

    /// The stored network named `ssid`.
    pub fn find(&self, ssid: &Ssid) -> Option<&KnownNetwork> {
        self.entries.iter().find(|e| e.ssid == *ssid)
    }

    /// Networks, least recent first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &KnownNetwork> {
        self.entries.iter()
    }

    /// Number of known networks.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no network is known.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The network to join: most recent, in range, not skipped.
    ///
    /// A seen security weaker than the stored one is refused (evil-twin guard).
    pub fn choose(&self, seen: &[Seen], skip: &[Ssid]) -> Option<&KnownNetwork> {
        self.entries.iter().rev().find(|known| {
            !skip.contains(&known.ssid)
                && seen.iter().any(|s| {
                    s.ssid == known.ssid
                        && s.security != Security::Unsupported
                        && s.security.strength() >= known.security.strength()
                })
        })
    }
}

#[cfg(test)]
#[path = "known_tests.rs"]
mod known_tests;
