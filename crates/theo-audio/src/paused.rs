//! Seeks while paused (t-277): the player is stopped, so the shown position
//! moves and the resume applies the accumulated shift.

/// The shown position of a paused episode and the seeks that moved it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PausedSeek {
    position_s: u32,
    duration_s: u32,
    shift_s: i32,
}

impl PausedSeek {
    /// Paused at `position_s` of `duration_s` (0: length unknown).
    #[must_use]
    pub fn new(position_s: u32, duration_s: u32) -> Self {
        let position_s = if duration_s == 0 {
            position_s
        } else {
            position_s.min(duration_s)
        };
        Self {
            position_s,
            duration_s,
            shift_s: 0,
        }
    }

    /// Moves the shown position by `seconds` within the episode; ignored
    /// while its length is unknown (paused before its first frame).
    pub fn seek_by(&mut self, seconds: i32) {
        if self.duration_s == 0 {
            return;
        }
        let end = i64::from(self.duration_s);
        let from = i64::from(self.position_s);
        let target = (from + i64::from(seconds)).clamp(0, end);
        let moved = (target - from).clamp(i64::from(i32::MIN), i64::from(i32::MAX));
        // Both clamps keep these in range, so the fallbacks never apply.
        self.shift_s = self
            .shift_s
            .saturating_add(i32::try_from(moved).unwrap_or_default());
        self.position_s = u32::try_from(target).unwrap_or(self.duration_s);
    }

    /// The shown position, in seconds.
    #[must_use]
    pub fn position_s(&self) -> u32 {
        self.position_s
    }

    /// The episode length in seconds, 0 while unknown.
    #[must_use]
    pub fn duration_s(&self) -> u32 {
        self.duration_s
    }

    /// Seconds the seeks moved it, for the resume.
    #[must_use]
    pub fn shift_s(&self) -> i32 {
        self.shift_s
    }
}
