//! Runtime stack high-water marks (feature `stack-watch`, t-328).
//!
//! `just frame-check` bounds each task's deepest call chain statically. This
//! measures what the board really touches: the free part of core0's main
//! stack and core1's SD owner stack is painted at start, then a task on each
//! core scans its own stack every few seconds and logs the deepest byte used
//! whenever it grows. Interrupts run on the same stacks and are included.
//!
//! The figure is a lower bound on the depth reached: a frame that leaves its
//! deepest words unwritten (an unused buffer), or a word that happens to hold
//! the paint pattern, hides that depth. On core0 it is the whole main stack in
//! use, frames above `main` (start-up, the painting frame and its margin)
//! included. Only the main stack and core1's stack are watched; Wi-Fi and
//! esp-rtos threads have stacks of their own.

#[cfg(feature = "audio-bench")]
compile_error!("audio-bench repaints core1's stack, which resets stack-watch's mark");

use embassy_time::{Duration, Timer};

/// Fill pattern of an untouched stack word.
const PAINT: u32 = 0x5a5a_5a5a;
/// Bytes above a stack's lowest address left unpainted: esp-hal's guard word
/// (60 B up, `ESP_HAL_CONFIG_STACK_GUARD_OFFSET`) and its watchpoint.
const GUARD_SKIP: usize = 256;
/// Bytes below the painting frame left unpainted: that frame's own window
/// spill area and the critical section's frame (interrupts are masked).
const PAINT_MARGIN: usize = 1024;
/// Delay between two scans of a stack.
const SCAN_EVERY: Duration = Duration::from_secs(5);

/// One core's stack, `[bottom, top)`, growing down from `top`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StackRegion {
    name: &'static str,
    bottom: usize,
    top: usize,
}

impl StackRegion {
    /// Core0's main stack, which runs `main`'s executor and all its tasks.
    pub(crate) fn core0() -> Self {
        unsafe extern "C" {
            static _stack_end_cpu0: u32;
            static _stack_start_cpu0: u32;
        }
        Self {
            name: "core0 main",
            bottom: core::ptr::addr_of!(_stack_end_cpu0) as usize,
            top: core::ptr::addr_of!(_stack_start_cpu0) as usize,
        }
    }

    /// Core1's stack (SD owner, player feeder), `len` bytes from `bottom`.
    pub(crate) fn core1(bottom: usize, len: usize) -> Self {
        Self {
            name: "core1 SD owner",
            bottom,
            top: bottom + len,
        }
    }

    /// Lowest painted word: an overflow past it reaches the guard.
    fn first_word(&self) -> usize {
        (self.bottom + GUARD_SKIP + 3) & !3
    }

    /// Paints the whole region but its guard bytes; nothing may run on it.
    ///
    /// # Safety
    ///
    /// No code may be using the region: core1's stack before core1 starts.
    pub(crate) unsafe fn paint_unused(&self) {
        // SAFETY: the caller guarantees the region is unused.
        unsafe { paint(self.first_word(), self.top & !3) };
    }

    /// Paints the region below the caller's frame, on the running stack.
    ///
    /// Returns false, painting nothing, when this frame is not on the region:
    /// a scan would then report a bogus full stack. Runs before the logger is
    /// up, so the caller logs the outcome.
    #[inline(never)]
    pub(crate) fn paint_below_here(&self) -> bool {
        let marker = 0u32;
        let here = core::hint::black_box(core::ptr::addr_of!(marker)) as usize;
        if !(self.first_word() + PAINT_MARGIN..self.top).contains(&here) {
            return false;
        }
        let top = (here - PAINT_MARGIN) & !3;
        critical_section::with(|_| {
            // SAFETY: [first_word, top) lies at least PAINT_MARGIN below this
            // frame on the stack this code runs on, so no live frame owns it;
            // interrupts are masked, so none pushes a frame there meanwhile.
            unsafe { paint(self.first_word(), top) };
        });
        true
    }

    /// Bytes from the top down to the deepest word ever written.
    ///
    /// Must run on the core that owns the region: the scan stops at the
    /// first written word, at or below this frame, so it never reads a live
    /// frame of its own core.
    #[inline(never)]
    fn used(&self) -> usize {
        let mut at = self.first_word();
        // SAFETY: [first_word, top) is this core's own stack, aligned to 4;
        // the scan stops at the first non-paint word, which is at or below
        // this frame's stack pointer, so the words it reads hold no live data.
        while at < self.top && unsafe { core::ptr::read_volatile(at as *const u32) } == PAINT {
            at += 4;
        }
        self.top - at
    }

    /// Scans every [`SCAN_EVERY`] and logs each new high-water mark.
    pub(crate) async fn watch(self) -> ! {
        // Usable bytes: the guard bytes below `first_word` are not.
        let size = self.top - self.first_word();
        let mut logged = 0;
        loop {
            let used = self.used();
            if used > logged {
                logged = used;
                if used >= size {
                    log::error!(
                        "stack watch: {} painted area exhausted ({size} B), stack reached its guard",
                        self.name
                    );
                } else {
                    log::info!(
                        "stack watch: {} high-water {used} / {size} B, margin {} B",
                        self.name,
                        size - used
                    );
                }
            }
            Timer::after(SCAN_EVERY).await;
        }
    }
}

/// Writes [`PAINT`] to every word of `[from, to)`.
///
/// # Safety
///
/// `[from, to)` must be 4-byte aligned writable memory no live frame owns.
#[inline(always)]
unsafe fn paint(from: usize, to: usize) {
    let mut at = from;
    while at < to {
        // SAFETY: the caller guarantees [from, to) is aligned and unowned.
        unsafe { core::ptr::write_volatile(at as *mut u32, PAINT) };
        at += 4;
    }
}

/// Watches core0's main stack, painted by [`StackRegion::paint_below_here`].
#[embassy_executor::task]
pub(crate) async fn watch_core0() {
    StackRegion::core0().watch().await
}

/// Watches core1's stack, painted by [`StackRegion::paint_unused`].
#[embassy_executor::task]
pub(crate) async fn watch_core1(region: StackRegion) {
    region.watch().await
}
