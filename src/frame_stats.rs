//! Frame and core0 stall timings over serial (`just frame-stats`, t-462).
//!
//! Every [`REPORT_EVERY`] with frames drawn, logs the frame count, the
//! render and flush times, the longest gap between two drawn frames, and
//! the longest delay of a 5 ms core0 timer ([`probe`]): how long another
//! task held core0 in one poll (a TLS record decrypting, for instance).
use core::sync::atomic::{AtomicU32, Ordering};
use embassy_time::{Duration, Instant, Timer};

/// How often the timings are logged.
const REPORT_EVERY: Duration = Duration::from_secs(2);
/// The probe's timer period.
const PROBE_PERIOD: Duration = Duration::from_millis(5);

/// The probe's longest lateness since the last report, in µs.
static STALL_MAX_US: AtomicU32 = AtomicU32::new(0);

/// Frame DMA chunks since the last report: count, bytes, µs spent, and
/// chunks awaited rather than spun on (t-485, ADR-0070).
static DMA_CHUNKS: AtomicU32 = AtomicU32::new(0);
static DMA_BYTES: AtomicU32 = AtomicU32::new(0);
static DMA_US: AtomicU32 = AtomicU32::new(0);
static DMA_OVER: AtomicU32 = AtomicU32::new(0);

/// A frame DMA chunk of `bytes` took `took`, awaits included; `spun`
/// false if it was awaited (past the spin limit, or in its backoff).
pub fn dma(bytes: usize, took: Duration, spun: bool) {
    DMA_CHUNKS.fetch_add(1, Ordering::Relaxed);
    DMA_BYTES.fetch_add(u32::try_from(bytes).unwrap_or(u32::MAX), Ordering::Relaxed);
    DMA_US.fetch_add(
        u32::try_from(took.as_micros()).unwrap_or(u32::MAX),
        Ordering::Relaxed,
    );
    if !spun {
        DMA_OVER.fetch_add(1, Ordering::Relaxed);
    }
}

/// Measures core0 stalls: the lateness of a periodic timer on this
/// executor.
#[embassy_executor::task]
pub async fn probe() {
    loop {
        let due = Instant::now() + PROBE_PERIOD;
        Timer::at(due).await;
        let late = Instant::now().saturating_duration_since(due).as_micros();
        STALL_MAX_US.fetch_max(u32::try_from(late).unwrap_or(u32::MAX), Ordering::Relaxed);
    }
}

/// One duration series: count, sum and maximum, in µs.
#[derive(Default)]
struct Series {
    count: u64,
    sum_us: u64,
    max_us: u64,
}

impl Series {
    fn add(&mut self, duration: Duration) {
        let us = duration.as_micros();
        self.count += 1;
        self.sum_us += us;
        self.max_us = self.max_us.max(us);
    }

    fn avg_ms(&self) -> u64 {
        self.sum_us.checked_div(self.count).unwrap_or(0) / 1000
    }

    fn max_ms(&self) -> u64 {
        self.max_us / 1000
    }
}

/// The UI loop's timings since the last report.
pub struct FrameStats {
    since: Instant,
    last_frame: Option<Instant>,
    render: Series,
    flush: Series,
    gap: Series,
    /// Loop passes, and their time drawing (up to the input wait), waiting
    /// for input or a timer, and dispatching input, in µs.
    passes: u32,
    work_us: u64,
    wait_us: u64,
    input_us: u64,
    /// Touch events dispatched.
    touches: u32,
}

impl FrameStats {
    #[must_use]
    pub fn new() -> Self {
        Self {
            since: Instant::now(),
            last_frame: None,
            render: Series::default(),
            flush: Series::default(),
            gap: Series::default(),
            passes: 0,
            work_us: 0,
            wait_us: 0,
            input_us: 0,
            touches: 0,
        }
    }

    /// A frame started at `start` was rendered in `render`.
    pub fn rendered(&mut self, start: Instant, render: Duration) {
        if let Some(last) = self.last_frame.replace(start) {
            let gap = start.saturating_duration_since(last);
            // A pause between gestures is not a dropped frame.
            if gap < Duration::from_millis(500) {
                self.gap.add(gap);
            }
        }
        self.render.add(render);
    }

    /// The frame's flush took `flush`.
    pub fn flushed(&mut self, flush: Duration) {
        self.flush.add(flush);
    }

    /// A loop pass: `until_input` from its start to the input wait's end,
    /// `waited` of it awaiting, then `input` dispatching `touches` events.
    pub fn pass(&mut self, until_input: Duration, waited: Duration, input: Duration, touches: u32) {
        self.passes += 1;
        let waited = waited.as_micros();
        self.work_us += until_input.as_micros().saturating_sub(waited);
        self.wait_us += waited;
        self.input_us += input.as_micros();
        self.touches += touches;
    }

    /// Logs and restarts once [`REPORT_EVERY`] passed with frames drawn.
    pub fn report(&mut self) {
        if Instant::now().saturating_duration_since(self.since) < REPORT_EVERY {
            return;
        }
        let stall = STALL_MAX_US.swap(0, Ordering::Relaxed) / 1000;
        if self.render.count > 0 {
            log::info!(
                "frame-stats: {} frames, render {}/{} ms, flush {}/{} ms, gap {}/{} ms, core0 stall max {} ms; {} passes: work {} ms, wait {} ms, input {} ms, {} touches",
                self.render.count,
                self.render.avg_ms(),
                self.render.max_ms(),
                self.flush.avg_ms(),
                self.flush.max_ms(),
                self.gap.avg_ms(),
                self.gap.max_ms(),
                stall,
                self.passes,
                self.work_us / 1000,
                self.wait_us / 1000,
                self.input_us / 1000,
                self.touches,
            );
        }
        let chunks = DMA_CHUNKS.swap(0, Ordering::Relaxed);
        let bytes = DMA_BYTES.swap(0, Ordering::Relaxed);
        let dma_us = DMA_US.swap(0, Ordering::Relaxed);
        let over = DMA_OVER.swap(0, Ordering::Relaxed);
        if chunks > 0 {
            // Bytes per µs is MB/s.
            log::info!(
                "frame-stats: dma {chunks} chunks, {} KB in {} ms ({} MB/s), {over} awaited",
                bytes / 1024,
                dma_us / 1000,
                bytes.checked_div(dma_us).unwrap_or(0),
            );
        }
        let last_frame = self.last_frame;
        *self = Self::new();
        self.last_frame = last_frame;
    }
}
