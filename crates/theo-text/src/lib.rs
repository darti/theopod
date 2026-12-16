//! Text edits of the on-screen keyboard (t-341, ADR-0049).
//!
//! Pure and `no_std`, no allocation: the owner keeps the text (`String` or
//! `heapless::String`) and asks these functions where to cut and whether a
//! key fits. Lengths count `char`s, so an accent is one key and one erase;
//! a byte capacity bounds the UTF-8 size too (`heapless::String<N>` holds
//! `N` bytes, an SSID 32, and every accent takes 2).
//!
//! ```
//! let mut text = String::from("caf");
//! text.push_str(theo_text::fitting_key(&text, "é", theo_text::max_chars(4), usize::MAX));
//! assert_eq!(text, "café");
//! let text = String::from(theo_text::erased(&text));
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

/// What typing `key` appends to `text`: `key`, or "" when it does not fit.
///
/// The owner appends the result, so every keyboard edits text alike.
pub fn fitting_key<'k>(text: &str, key: &'k str, max_chars: usize, max_bytes: usize) -> &'k str {
    if accepts(text, key, max_chars, max_bytes) {
        key
    } else {
        ""
    }
}

/// `text` without its last `char`; empty for an empty text.
pub fn erased(text: &str) -> &str {
    text.get(..erase_point(text)).unwrap_or_default()
}

/// A Slint `int` maximum as a `char` count, a negative one as zero.
pub fn max_chars(max: i32) -> usize {
    usize::try_from(max).unwrap_or(0)
}

#[cfg(test)]
mod lib_tests;
