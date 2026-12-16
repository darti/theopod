//! Byte layout of the known networks record (pure, no flash access).
//!
//! `[version = 1][count <= 5]` then per entry, least recent first:
//! `[ssid_len][ssid][pass_len][pass][security]`.

use heapless::Vec;

use crate::credentials::{Passphrase, Ssid};
use crate::known::{KnownNetworks, MAX_KNOWN, Security};
use crate::store::StoreError;

/// Record format version.
const VERSION: u8 = 1;

/// Largest encoded record: header plus five maximal entries.
pub(crate) const MAX_ENCODED: usize = 2 + MAX_KNOWN * (1 + 32 + 1 + 64 + 1);

/// The stored tag of a security; `None` for `Unsupported`, never stored.
fn tag(security: Security) -> Option<u8> {
    match security {
        Security::Open => Some(0),
        Security::Wpa2 => Some(1),
        Security::Wpa2Wpa3 => Some(2),
        Security::Wpa3 => Some(3),
        Security::Unsupported => None,
    }
}

/// The security of a stored tag.
fn security_of(tag: u8) -> Option<Security> {
    match tag {
        0 => Some(Security::Open),
        1 => Some(Security::Wpa2),
        2 => Some(Security::Wpa2Wpa3),
        3 => Some(Security::Wpa3),
        _ => None,
    }
}

/// Writes `bytes` at `*at` and advances it.
fn put(out: &mut [u8], at: &mut usize, bytes: &[u8]) -> Option<()> {
    let end = at.checked_add(bytes.len())?;
    out.get_mut(*at..end)?.copy_from_slice(bytes);
    *at = end;
    Some(())
}

/// Encodes `known` into `out`; the length, or `None` if it cannot be stored.
///
/// Fails on a too small buffer or an `Unsupported` security.
pub(crate) fn encode(known: &KnownNetworks, out: &mut [u8]) -> Option<usize> {
    let mut at = 0;
    put(out, &mut at, &[VERSION, u8::try_from(known.len()).ok()?])?;
    for entry in known.iter() {
        let ssid = entry.ssid.as_str().as_bytes();
        let pass = entry.passphrase.expose().as_bytes();
        put(out, &mut at, &[u8::try_from(ssid.len()).ok()?])?;
        put(out, &mut at, ssid)?;
        put(out, &mut at, &[u8::try_from(pass.len()).ok()?])?;
        put(out, &mut at, pass)?;
        put(out, &mut at, &[tag(entry.security)?])?;
    }
    Some(at)
}

/// Splits `n` bytes off the front of `bytes`.
fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], StoreError> {
    let head = bytes.get(..n).ok_or(StoreError::Corrupt)?;
    *bytes = bytes.get(n..).ok_or(StoreError::Corrupt)?;
    Ok(head)
}

/// Splits one length byte off the front of `bytes`.
fn take_len(bytes: &mut &[u8]) -> Result<usize, StoreError> {
    let (&len, rest) = bytes.split_first().ok_or(StoreError::Corrupt)?;
    *bytes = rest;
    Ok(usize::from(len))
}

/// Decodes a record, re-validating every field.
pub(crate) fn decode(mut bytes: &[u8]) -> Result<KnownNetworks, StoreError> {
    let [version, count] = *take(&mut bytes, 2)? else {
        return Err(StoreError::Corrupt);
    };
    if version != VERSION || usize::from(count) > MAX_KNOWN {
        return Err(StoreError::Corrupt);
    }
    let mut entries: Vec<(Ssid, Passphrase, Security), MAX_KNOWN> = Vec::new();
    for _ in 0..count {
        let len = take_len(&mut bytes)?;
        let ssid = Ssid::from_bytes(take(&mut bytes, len)?).map_err(|_| StoreError::Corrupt)?;
        let len = take_len(&mut bytes)?;
        let pass = core::str::from_utf8(take(&mut bytes, len)?).map_err(|_| StoreError::Corrupt)?;
        let pass = Passphrase::from_stored(pass).map_err(|_| StoreError::Corrupt)?;
        let (&raw, rest) = bytes.split_first().ok_or(StoreError::Corrupt)?;
        bytes = rest;
        let security = security_of(raw).ok_or(StoreError::Corrupt)?;
        if entries.iter().any(|(known, ..)| *known == ssid) {
            return Err(StoreError::Corrupt);
        }
        entries
            .push((ssid, pass, security))
            .map_err(|_| StoreError::Corrupt)?;
    }
    if !bytes.is_empty() {
        return Err(StoreError::Corrupt);
    }
    Ok(KnownNetworks::from_entries(entries))
}

#[cfg(test)]
#[path = "store_codec_tests.rs"]
mod store_codec_tests;
