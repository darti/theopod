//! What a ring plays, how loud, and for how long a snooze holds it.

/// Snooze length: 5 minutes.
pub const SNOOZE_SECONDS: i64 = 5 * 60;
/// Volume a ring starts at, in percent.
pub const RAMP_START_PERCENT: u8 = 10;
/// Seconds a ring takes to reach the set volume.
pub const RAMP_SECONDS: u32 = 30;
/// Most episodes the Wake playlist holds (contract bound).
pub const WAKE_PLAYLIST_MAX: usize = 50;

/// One episode of the Wake playlist, as the ring sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WakeEntry {
    /// Episode id.
    pub id: u32,
    /// Listened to the end.
    pub played: bool,
    /// On the card and playable.
    pub downloaded: bool,
}

/// What a ring plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WakeChoice {
    /// This episode, from its saved position.
    Episode(u32),
    /// The built-in tone: nothing in the playlist can play.
    Tone,
}

/// Picks what the next ring plays.
///
/// Walks the playlist from the entry after `last` (the episode the previous
/// ring played; from the start if `None` or no longer listed), wrapping, and
/// takes the first unplayed, downloaded episode. If every downloaded episode
/// was played, it takes the first downloaded one in the same order, still
/// continuing after `last`. With nothing downloaded, or an empty playlist,
/// it rings the built-in tone. Ids are unique (a duplicate is found at its
/// first place).
#[must_use]
pub fn pick(playlist: &[WakeEntry], last: Option<u32>) -> WakeChoice {
    let start = last
        .and_then(|id| playlist.iter().position(|e| e.id == id))
        .map_or(0, |i| i + 1);
    let ordered = || playlist.iter().cycle().skip(start).take(playlist.len());
    ordered()
        .find(|e| e.downloaded && !e.played)
        .or_else(|| ordered().find(|e| e.downloaded))
        .map_or(WakeChoice::Tone, |e| WakeChoice::Episode(e.id))
}

/// Returns the ring volume `elapsed_s` seconds into a ring.
///
/// Rises linearly from [`RAMP_START_PERCENT`] to `target` (capped at 100)
/// over [`RAMP_SECONDS`]; a target below the start volume is used as is.
#[must_use]
pub fn ramp_volume(target: u8, elapsed_s: u32) -> u8 {
    let target = target.min(100);
    if target <= RAMP_START_PERCENT || elapsed_s >= RAMP_SECONDS {
        return target;
    }
    let span = u32::from(target - RAMP_START_PERCENT);
    let gained = span * elapsed_s / RAMP_SECONDS;
    // `gained <= span <= 100`, so it fits in a `u8`.
    RAMP_START_PERCENT + u8::try_from(gained).unwrap_or(target - RAMP_START_PERCENT)
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod wake_tests;
