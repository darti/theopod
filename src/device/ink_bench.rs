//! Handwriting classifier benchmark on core0 (`just ink-bench`, t-399).
//!
//! Runs one [`Classification::step`] per UI pass, as the classifier task
//! does between yields (t-417), so the loop keeps feeding the watchdog and
//! drawing: 20 classifications of each sidecar probe, from 30 s after boot,
//! once Wi-Fi has connected (its start preempts core0 for hundreds of
//! milliseconds, which the cycle counter would charge to a step). Then
//! logs the steps over 10 ms, the longest
//! step, which must stay under 10 ms, the mean and max time per whole
//! classification, whether each argmax matches the host's, and whether the
//! fixed strokes rasterise to the host's hash. Then does nothing.

use esp_hal::xtensa_lx::timer::get_cycle_count;
use theo_ink::bench::{BENCH_HASH, bench_strokes, fnv1a, probes};
use theo_ink::{Classification, Scores, rasterise};

const REPS: u32 = 20;
const CYCLES_PER_US: u32 = 240;
/// Most probes the bench tracks (the first ones of the sidecar).
const MAX_PROBES: usize = 8;
/// Uptime before the first step: boot and Wi-Fi connection are over.
const SETTLE_MS: u64 = 30_000;
/// A step's budget, in microseconds.
const STEP_BUDGET_US: u32 = 10_000;

/// Progress of the bench across UI passes.
pub(crate) struct InkBench {
    call: u32,
    /// The classification in progress, and its time so far.
    job: Option<(Classification, u32)>,
    total_us: u64,
    max_us: u32,
    step_us: u32,
    /// Steps over [`STEP_BUDGET_US`].
    slow_steps: u32,
    argmax: [Option<usize>; MAX_PROBES],
    done: bool,
}

impl InkBench {
    pub(crate) const fn new() -> Self {
        Self {
            call: 0,
            job: None,
            total_us: 0,
            max_us: 0,
            step_us: 0,
            slow_steps: 0,
            argmax: [None; MAX_PROBES],
            done: false,
        }
    }

    /// Runs one classification, or logs the results after the last one.
    pub(crate) fn step(&mut self) {
        if self.done || embassy_time::Instant::now().as_millis() < SETTLE_MS {
            return;
        }
        let count = probes().count().min(MAX_PROBES);
        let index = (self.call / REPS) as usize;
        let Some((raster, _)) = probes().nth(index).filter(|_| index < count) else {
            self.report();
            self.done = true;
            return;
        };
        let (job, spent) = self
            .job
            .get_or_insert_with(|| (Classification::new(&raster), 0));
        let start = get_cycle_count();
        let scores = job.step();
        let us = get_cycle_count().wrapping_sub(start) / CYCLES_PER_US;
        *spent += us;
        self.step_us = self.step_us.max(us);
        if us >= STEP_BUDGET_US {
            self.slow_steps += 1;
            log::warn!("ink-bench: step of {us} us");
        }
        let Some(scores) = scores else { return };
        let spent = *spent;
        self.job = None;
        self.total_us += u64::from(spent);
        self.max_us = self.max_us.max(spent);
        if let Some(slot) = self.argmax.get_mut(index) {
            *slot = Some(argmax(&scores));
        }
        self.call += 1;
    }

    fn report(&self) {
        let mean = self.total_us / u64::from(self.call.max(1));
        log::info!(
            "ink-bench: {} classifications, mean {mean} us, max {} us, longest step {} us, {} step(s) over 10 ms",
            self.call,
            self.max_us,
            self.step_us,
            self.slow_steps
        );
        let mut all = true;
        for (i, (_, expected)) in probes().take(MAX_PROBES).enumerate() {
            let got = self.argmax.get(i).copied().flatten();
            let ok = got == Some(expected);
            all &= ok;
            log::info!(
                "ink-bench: probe {i} argmax {got:?} host {expected} {}",
                verdict(ok)
            );
        }
        let hash = fnv1a(&rasterise(&bench_strokes()));
        let hash_ok = hash == BENCH_HASH;
        log::info!(
            "ink-bench: raster hash {hash:#018x} host {BENCH_HASH:#018x} {}",
            verdict(hash_ok)
        );
        let fast = self.step_us < STEP_BUDGET_US;
        log::info!("ink-bench: longest step < 10 ms {}", verdict(fast));
        log::info!("ink-bench: {}", verdict(all && hash_ok && fast));
    }
}

fn argmax(scores: &Scores) -> usize {
    (0..scores.len())
        .max_by(|a, b| {
            let (x, y) = (scores.get(*a), scores.get(*b));
            x.zip(y)
                .map_or(core::cmp::Ordering::Equal, |(x, y)| x.total_cmp(y))
        })
        .unwrap_or(0)
}

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}
