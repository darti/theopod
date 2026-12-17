//! HAL-independent audio plumbing for the Theo Pod player (ADR-0026).
//!
//! No allocation: large buffers are borrowed from the caller.
//!
//! - [`sniff`], [`Format`]: tells MP4 from MP3 by the file's first bytes.
//! - [`open`], [`Track`]: reads the AAC track of an MP4 file.
//! - [`Frames`], [`Frame`]: walks its access units through the sample tables.
//! - [`Source`], [`Error`]: random-access bytes and what can go wrong.
//! - [`PcmRing`], [`Producer`], [`Consumer`]: lock-free PCM queue for I2S.
//! - [`attempts`]: retries a fallible async step a bounded number of times.
//! - [`PausedSeek`]: seeks while paused, carried to the resume.

#![cfg_attr(not(test), no_std)]

pub mod attempts;
pub mod frames;
pub mod mp4;
pub mod paused;
pub mod ring;
pub mod sniff;

#[cfg(test)]
mod attempts_tests;
#[cfg(test)]
mod frames_tests;
#[cfg(test)]
mod mp4_tests;
#[cfg(test)]
mod paused_tests;
#[cfg(test)]
mod ring_tests;
#[cfg(test)]
mod sniff_tests;
#[cfg(test)]
mod test_support;

pub use attempts::attempts;
pub use frames::{Frame, Frames, MAX_FRAME_SIZE};
pub use mp4::{Track, open};
pub use paused::PausedSeek;
pub use ring::{Consumer, PcmRing, Producer};
pub use sniff::{Format, sniff};

/// Random-access byte source, such as a file on the SD card.
#[allow(async_fn_in_trait)]
pub trait Source {
    /// Error of the underlying medium.
    type Error;

    /// Reads up to `buf.len()` bytes at `offset`.
    ///
    /// Returns fewer only at the end of the file, and 0 at or after it.
    async fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, Self::Error>;
}

/// Why a file could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The source failed.
    Source(E),
    /// The file is truncated or inconsistent.
    Malformed,
    /// The file is valid but holds nothing this player decodes.
    Unsupported,
}

/// Failure that does not come from a source (internal).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fail {
    Malformed,
    Unsupported,
}

impl<E> From<Fail> for Error<E> {
    fn from(fail: Fail) -> Self {
        match fail {
            Fail::Malformed => Error::Malformed,
            Fail::Unsupported => Error::Unsupported,
        }
    }
}

/// Reads a big-endian `u32` at `at`.
pub(crate) fn be32(b: &[u8], at: usize) -> Result<u32, Fail> {
    let end = at.checked_add(4).ok_or(Fail::Malformed)?;
    let s: [u8; 4] = b
        .get(at..end)
        .and_then(|s| s.try_into().ok())
        .ok_or(Fail::Malformed)?;
    Ok(u32::from_be_bytes(s))
}

/// Reads a big-endian `u64` at `at`.
pub(crate) fn be64(b: &[u8], at: usize) -> Result<u64, Fail> {
    let end = at.checked_add(8).ok_or(Fail::Malformed)?;
    let s: [u8; 8] = b
        .get(at..end)
        .and_then(|s| s.try_into().ok())
        .ok_or(Fail::Malformed)?;
    Ok(u64::from_be_bytes(s))
}

/// Reads exactly `buf.len()` bytes at `offset`; a short read is `Malformed`.
pub(crate) async fn read_exact<S: Source>(
    src: &mut S,
    offset: u64,
    buf: &mut [u8],
) -> Result<(), Error<S::Error>> {
    let n = src.read_at(offset, buf).await.map_err(Error::Source)?;
    if n < buf.len() {
        return Err(Error::Malformed);
    }
    Ok(())
}
