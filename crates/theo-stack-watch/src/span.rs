//! Painted words of a stack.

/// Fill pattern of an untouched stack word.
pub const PAINT: u32 = 0x5a5a_5a5a;

/// Bytes above a stack's lowest address left unpainted: esp-hal's guard word
/// (60 B up, `ESP_HAL_CONFIG_STACK_GUARD_OFFSET`) and its watchpoint.
pub const GUARD_SKIP: usize = 256;

/// Whole 4-byte words `[first, top)` of a stack, growing down from `top`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    first: usize,
    top: usize,
}

impl Span {
    /// Whole words inside `[from, to)`, or `None` when there is none.
    pub fn new(from: usize, to: usize) -> Option<Self> {
        let first = from.checked_add(3)? & !3;
        let top = to & !3;
        (first < top).then_some(Self { first, top })
    }

    /// Painted words of the stack `[bottom, top)`: all but its guard bytes.
    pub fn of_stack(bottom: usize, top: usize) -> Option<Self> {
        Self::new(bottom.checked_add(GUARD_SKIP)?, top)
    }

    /// The words of this span below `limit`, or `None` when there is none.
    pub fn below(self, limit: usize) -> Option<Self> {
        Self::new(self.first, limit.min(self.top))
    }

    /// Lowest word: once written, the stack has reached its guard bytes.
    pub fn first(&self) -> usize {
        self.first
    }

    /// One past the highest word.
    pub fn top(&self) -> usize {
        self.top
    }

    /// Bytes in the span.
    pub fn size(&self) -> usize {
        self.top - self.first
    }

    /// Whether `address` lies in the span.
    pub fn contains(&self, address: usize) -> bool {
        (self.first..self.top).contains(&address)
    }

    /// Writes [`PAINT`] to every word, `write` storing a word at an address.
    #[inline(always)]
    pub fn paint(&self, mut write: impl FnMut(usize, u32)) {
        let mut at = self.first;
        while at < self.top {
            write(at, PAINT);
            at += 4;
        }
    }
}
