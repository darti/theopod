//! Classifies handwriting ahead, off the UI loop (t-417, ADR-0057).
//!
//! A whole classification takes tens of milliseconds on the board, more
//! than a UI pass may. When the finger lifts, the UI loop [`request`]s the
//! character's raster; [`run`], a task on the same core0 executor, scores
//! it one [`Classification::step`] at a time and yields between steps, so
//! the loop keeps drawing. The scores are usually ready before the 600 ms
//! pause ends: the session's classifier, [`classify`], then just reads them,
//! and computes them itself only for a raster [`run`] never saw.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering};

use embassy_futures::yield_now;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_sync::signal::Signal;
use theo_ink::{Classification, Raster, Scores};

/// The latest raster to score: a newer one replaces one not yet taken.
static REQUEST: Signal<CriticalSectionRawMutex, Raster> = Signal::new();
/// The last raster scored, and its scores.
static RESULT: Mutex<CriticalSectionRawMutex, RefCell<Option<(Raster, Scores)>>> =
    Mutex::new(RefCell::new(None));
/// Set from [`request`] until [`run`] has nothing left to score.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Asks [`run`] to score `raster`, dropping any older request.
pub fn request(raster: Raster) {
    BUSY.store(true, Ordering::Release);
    REQUEST.signal(raster);
}

/// Whether [`run`] is still scoring a requested raster.
pub fn is_busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// Scores `raster`: the scores [`run`] left if they are its, else computed.
pub fn classify(raster: &Raster) -> Scores {
    let ready = RESULT.lock(|result| {
        result
            .borrow()
            .as_ref()
            .filter(|(scored, _)| scored == raster)
            .map(|&(_, scores)| scores)
    });
    #[cfg(feature = "ink-bench")]
    log::info!(target: "ink", "character scored {}", if ready.is_some() { "ahead" } else { "on the loop" });
    ready.unwrap_or_else(|| theo_ink::classify(raster))
}

/// Scores each requested raster, one step per executor pass.
#[embassy_executor::task]
pub async fn run() -> ! {
    loop {
        let raster = REQUEST.wait().await;
        let mut job = Classification::new(&raster);
        let scores = loop {
            if let Some(scores) = job.step() {
                break Some(scores);
            }
            yield_now().await;
            // A newer raster supersedes this one.
            if REQUEST.signaled() {
                break None;
            }
        };
        if let Some(scores) = scores {
            RESULT.lock(|result| *result.borrow_mut() = Some((raster, scores)));
        }
        // Cleared first: a request landing now sets it again.
        BUSY.store(false, Ordering::Release);
        if REQUEST.signaled() {
            BUSY.store(true, Ordering::Release);
        }
    }
}
