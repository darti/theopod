//! Removal from `heapless` vectors that leaves no copy of a secret behind.
//!
//! `heapless::Vec::remove` shifts the tail down and leaves a bitwise copy
//! of the last element in the slot it vacates. That copy is never dropped,
//! so a passphrase's zeroing on drop never reaches it: it would outlive its
//! request in a static or a long-lived future.

use zeroize::Zeroize;

/// Removes and returns the element at `index`, zeroing the vacated slots.
///
/// # Panics
///
/// If `index` is out of bounds, as `heapless::Vec::remove`.
pub fn remove<T, const N: usize>(vec: &mut heapless::Vec<T, N>, index: usize) -> T {
    let removed = vec.remove(index);
    // Only the spare capacity: every slot below `len` holds a live element.
    vec.spare_capacity_mut().zeroize();
    removed
}

#[cfg(test)]
#[path = "wipe_tests.rs"]
mod wipe_tests;
