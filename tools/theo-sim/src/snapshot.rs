//! PNG snapshots of the device window.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, SystemTimeError, UNIX_EPOCH};

use snafu::{Backtrace, ResultExt, Snafu};

/// Why a snapshot failed.
#[derive(Debug, Snafu)]
#[snafu(visibility(pub))]
pub enum SnapshotError {
    /// The window could not be rendered (hidden, for instance).
    #[snafu(display("cannot capture the window"))]
    Capture {
        source: slint::PlatformError,
        backtrace: Backtrace,
    },
    /// The pixels could not be encoded.
    #[snafu(display("cannot encode the png"))]
    Encode {
        source: png::EncodingError,
        backtrace: Backtrace,
    },
    /// The system clock is before the Unix epoch.
    #[snafu(display("cannot read the system clock"))]
    Clock {
        source: SystemTimeError,
        backtrace: Backtrace,
    },
    /// The file could not be written.
    #[snafu(display("cannot write {}", path.display()))]
    Write {
        path: PathBuf,
        source: std::io::Error,
        backtrace: Backtrace,
    },
    /// Every candidate name for this millisecond is already taken.
    #[snafu(display("no free snapshot name in {}", dir.display()))]
    NoFreeName { dir: PathBuf, backtrace: Backtrace },
}

/// Names tried for one millisecond before giving up.
const MAX_ATTEMPTS: u32 = 1000;

/// Name of the `label` window's snapshot at `unix_ms`; `attempt` > 0 adds a
/// suffix.
#[must_use]
pub fn file_name(label: &str, unix_ms: u128, attempt: u32) -> String {
    if attempt == 0 {
        format!("snapshot-{label}-{unix_ms}.png")
    } else {
        format!("snapshot-{label}-{unix_ms}-{attempt}.png")
    }
}

/// Writes `bytes` to a new file in `dir` (created if missing), never
/// overwriting: a name already taken gets the next suffix.
///
/// # Errors
///
/// Fails if `dir` or the file cannot be created, or every name is taken.
pub fn write_unique(
    dir: &Path,
    label: &str,
    unix_ms: u128,
    bytes: &[u8],
) -> Result<PathBuf, SnapshotError> {
    std::fs::create_dir_all(dir).context(WriteSnafu { path: dir })?;
    for attempt in 0..MAX_ATTEMPTS {
        let path = dir.join(file_name(label, unix_ms, attempt));
        // `create_new` fails if the file exists: no check-then-write race.
        let file = match std::fs::File::create_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context(WriteSnafu { path }),
        };
        write_or_remove(&path, file, bytes)?;
        return Ok(path);
    }
    NoFreeNameSnafu { dir }.fail()
}

/// Writes `bytes` to `sink`, the file just created at `path`; on failure
/// removes that file so no truncated PNG is left behind.
fn write_or_remove(path: &Path, mut sink: impl Write, bytes: &[u8]) -> Result<(), SnapshotError> {
    let result = sink.write_all(bytes).and_then(|()| sink.flush());
    if result.is_err() {
        drop(sink);
        // Best effort: the write error is the one worth reporting.
        let _ = std::fs::remove_file(path);
    }
    result.context(WriteSnafu { path })
}

/// Encodes `width` x `height` RGBA pixels as a PNG.
///
/// # Errors
///
/// Fails if `rgba` does not hold exactly `width * height * 4` bytes.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, SnapshotError> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context(EncodeSnafu)?;
    writer.write_image_data(rgba).context(EncodeSnafu)?;
    writer.finish().context(EncodeSnafu)?;
    Ok(bytes)
}

/// Renders `window` to `dir/snapshot-<label>-<unix-ms>[-<n>].png`.
///
/// # Errors
///
/// Fails if the window cannot be rendered, the clock cannot be read, or the
/// file cannot be written.
pub fn save(window: &slint::Window, label: &str, dir: &Path) -> Result<PathBuf, SnapshotError> {
    let buffer = window.take_snapshot().context(CaptureSnafu)?;
    let bytes = encode_png(buffer.width(), buffer.height(), buffer.as_bytes())?;
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context(ClockSnafu)?
        .as_millis();
    write_unique(dir, label, unix_ms, &bytes)
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod snapshot_tests;
