//! Decisions of the `pmic-probe` diagnostic build (t-238, ADR-0035).
//!
//! - [`ProbeMode`]: what a probe build does, chosen at build time.
//! - [`SleepRecord`]: the timed sleep in progress, kept in one 32-bit
//!   always-on register across deep sleep; [`next_stage`] and
//!   [`SLEEP_STAGES_S`]: the series of timed sleeps.
//! - [`measure_sleep`], [`SleepMeasure`]: a timed sleep checked against the
//!   RTC.
//! - [`KeyWatch`], [`KeyWatchAction`]: when to log the PMIC's IRQ status 1
//!   and the expander levels, and when to clear latched power-key presses.
//!
//! The board side (register reads, sleep, logs) is in the firmware's
//! `device::pmic_probe`.

/// What a probe build does after its boot report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeMode {
    /// Watches the power key and logs a heartbeat (board checks 1–4, 8, 9).
    Watch,
    /// Sets the RTC to the build time and an alarm, then watches (check 5).
    SetRtc,
    /// Runs the timed deep sleeps of [`SLEEP_STAGES_S`] (checks 6, 7).
    Sleep,
}

impl ProbeMode {
    /// Parses a mode name; unset means [`Self::Watch`], unknown `None`.
    pub const fn parse(value: Option<&str>) -> Option<Self> {
        let Some(value) = value else {
            return Some(Self::Watch);
        };
        if const_eq(value, "watch") {
            Some(Self::Watch)
        } else if const_eq(value, "set-rtc") {
            Some(Self::SetRtc)
        } else if const_eq(value, "sleep") {
            Some(Self::Sleep)
        } else {
            None
        }
    }
}

/// Byte equality usable in a `const fn`.
const fn const_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Timed deep sleeps of [`ProbeMode::Sleep`], in seconds, in order.
pub const SLEEP_STAGES_S: [u32; 3] = [60, 600, 3600];

/// Timer of a BOOT stop in [`ProbeMode::Watch`], standing for an alarm.
pub const STOP_SLEEP_S: u32 = 60;

/// The stage after `index`, or `None` after the last one.
pub fn next_stage(index: u8) -> Option<u8> {
    let next = index.checked_add(1)?;
    (usize::from(next) < SLEEP_STAGES_S.len()).then_some(next)
}

/// Upper four bits of an encoded [`SleepRecord`].
const RECORD_TAG: u32 = 0xA;
/// Stage nibble of a [`SleepRecord::Stop`].
const RECORD_STOP: u32 = 0xE;
/// Stage nibble of a [`SleepRecord::Done`].
const RECORD_DONE: u32 = 0xF;
// Stage nibbles must not reach the `Stop` and `Done` ones.
const _: () = assert!(SLEEP_STAGES_S.len() < RECORD_STOP as usize);
/// Bits of the RTC time a record keeps.
const START_MASK: u32 = 0x00FF_FFFF;

/// The deep sleep in progress, kept across it.
///
/// `start` is the RTC time (Unix seconds) the sleep began at, truncated to
/// 24 bits: [`measure_sleep`] counts forward across the wrap, so sleeps up
/// to 194 days measure right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepRecord {
    /// Stage `index` of [`SLEEP_STAGES_S`].
    Stage {
        /// Index in [`SLEEP_STAGES_S`].
        index: u8,
        /// RTC time at the start, low 24 bits.
        start: u32,
    },
    /// A BOOT stop with a [`STOP_SLEEP_S`] timer.
    Stop {
        /// RTC time at the start, low 24 bits.
        start: u32,
    },
    /// No sleep in progress: the last record was consumed.
    Done,
}

impl SleepRecord {
    /// Packs the record: tag, stage nibble, 24-bit start.
    pub fn encode(self) -> u32 {
        let (stage, start) = match self {
            Self::Stage { index, start } => (u32::from(index) & 0xF, start),
            Self::Stop { start } => (RECORD_STOP, start),
            Self::Done => (RECORD_DONE, 0),
        };
        (RECORD_TAG << 28) | (stage << 24) | (start & START_MASK)
    }

    /// Unpacks a record, or `None` if `raw` holds none.
    pub fn decode(raw: u32) -> Option<Self> {
        if raw >> 28 != RECORD_TAG {
            return None;
        }
        let start = raw & START_MASK;
        match (raw >> 24) & 0xF {
            RECORD_STOP => Some(Self::Stop { start }),
            RECORD_DONE => Some(Self::Done),
            stage if (stage as usize) < SLEEP_STAGES_S.len() => Some(Self::Stage {
                index: stage as u8,
                start,
            }),
            _ => None,
        }
    }

    /// The sleep length asked for, or `None` for [`Self::Done`].
    pub fn requested_s(self) -> Option<u32> {
        match self {
            Self::Stage { index, .. } => SLEEP_STAGES_S.get(usize::from(index)).copied(),
            Self::Stop { .. } => Some(STOP_SLEEP_S),
            Self::Done => None,
        }
    }
}

/// A timed sleep measured with the RTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SleepMeasure {
    /// Sleep length asked of the ESP32 timer.
    pub requested_s: u32,
    /// RTC seconds from the start to the read after the wake.
    pub elapsed_s: u32,
    /// `elapsed_s - requested_s`: positive when the wake came late.
    pub error_s: i64,
    /// The error is under half the sleep, ADR-0035's staging bound.
    pub within_bound: bool,
}

/// Measures a sleep of `requested_s` from RTC times `start` to `now`.
///
/// Both times are Unix seconds; only their low 24 bits are compared.
pub fn measure_sleep(requested_s: u32, start: u32, now: u32) -> SleepMeasure {
    let elapsed_s = now.wrapping_sub(start) & START_MASK;
    let error_s = i64::from(elapsed_s) - i64::from(requested_s);
    SleepMeasure {
        requested_s,
        elapsed_s,
        error_s,
        within_bound: error_s.unsigned_abs() * 2 < u64::from(requested_s),
    }
}

/// Power-key bits of IRQ status 1: short (3) and long (2) press.
const KEY_BITS: u8 = 0b0000_1100;

/// Time without any change after which latched presses are cleared.
///
/// Longer than any hold the PMIC survives (OFFLEVEL powers it off), so a
/// press is never cleared while the key is still down.
pub const KEY_QUIET_MS: u64 = 10_000;

/// What to do after one read of IRQ status 1 and the expander levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyWatchAction {
    /// Nothing new.
    Quiet,
    /// The status or a level changed: log it.
    Changed,
    /// Presses stayed latched for [`KEY_QUIET_MS`]: clear them and read
    /// again.
    ClearDue,
}

/// Watches IRQ status 1 (`0x49`) and the expander inputs without clearing
/// them, so latched presses stay visible, then asks for a clear once
/// nothing changed for [`KEY_QUIET_MS`] (ADR-0035 board check 2).
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyWatch {
    last: Option<(u8, Option<u8>)>,
    since_ms: u64,
}

impl KeyWatch {
    /// Takes one read at `now_ms`; `levels` is `None` if the expander read
    /// failed.
    pub fn observe(&mut self, now_ms: u64, status: u8, levels: Option<u8>) -> KeyWatchAction {
        let read = (status, levels);
        if self.last != Some(read) {
            self.last = Some(read);
            self.since_ms = now_ms;
            return KeyWatchAction::Changed;
        }
        if status & KEY_BITS != 0 && now_ms.saturating_sub(self.since_ms) >= KEY_QUIET_MS {
            self.since_ms = now_ms;
            return KeyWatchAction::ClearDue;
        }
        KeyWatchAction::Quiet
    }
}
