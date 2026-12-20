//! The order in which the finger test set asks for characters.

use crate::Class;

/// Repetitions of every character per writer.
const REPEATS: usize = 3;
/// Characters the recogniser can type.
const CHARACTERS: usize = 68;
/// Prompts per writer.
const TOTAL: usize = CHARACTERS * REPEATS;

/// A writer's shuffled sequence of characters to write.
#[derive(Debug, Clone)]
pub struct Schedule {
    order: [&'static str; TOTAL],
    next: usize,
}

impl Schedule {
    /// Creates the sequence for `writer`, shuffled with a seed from it.
    pub fn new(writer: u8) -> Self {
        let mut order = [""; TOTAL];
        let characters = Class::ALL.iter().flat_map(|c| c.members().iter().copied());
        for (slot, c) in order.iter_mut().zip(characters.cycle()) {
            *slot = c;
        }
        let mut state = (u32::from(writer) + 1).wrapping_mul(0x9E37_79B9) | 1;
        for i in (1..TOTAL).rev() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            order.swap(i, state as usize % (i + 1));
        }
        Self { order, next: 0 }
    }

    /// Returns how many characters were asked for, out of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.next.min(TOTAL), TOTAL)
    }

    /// Asks again for the character before the current one, if any.
    ///
    /// Once every character was asked, that is the last one (t-436).
    pub fn back(&mut self) -> Option<&'static str> {
        if self.next < 2 {
            return None;
        }
        self.next -= 1;
        self.order.get(self.next - 1).copied()
    }
}

impl Iterator for Schedule {
    type Item = &'static str;

    /// Returns the next character to write, `None` once all are done.
    fn next(&mut self) -> Option<&'static str> {
        let c = self.order.get(self.next).copied();
        // One past the end once done, so `back` redoes the last character.
        self.next = (self.next + 1).min(TOTAL + 1);
        c
    }
}
