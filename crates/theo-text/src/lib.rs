//! Text edits of the on-screen keyboard (t-341, ADR-0048).
//!
//! Pure and `no_std`, no allocation: the owner keeps the text (`String` or
//! `heapless::String`) and asks these functions where to cut and whether a
//! key fits. Lengths count `char`s, so an accent is one key and one erase;
//! a byte capacity bounds the UTF-8 size too (`heapless::String<N>` holds
//! `N` bytes, an SSID 32, and every accent takes 2).
//!
//! ```
//! let mut text = String::from("caf");
//! if theo_text::accepts(&text, "é", theo_text::max_chars(4), usize::MAX) {
//!     text.push_str("é");
//! }
//! text.truncate(theo_text::erase_point(&text));
//! assert_eq!(text, "caf");
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Whether `text` + `key` stays within `max_chars` chars and `max_bytes`.
///
/// An empty `key` is refused: it would type nothing. `max_bytes` is the
/// owner's UTF-8 capacity (`usize::MAX` for a growable `String`).
pub fn accepts(text: &str, key: &str, max_chars: usize, max_bytes: usize) -> bool {
    !key.is_empty()
        && text.chars().count().saturating_add(key.chars().count()) <= max_chars
        && text.len().saturating_add(key.len()) <= max_bytes
}

/// The byte index to truncate `text` at to erase its last `char`.
///
/// Zero for an empty text.
pub fn erase_point(text: &str) -> usize {
    text.char_indices().last().map_or(0, |(at, _)| at)
}

/// A Slint `int` maximum as a `char` count, a negative one as zero.
pub fn max_chars(max: i32) -> usize {
    usize::try_from(max).unwrap_or(0)
}

#[cfg(test)]
mod lib_tests;
