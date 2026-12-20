//! Text lines recording a written character for the finger test set.

use crate::strokes::Strokes;
use alloc::string::String;
use core::fmt::{self, Write as _};

/// Smallest line length `encode` accepts.
pub const MIN_RECORD_LEN: usize = 96;
/// Scale of the recorded box coordinates.
const SCALE: f32 = 1000.0;

/// Why a character cannot be recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// `max_len` cannot hold a header and one point.
    TooShort,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::TooShort => f.write_str("record line length too short"),
        }
    }
}

impl core::error::Error for EncodeError {}

/// Returns each point as `x,y,t` with its trailing separator.
fn tokens(strokes: &Strokes) -> impl Iterator<Item = String> + '_ {
    let n = strokes.strokes().count();
    strokes
        .strokes()
        .zip(strokes.times())
        .enumerate()
        .flat_map(move |(s, (points, times))| {
            let len = points.len();
            points
                .iter()
                .zip(times)
                .enumerate()
                .map(move |(i, (q, t))| {
                    let x = libm::roundf(q.x.clamp(0.0, 1.0) * SCALE) as u16;
                    let y = libm::roundf(q.y.clamp(0.0, 1.0) * SCALE) as u16;
                    let sep = if i + 1 < len {
                        ";"
                    } else if s + 1 < n {
                        "|"
                    } else {
                        ""
                    };
                    let mut token = String::new();
                    let _ = write!(token, "{x},{y},{t}{sep}");
                    token
                })
        })
}

fn header(writer: u8, target: &str, part: usize, parts: usize) -> String {
    let mut line = String::new();
    let _ = write!(line, "ink w={writer} c=");
    for b in target.bytes() {
        let _ = write!(line, "{b:02x}");
    }
    let _ = write!(line, " p={part}/{parts} s=");
    line
}

/// Splits tokens into lines of at most `max_len` bytes, calling `line` on each.
fn split(
    writer: u8,
    target: &str,
    strokes: &Strokes,
    parts: usize,
    max_len: usize,
    line: &mut impl FnMut(&str),
) -> Result<usize, EncodeError> {
    let mut part = 1;
    let mut current = header(writer, target, part, parts);
    let mut empty = true;
    for token in tokens(strokes) {
        if current.len() + token.len() > max_len {
            if empty {
                return Err(EncodeError::TooShort);
            }
            line(&current);
            part += 1;
            current = header(writer, target, part, parts);
        }
        current.push_str(&token);
        empty = false;
    }
    if current.len() > max_len {
        return Err(EncodeError::TooShort);
    }
    line(&current);
    Ok(part)
}

/// Writes a character's strokes as `ink` lines of at most `max_len` bytes.
pub fn encode(
    writer: u8,
    target: &str,
    strokes: &Strokes,
    max_len: usize,
    out: &mut impl FnMut(&str),
) -> Result<usize, EncodeError> {
    if max_len < MIN_RECORD_LEN {
        return Err(EncodeError::TooShort);
    }
    // The part count is in every header; count until it is stable.
    let mut parts = 1;
    loop {
        let counted = split(writer, target, strokes, parts, max_len, &mut |_| {})?;
        if counted == parts {
            return split(writer, target, strokes, parts, max_len, out);
        }
        parts = counted;
    }
}
