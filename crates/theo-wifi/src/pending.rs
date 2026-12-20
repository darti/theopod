//! A value waiting to be written, coalescing rapid changes.

/// The last chosen value, written once the flash is free.
#[derive(Clone, Copy, Debug)]
pub struct Pending<T: Copy + PartialEq> {
    stored: Option<T>,
    pending: Option<T>,
    /// The latest choice since start.
    last: Option<T>,
}

impl<T: Copy + PartialEq> Pending<T> {
    /// Starts from the value read from flash, if any.
    #[must_use]
    pub const fn new(stored: Option<T>) -> Self {
        Self {
            stored,
            pending: None,
            last: None,
        }
    }

    /// Chooses `value`: replaces a pending choice, skipped when it equals
    /// the stored value.
    pub fn choose(&mut self, value: T) {
        self.last = Some(value);
        self.pending = (self.stored != Some(value)).then_some(value);
    }

    /// Takes the value to write, if any.
    pub fn take(&mut self) -> Option<T> {
        self.pending.take()
    }

    /// The value to write, left in place.
    #[must_use]
    pub const fn peek(&self) -> Option<T> {
        self.pending
    }

    /// Records `value` as written; a later choice is queued again.
    pub fn written(&mut self, value: T) {
        self.stored = Some(value);
        self.requeue();
    }

    /// Queues the latest choice again after a deferred write.
    pub fn restore(&mut self) {
        self.requeue();
    }

    /// The record was erased: the language shown is written again.
    pub fn forget_stored(&mut self) {
        self.pending = self.last.or(self.stored);
        self.stored = None;
    }

    fn requeue(&mut self) {
        self.pending = self.last.filter(|last| Some(*last) != self.stored);
    }
}

#[cfg(test)]
#[path = "pending_tests.rs"]
mod pending_tests;
