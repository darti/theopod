//! Lock-free single-producer single-consumer ring of stereo PCM frames.
//!
//! - [`PcmRing`]: the shared state, usable in a `static`.
//! - [`Producer`]: the decoder side; [`Consumer`]: the I2S feeder side.
//!
//! A frame is one `u32`: the left `i16` in the low half, the right `i16` in
//! the high half, so its little-endian bytes are the I2S DMA format. Each
//! side owns one index and publishes it with `Release`; it reads the other
//! side's with `Acquire`. The two sides may run on one core or on two.

use core::{
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
};

/// No clear requested.
const NO_MARK: usize = usize::MAX;

/// Shared state of the ring.
///
/// Indices run in `0..2 * len`, so all `len` slots are usable and a full
/// ring differs from an empty one.
pub struct PcmRing {
    buf: AtomicPtr<u32>,
    len: AtomicUsize,
    taken: AtomicBool,
    /// Next frame the consumer reads.
    head: AtomicUsize,
    /// Next slot the producer writes.
    tail: AtomicUsize,
    /// Tail at the last [`Producer::clear_request`], or [`NO_MARK`].
    clear_mark: AtomicUsize,
}

impl Default for PcmRing {
    fn default() -> Self {
        Self::new()
    }
}

impl PcmRing {
    /// An empty ring without storage; see [`PcmRing::split`].
    pub const fn new() -> Self {
        Self {
            buf: AtomicPtr::new(ptr::null_mut()),
            len: AtomicUsize::new(0),
            taken: AtomicBool::new(false),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            clear_mark: AtomicUsize::new(NO_MARK),
        }
    }

    /// Installs `storage` and returns the two halves, once.
    ///
    /// Returns `None` on a second call, or for empty or oversized storage.
    pub fn split(&'static self, storage: &'static mut [u32]) -> Option<(Producer, Consumer)> {
        if storage.is_empty() || storage.len() > usize::MAX / 4 {
            return None;
        }
        if self.taken.swap(true, Ordering::AcqRel) {
            return None;
        }
        self.len.store(storage.len(), Ordering::Relaxed);
        self.buf.store(storage.as_mut_ptr(), Ordering::Release);
        Some((Producer { ring: self }, Consumer { ring: self }))
    }

    fn len(&self) -> usize {
        self.len.load(Ordering::Relaxed)
    }

    /// Frames queued between `head` and `tail`.
    fn count(&self, head: usize, tail: usize) -> usize {
        let n = 2 * self.len();
        (tail + n - head) % n
    }

    /// Advances an index by `by` frames (`by <= len`).
    fn advance(&self, idx: usize, by: usize) -> usize {
        (idx + by) % (2 * self.len())
    }

    /// Slot of an index.
    fn slot(&self, idx: usize) -> usize {
        idx % self.len()
    }
}

/// Writing half of a [`PcmRing`].
pub struct Producer {
    ring: &'static PcmRing,
}

impl Producer {
    /// Frames that fit before the ring is full.
    pub fn free(&self) -> usize {
        let tail = self.ring.tail.load(Ordering::Relaxed);
        let head = self.ring.head.load(Ordering::Acquire);
        self.ring.len() - self.ring.count(head, tail)
    }

    /// Queues as many of `frames` as fit and returns how many.
    pub fn push(&mut self, frames: &[u32]) -> usize {
        let ring = self.ring;
        let tail = ring.tail.load(Ordering::Relaxed);
        let head = ring.head.load(Ordering::Acquire);
        let n = frames.len().min(ring.len() - ring.count(head, tail));
        let base = ring.buf.load(Ordering::Acquire);
        let start = ring.slot(tail);
        let first = n.min(ring.len() - start);
        // SAFETY: `base` points to `len` valid `u32`s that outlive the ring
        // (`split` took `'static` storage). The slots in `tail..tail + n`
        // are free: the consumer only reads slots between `head` and the
        // published `tail`, and `n` does not exceed the free count computed
        // from an `Acquire` load of `head`. `first <= len - start` and
        // `n - first <= start` keep both copies inside the storage, and
        // `frames` is a distinct borrowed slice.
        unsafe {
            ptr::copy_nonoverlapping(frames.as_ptr(), base.add(start), first);
            ptr::copy_nonoverlapping(frames.as_ptr().add(first), base, n - first);
        }
        ring.tail.store(ring.advance(tail, n), Ordering::Release);
        n
    }

    /// Asks the consumer to drop the frames queued so far.
    ///
    /// The consumer drops them at its next call; frames pushed after this
    /// call are kept.
    pub fn clear_request(&self) {
        let tail = self.ring.tail.load(Ordering::Relaxed);
        self.ring.clear_mark.store(tail, Ordering::Release);
    }
}

/// Reading half of a [`PcmRing`].
pub struct Consumer {
    ring: &'static PcmRing,
}

impl Consumer {
    /// Applies a pending [`Producer::clear_request`].
    fn apply_clear(&self) {
        let ring = self.ring;
        if ring.clear_mark.load(Ordering::Relaxed) == NO_MARK {
            return;
        }
        let mark = ring.clear_mark.swap(NO_MARK, Ordering::Acquire);
        if mark == NO_MARK || mark >= 2 * ring.len() {
            return;
        }
        let head = ring.head.load(Ordering::Relaxed);
        let tail = ring.tail.load(Ordering::Acquire);
        // The mark counts only if it is still ahead of `head`.
        if ring.count(head, mark) <= ring.count(head, tail) {
            ring.head.store(mark, Ordering::Release);
        }
    }

    /// Frames ready to pop.
    pub fn available(&self) -> usize {
        self.apply_clear();
        let head = self.ring.head.load(Ordering::Relaxed);
        let tail = self.ring.tail.load(Ordering::Acquire);
        self.ring.count(head, tail)
    }

    /// Copies up to `out.len() / 4` frames into `out` as little-endian bytes.
    ///
    /// The bytes are left `i16` then right `i16`, the I2S DMA format.
    /// Returns the number of frames copied.
    pub fn pop_bytes(&mut self, out: &mut [u8]) -> usize {
        let n = self.available().min(out.len() / 4);
        let ring = self.ring;
        let head = ring.head.load(Ordering::Relaxed);
        let base = ring.buf.load(Ordering::Acquire);
        let mut slot = ring.slot(head);
        for chunk in out.as_chunks_mut::<4>().0.iter_mut().take(n) {
            // SAFETY: `slot < len`, so `base.add(slot)` is inside the
            // storage (see `Producer::push`). The slot is among the `n`
            // frames published by the producer's `Release` store of `tail`,
            // which `available` observed with `Acquire`, and the producer
            // does not write it until the `Release` store of `head` below.
            let frame = unsafe { ptr::read(base.add(slot)) };
            *chunk = frame.to_le_bytes();
            slot += 1;
            if slot == ring.len() {
                slot = 0;
            }
        }
        ring.head.store(ring.advance(head, n), Ordering::Release);
        n
    }

    /// Drops every frame currently queued.
    pub fn clear(&mut self) {
        let tail = self.ring.tail.load(Ordering::Acquire);
        self.ring.head.store(tail, Ordering::Release);
    }
}
