//! Flushing on the panel's scan (t-484, ADR-0069).
//!
//! - [`scan_edge`]: which edge of the tearing-effect (TE) line starts the
//!   scan, from one measured period.
//! - [`ScanSync`]: whether the next flush waits for that edge, given the
//!   waits that missed it.
//!
//! The panel pulses TE once a refresh, in its vertical blank. A flush
//! started where the scan starts stays behind it as long as the write lasts
//! under two refreshes. A line that stays silent (unwired, the panel busy)
//! stops the waits, and a wait is tried again every [`ScanSync::RETRY_MS`].

/// Shortest TE period taken for a refresh, in µs (90 Hz).
const MIN_PERIOD_US: u64 = 10_000;
/// Longest TE period taken for a refresh, in µs (33 Hz).
const MAX_PERIOD_US: u64 = 30_000;

/// Which edge of TE starts the scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanEdge {
    /// TE is high in the blank: the scan starts as it falls.
    Falling,
    /// TE is low in the blank: the scan starts as it rises.
    Rising,
}

/// The edge that starts the scan, from a TE period and its high part.
///
/// The blank is the short part of the period. `None` when the timings are
/// not a refresh: a period outside 10..=30 ms (noise on a floating line), or
/// a pulse with no width.
#[must_use]
pub fn scan_edge(period_us: u64, high_us: u64) -> Option<ScanEdge> {
    if !(MIN_PERIOD_US..=MAX_PERIOD_US).contains(&period_us) || high_us == 0 || high_us >= period_us
    {
        return None;
    }
    Some(if high_us < period_us / 2 {
        ScanEdge::Falling
    } else {
        ScanEdge::Rising
    })
}

/// Whether flushes wait for the scan, given the waits that missed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanSync {
    edge: ScanEdge,
    /// Missed waits in a row.
    misses: u8,
    /// While the line counts as silent: when a wait is tried again, in ms.
    retry_at: Option<u64>,
}

impl ScanSync {
    /// Missed waits in a row after which the line counts as silent.
    pub const MAX_MISSES: u8 = 3;
    /// Delay before a silent line is waited on again, in ms.
    pub const RETRY_MS: u64 = 5_000;

    /// Syncs on `edge`, measured at start-up.
    #[must_use]
    pub fn new(edge: ScanEdge) -> Self {
        Self {
            edge,
            misses: 0,
            retry_at: None,
        }
    }

    /// The edge the flush at `now_ms` waits for; `None`: flush at once.
    #[must_use]
    pub fn edge(&self, now_ms: u64) -> Option<ScanEdge> {
        match self.retry_at {
            Some(at) if now_ms < at => None,
            _ => Some(self.edge),
        }
    }

    /// Records a wait at `now_ms` that `found` the edge or timed out.
    ///
    /// Returns true when the line just became silent, to report it once.
    pub fn waited(&mut self, found: bool, now_ms: u64) -> bool {
        if found {
            self.misses = 0;
            self.retry_at = None;
            return false;
        }
        let silent = self.retry_at.is_some();
        self.misses = self.misses.saturating_add(1);
        if silent || self.misses >= Self::MAX_MISSES {
            self.retry_at = Some(now_ms.saturating_add(Self::RETRY_MS));
        }
        !silent && self.retry_at.is_some()
    }
}
