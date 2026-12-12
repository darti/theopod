//! Runtime stack high-water marks (feature `stack-watch`, t-328, t-330).
//!
//! `just frame-check` bounds each task's deepest call chain statically. This
//! measures what the board really touches: the free part of core0's main
//! stack and core1's SD owner stack is painted at start, then a task on each
//! core scans its own stack every few seconds and logs the deepest byte used
//! whenever it grows. The network task also logs core0's mark after each
//! sync, cover pass and download job ([`step`]). Interrupts run on the same
//! stacks and are included. A step scans from inside the network job, so its
//! own scan and log frames can deepen core0's mark by a few hundred bytes.
//!
//! The geometry and the tracking live in `theo-stack-watch` (host-tested);
//! this module only paints and reads memory. The figure is a lower bound (see
//! [`HighWater`]). On core0 it is the whole main stack in use, frames above
//! `main` (start-up, the painting frame and its margin) included. Only the
//! main stack and core1's stack are watched; Wi-Fi and esp-rtos threads have
//! stacks of their own.

#[cfg(feature = "audio-bench")]
compile_error!("audio-bench repaints core1's stack, which resets stack-watch's mark");

use core::cell::Cell;
use core::fmt;

use critical_section::Mutex;
use embassy_time::{Duration, Timer};
use theo_stack_watch::{HighWater, Mark, Span};

/// Bytes below the painting frame left unpainted: that frame's own window
/// spill area and the critical section's frame (interrupts are masked).
const PAINT_MARGIN: usize = 1024;
/// Delay between two scans of a stack.
const SCAN_EVERY: Duration = Duration::from_secs(5);
const CORE0: &str = "core0 main";
const CORE1: &str = "core1 SD owner";

/// Core0's tracker, shared by its watcher and the network steps. Both run
/// on core0's executor and never hold it across an await, so neither finds
/// it taken; a caller that did (another executor, an interrupt) would skip
/// its report.
static CORE0_WATER: Mutex<Cell<Option<HighWater>>> = Mutex::new(Cell::new(None));

/// Paints core0's main stack below the caller's frame.
///
/// Returns false, painting nothing, when this frame is not on that stack:
/// a scan would then report a bogus full stack. Runs before the logger is
/// up, so the caller logs the outcome.
#[inline(never)]
pub(crate) fn paint_core0() -> bool {
    unsafe extern "C" {
        static _stack_end_cpu0: u32;
        static _stack_start_cpu0: u32;
    }
    let marker = 0u32;
    let here = core::hint::black_box(core::ptr::addr_of!(marker)) as usize;
    let Some(stack) = Span::of_stack(
        core::ptr::addr_of!(_stack_end_cpu0) as usize,
        core::ptr::addr_of!(_stack_start_cpu0) as usize,
    ) else {
        return false;
    };
    if !stack.contains(here) {
        return false;
    }
    let Some(free) = stack.below(here.saturating_sub(PAINT_MARGIN)) else {
        return false;
    };
    critical_section::with(|cs| {
        // SAFETY: `free` lies at least PAINT_MARGIN below this frame on the
        // stack this code runs on, so no live frame owns it; interrupts are
        // masked, so none pushes a frame there meanwhile.
        unsafe { paint(free) };
        CORE0_WATER.borrow(cs).set(Some(HighWater::new(stack)));
    });
    true
}

/// Paints core1's stack, `len` bytes from `bottom`, and returns its tracker.
///
/// # Safety
///
/// Core1 must not have started: nothing may be using its stack.
/// Logs an error and returns `None` when the stack is too small to watch.
pub(crate) unsafe fn paint_core1(bottom: usize, len: usize) -> Option<HighWater> {
    let Some(stack) = bottom
        .checked_add(len)
        .and_then(|top| Span::of_stack(bottom, top))
    else {
        log::error!("stack watch: {CORE1}: stack too small to paint, not watched");
        return None;
    };
    // SAFETY: the caller guarantees the stack is unused.
    unsafe { paint(stack) };
    Some(HighWater::new(stack))
}

/// Logs core0's mark after step `label`, grown or not.
///
/// Must run on core0. Does nothing when core0 was not painted.
pub(crate) fn step(label: &'static str) {
    if let Some(mark) = scan_core0(|water| Some(water.step())) {
        log_mark(CORE0, Some(label), mark);
    }
}

/// Scans core0's tracker, then asks `report` what to log.
fn scan_core0(report: impl FnOnce(&mut HighWater) -> Option<Mark>) -> Option<Mark> {
    let mut water = critical_section::with(|cs| CORE0_WATER.borrow(cs).take())?;
    water.scan(read_word);
    let mark = report(&mut water);
    critical_section::with(|cs| CORE0_WATER.borrow(cs).set(Some(water)));
    mark
}

/// Reads a word of the running core's own painted stack.
///
/// Only for [`HighWater::scan`] on that core: it reads up from the lowest
/// word and stops at the first written one, at or below this frame, so the
/// words it reads hold no live data.
fn read_word(at: usize) -> u32 {
    // SAFETY: `at` is a 4-byte aligned word of this core's stack span (see
    // above), mapped RAM that no other core writes.
    unsafe { core::ptr::read_volatile(at as *const u32) }
}

fn log_mark(name: &str, step: Option<&str>, mark: Mark) {
    let after = After(step);
    if mark.exhausted() {
        log::error!(
            "stack watch: {name}{after}: painted area exhausted ({} B), stack reached its guard",
            mark.size
        );
    } else {
        log::info!(
            "stack watch: {name}{after}: high-water {} / {} B, margin {} B",
            mark.used,
            mark.size,
            mark.margin()
        );
    }
}

/// " after <step>", or nothing for a periodic scan.
struct After<'a>(Option<&'a str>);

impl fmt::Display for After<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(step) => write!(f, " after {step}"),
            None => Ok(()),
        }
    }
}

/// Writes [`PAINT`] to every word of `span`.
///
/// Inlined with [`Span::paint`] and its writer, so it pushes no frame into
/// the area it paints (PAINT_MARGIN covers the rest).
///
/// # Safety
///
/// `span` must be writable memory no live frame owns.
#[inline(always)]
unsafe fn paint(span: Span) {
    span.paint(|at, word| {
        // SAFETY: the caller guarantees `span` is unowned; `Span` words are
        // 4-byte aligned.
        unsafe { core::ptr::write_volatile(at as *mut u32, word) };
    });
}

/// Watches core0's main stack, painted by [`paint_core0`].
#[embassy_executor::task]
pub(crate) async fn watch_core0() {
    loop {
        if let Some(mark) = scan_core0(HighWater::growth) {
            log_mark(CORE0, None, mark);
        }
        Timer::after(SCAN_EVERY).await;
    }
}

/// Watches core1's stack, painted by [`paint_core1`].
#[embassy_executor::task]
pub(crate) async fn watch_core1(mut water: HighWater) {
    loop {
        water.scan(read_word);
        if let Some(mark) = water.growth() {
            log_mark(CORE1, None, mark);
        }
        Timer::after(SCAN_EVERY).await;
    }
}
