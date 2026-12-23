//! The panel's tearing-effect line (LCD_TE, GPIO13; t-484, ADR-0069).
//!
//! The CO5300 pulses TE once a refresh, in its vertical blank. A flush
//! started where the scan starts stays behind it: that refresh shows the
//! old frame whole, the next the new one whole, as long as the write lasts
//! under two refreshes (portrait, about 20 ms against 16.7). Started
//! anywhere else, the scan crosses the write: a cut line. The decisions
//! live in [`theo_drivers::scan_sync`], tested on the host.
use embassy_time::{Duration, Instant, with_timeout};
use esp_hal::gpio::Input;
use theo_drivers::{ScanEdge, ScanSync, scan_edge};

/// Longest wait for an edge: a refresh and a half at 60 Hz.
pub const EDGE_TIMEOUT: Duration = Duration::from_millis(25);

/// Waits for the panel's scan to start before a flush.
#[derive(Debug)]
pub struct Tearing {
    pin: Input<'static>,
    /// `None` when no refresh was measured at start-up: flushes never wait.
    sync: Option<ScanSync>,
}

impl Tearing {
    /// Measures the line (period, pulse) and logs it; a silent or noisy
    /// line leaves flushes unsynchronised.
    pub async fn new(mut pin: Input<'static>) -> Self {
        let sync = measure(&mut pin).await.map(ScanSync::new);
        Self { pin, sync }
    }

    /// Returns at the next scan start, or after [`EDGE_TIMEOUT`] (ADR-0009).
    ///
    /// After [`ScanSync::MAX_MISSES`] timeouts in a row the line counts as
    /// silent: this returns at once, and waits again every
    /// [`ScanSync::RETRY_MS`].
    pub async fn scan_start(&mut self) {
        let Some(sync) = &mut self.sync else {
            return;
        };
        let Some(edge) = sync.edge(Instant::now().as_millis()) else {
            return;
        };
        let found = edge_at(&mut self.pin, edge).await.is_some();
        if sync.waited(found, Instant::now().as_millis()) {
            log::warn!(
                "tearing: TE silent {} times in a row, flushes wait again in {} ms",
                ScanSync::MAX_MISSES,
                ScanSync::RETRY_MS,
            );
        }
    }
}

/// Times one period of TE; `None` (logged) when it is not a refresh.
async fn measure(pin: &mut Input<'static>) -> Option<ScanEdge> {
    let times = async {
        let rise = edge_at(pin, ScanEdge::Rising).await?;
        let fall = edge_at(pin, ScanEdge::Falling).await?;
        let next = edge_at(pin, ScanEdge::Rising).await?;
        Some((rise, fall, next))
    };
    let Some((rise, fall, next)) = times.await else {
        log::warn!("tearing: no TE pulse within {EDGE_TIMEOUT:?}, flushes are not synchronised");
        return None;
    };
    let period = next.saturating_duration_since(rise).as_micros();
    let high = fall.saturating_duration_since(rise).as_micros();
    let edge = scan_edge(period, high);
    match edge {
        Some(edge) => log::info!(
            "tearing: TE period {period} us, high {high} us: flushes start on its {edge:?} edge"
        ),
        None => log::warn!(
            "tearing: TE period {period} us, high {high} us is no refresh, flushes are not synchronised"
        ),
    }
    edge
}

/// When the next `edge` came, if within [`EDGE_TIMEOUT`].
async fn edge_at(pin: &mut Input<'static>, edge: ScanEdge) -> Option<Instant> {
    let waited = match edge {
        ScanEdge::Rising => with_timeout(EDGE_TIMEOUT, pin.wait_for_rising_edge()).await,
        ScanEdge::Falling => with_timeout(EDGE_TIMEOUT, pin.wait_for_falling_edge()).await,
    };
    waited.ok().map(|()| Instant::now())
}
