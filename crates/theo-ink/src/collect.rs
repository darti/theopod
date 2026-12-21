//! The order in which the finger test set asks for characters.

use crate::Class;
use alloc::vec::Vec;

/// Repetitions of every character per writer.
const REPEATS: usize = 3;
/// The characters the model mixes up most on finger writers (t-457).
const CONFUSED: [&str; 36] = [
    "t", "i", "j", "l", "f", "n", "m", "u", "h", "k", "z", "v", "4", "9", "3", "7", "e", "a", "x",
    "c", "g", "y", "o", "(", "<", "{", "|", "\\", ",", ")", "\"", "'", "-", "_", ";", "!",
];

/// A writer's shuffled sequence of characters to write.
#[derive(Debug, Clone)]
pub struct Schedule {
    order: Vec<&'static str>,
    next: usize,
}

impl Schedule {
    /// Creates the sequence of every character for `writer`.
    pub fn new(writer: u8) -> Self {
        let characters = Class::ALL.iter().flat_map(|c| c.members().iter().copied());
        Self::shuffled(writer, characters)
    }

    /// Creates the sequence of the often confused characters for `writer`.
    pub fn confusions(writer: u8) -> Self {
        Self::shuffled(writer, CONFUSED.iter().copied())
    }

    /// Repeats `characters`, shuffled with a seed from `writer`.
    fn shuffled(writer: u8, characters: impl Iterator<Item = &'static str> + Clone) -> Self {
        let mut order: Vec<&'static str> = (0..REPEATS).flat_map(|_| characters.clone()).collect();
        let mut state = (u32::from(writer) + 1).wrapping_mul(0x9E37_79B9) | 1;
        for i in (1..order.len()).rev() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            order.swap(i, state as usize % (i + 1));
        }
        Self { order, next: 0 }
    }

    /// Returns how many characters were asked for, out of how many.
    pub fn progress(&self) -> (usize, usize) {
        (self.next.min(self.order.len()), self.order.len())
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
        self.next = (self.next + 1).min(self.order.len() + 1);
        c
    }
}
