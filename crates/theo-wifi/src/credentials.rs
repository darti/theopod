//! SSID and passphrase types with their validation.

use core::fmt;
use snafu::Snafu;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Why an SSID or passphrase was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Snafu)]
#[snafu(context(suffix(false)), visibility(pub(crate)))]
pub enum CredentialError {
    /// The SSID is empty.
    #[snafu(display("ssid is empty"))]
    EmptySsid,
    /// The SSID is longer than 32 bytes.
    #[snafu(display("ssid is longer than 32 bytes"))]
    SsidTooLong,
    /// The SSID bytes are not valid UTF-8.
    #[snafu(display("ssid is not valid utf-8"))]
    SsidEncoding,
    /// The passphrase length is not 8..=63 characters or 64 hex digits.
    #[snafu(display("passphrase must be 8 to 63 characters or 64 hex digits"))]
    PassphraseLength,
    /// The passphrase holds a character that is not printable ASCII.
    #[snafu(display("passphrase holds a character that is not printable ascii"))]
    PassphraseCharacter,
}

/// Whether every byte of `text` is printable ASCII (0x20..=0x7E).
fn is_printable_ascii(text: &str) -> bool {
    text.bytes().all(|b| (0x20..=0x7E).contains(&b))
}

/// Longest SSID, in bytes.
const SSID_MAX: usize = 32;
/// Longest passphrase (a 64-digit hex PSK), in bytes.
const PASSPHRASE_MAX: usize = 64;

/// A network name: 1..=32 bytes of valid UTF-8.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ssid(heapless::String<SSID_MAX>);

impl Ssid {
    /// Validates `name` as an SSID.
    pub fn new(name: &str) -> Result<Self, CredentialError> {
        if name.is_empty() {
            return Err(CredentialError::EmptySsid);
        }
        let mut text = heapless::String::new();
        text.push_str(name)
            .map_err(|_| CredentialError::SsidTooLong)?;
        Ok(Self(text))
    }

    /// Validates raw scan bytes as an SSID.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CredentialError> {
        let name = core::str::from_utf8(bytes).map_err(|_| CredentialError::SsidEncoding)?;
        Self::new(name)
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A Wi-Fi passphrase, empty only for an open network.
///
/// Stored as validated printable ASCII bytes so it can be zeroed on drop
/// without `unsafe`. `Debug` never prints it.
#[derive(Clone)]
pub struct Passphrase {
    bytes: [u8; PASSPHRASE_MAX],
    len: usize,
}

impl Passphrase {
    /// The empty passphrase of an open network.
    pub const OPEN: Self = Self {
        bytes: [0; PASSPHRASE_MAX],
        len: 0,
    };

    /// Validates a typed passphrase (never empty).
    pub fn new(text: &str) -> Result<Self, CredentialError> {
        let len = text.len();
        let hex_psk = len == PASSPHRASE_MAX && text.bytes().all(|b| b.is_ascii_hexdigit());
        if !(8..=63).contains(&len) && !hex_psk {
            return Err(CredentialError::PassphraseLength);
        }
        Self::checked(text)
    }

    /// Rebuilds a stored passphrase; empty means open.
    #[cfg_attr(
        not(any(test, feature = "store")),
        expect(dead_code, reason = "used by the flash store (feature `store`, t-342)")
    )]
    pub(crate) fn from_stored(text: &str) -> Result<Self, CredentialError> {
        Self::checked(text)
    }

    /// Copies `text` after checking its characters and capacity.
    fn checked(text: &str) -> Result<Self, CredentialError> {
        if !is_printable_ascii(text) {
            return Err(CredentialError::PassphraseCharacter);
        }
        if text.len() > PASSPHRASE_MAX {
            return Err(CredentialError::PassphraseLength);
        }
        let mut bytes = [0; PASSPHRASE_MAX];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(Self {
            bytes,
            len: text.len(),
        })
    }

    /// Whether this is the empty passphrase of an open network.
    pub fn is_open(&self) -> bool {
        self.len == 0
    }

    /// The secret, for the Wi-Fi driver only.
    pub fn expose(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase(***)")
    }
}

impl Zeroize for Passphrase {
    fn zeroize(&mut self) {
        self.bytes.zeroize();
        self.len = 0;
    }
}

impl Drop for Passphrase {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl ZeroizeOnDrop for Passphrase {}

#[cfg(test)]
#[path = "credentials_tests.rs"]
mod credentials_tests;
