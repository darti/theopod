//! Container detection from a file's first bytes.
//!
//! - [`sniff`]: the [`Format`] of a file.

/// Audio container of a podcast file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// ISO base media file (`.m4a`), decoded as AAC.
    Mp4,
    /// MPEG audio, with or without an ID3v2 tag.
    Mp3,
    /// Anything else.
    Unknown,
}

/// Tells the container from the first bytes (12 or more are best).
pub fn sniff(head: &[u8]) -> Format {
    if head.get(4..8) == Some(b"ftyp") {
        Format::Mp4
    } else if head.starts_with(b"ID3") || matches!(head, [0xFF, b, ..] if b & 0xE0 == 0xE0) {
        Format::Mp3
    } else {
        Format::Unknown
    }
}
