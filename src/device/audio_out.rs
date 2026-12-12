//! Speaker output for the podcast player (t-201, ADR-0026).
//!
//! Two halves, one per core:
//! - [`feed`], on core1 in an interrupt executor (`FROM_CPU_INTR2`), owns
//!   I2S0 and its DMA stream. It always keeps the DMA fed, from the PCM ring
//!   or with silence, so the SD owner and the decoder in core1's thread mode
//!   can block for a second without starving it.
//! - [`control`], on core0, owns the ES8311 on the shared I2C bus and the
//!   NS4150B amplifier enable (GPIO46, active high).
//!
//! Pop-free order (ADR-0026): I2S runs first (MCLK on) with silence, then
//! the codec comes up muted, the amplifier turns on, the DAC unmutes; the
//! stop is the reverse, and the DMA drains with silence before it halts.
//! Wiring from Waveshare's BSP: MCLK GPIO16, BCLK GPIO9, WS GPIO45, DOUT
//! GPIO8.

use core::{
    cell::RefCell,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
};

use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    signal::Signal,
};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_hal::{
    dma::DmaTxStreamBuf,
    dma_tx_stream_buffer,
    gpio::{Level, Output, OutputConfig},
    i2s::master::{Channels, DataFormat, I2s, TdmConfig},
    interrupt::Priority,
    peripherals::{DMA_CH2, FROM_CPU_INTR2, GPIO8, GPIO9, GPIO16, GPIO45, GPIO46, I2S0},
    time::Rate,
};
use theo_audio::{Consumer, attempts};

use super::{
    I2cBus, I2cDevice,
    es8311::{DEFAULT_VOLUME, Es8311},
};

/// DMA descriptor size in bytes.
const DMA_CHUNK: usize = 3072;
/// DMA stream: 4 descriptors of 3 KiB, 64 ms at 48 kHz stereo. It sits in
/// internal RAM, whose rest is core0's main stack: 32 KiB left the network
/// task over its bound (frame-check, t-201).
const DMA_BYTES: usize = 4 * DMA_CHUNK;
// Regression (t-201): `DmaTxStreamBuf::new` refuses fewer than 4
// descriptors, and `dma_tx_stream_buffer!` unwraps that on core1.
const _: () =
    assert!(DMA_BYTES / DMA_CHUNK >= 4 && DMA_CHUNK.is_multiple_of(4) && DMA_CHUNK < 4096);
/// Bound on one codec command (about 25 I2C transfers, 13 ms timeout each).
const CODEC_TIMEOUT: Duration = Duration::from_millis(500);
/// Tries at bringing the codec up: one stall on the shared bus must not
/// end playback (t-325).
const CODEC_ON_ATTEMPTS: u8 = 2;
/// Bound on the feeder's start and silent drain.
const FEED_TIMEOUT: Duration = Duration::from_millis(500);

/// I2S peripherals, used by [`feed`] on core1.
pub struct FeedHw {
    pub i2s: I2S0<'static>,
    pub dma: DMA_CH2<'static>,
    pub mclk: GPIO16<'static>,
    pub bclk: GPIO9<'static>,
    pub ws: GPIO45<'static>,
    pub dout: GPIO8<'static>,
}

/// Codec bus and amplifier enable, used by [`control`] on core0.
pub struct ControlHw {
    pub i2c: &'static I2cBus,
    pub amp: GPIO46<'static>,
}

// SAFETY: stored and taken on core0 only (`Board::init`, then `main`), so
// the async I2C bus reference never crosses to the other core.
unsafe impl Send for ControlHw {}

type Slot<T> = Mutex<CriticalSectionRawMutex, RefCell<Option<T>>>;
static CONTROL_HW: Slot<ControlHw> = Mutex::new(RefCell::new(None));
static FEED_HW: Slot<(FeedHw, FROM_CPU_INTR2<'static>)> = Mutex::new(RefCell::new(None));

/// Keeps the audio peripherals until [`spawn_control`] and [`start_feeder`].
pub fn store(control: ControlHw, feed: FeedHw, interrupt: FROM_CPU_INTR2<'static>) {
    CONTROL_HW.lock(|slot| *slot.borrow_mut() = Some(control));
    FEED_HW.lock(|slot| *slot.borrow_mut() = Some((feed, interrupt)));
}

/// Spawns [`control`] on core0's executor, once.
pub fn spawn_control(spawner: Spawner) {
    if let Some(hw) = CONTROL_HW.lock(|slot| slot.borrow_mut().take()) {
        spawner.spawn(control(hw).expect("audio control once"));
    }
}

/// Starts core1's interrupt executor and [`feed`] on it; call on core1.
///
/// Its interrupt is bound to the calling core, as is the DMA interrupt the
/// feeder enables. Returns `false` when the peripherals are already taken.
pub fn start_feeder(ring: Consumer) -> bool {
    let Some((hw, interrupt)) = FEED_HW.lock(|slot| slot.borrow_mut().take()) else {
        return false;
    };
    static EXECUTOR: static_cell::StaticCell<esp_rtos::embassy::InterruptExecutor<2>> =
        static_cell::StaticCell::new();
    let spawner = EXECUTOR
        .init(esp_rtos::embassy::InterruptExecutor::new(interrupt))
        .start(Priority::Priority1);
    spawner.spawn(feed(hw, ring).expect("audio feeder once"));
    true
}

/// What the player asks the feeder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Feed {
    /// Start I2S at this sample rate (Hz).
    Start(u32),
    /// Drain with silence, then stop I2S.
    Stop,
}

/// What the player asks the codec side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Codec {
    /// Codec up muted, amplifier on, then unmute.
    On,
    /// Mute, then amplifier off.
    Off,
}

static FEED: Signal<CriticalSectionRawMutex, Feed> = Signal::new();
static FEED_DONE: Signal<CriticalSectionRawMutex, bool> = Signal::new();
static CODEC: Signal<CriticalSectionRawMutex, Codec> = Signal::new();
static CODEC_DONE: Signal<CriticalSectionRawMutex, bool> = Signal::new();
/// Playback volume in percent, applied at each [`start`] and live by
/// [`set_volume`] (t-204). Not kept across reboots.
static VOLUME: AtomicU8 = AtomicU8::new(DEFAULT_VOLUME);
/// Wakes [`control`] to apply a new [`VOLUME`] while the codec is on.
static VOLUME_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Bytes pushed with silence while playing because the ring was short.
static UNDERRUN_BYTES: AtomicU32 = AtomicU32::new(0);
/// DMA refills that found the ring short while playing.
static UNDERRUNS: AtomicU32 = AtomicU32::new(0);
/// Bytes of decoded audio handed to the DMA.
static PLAYED_BYTES: AtomicU32 = AtomicU32::new(0);
/// Set once the codec is unmuted: until then the feeder pushes silence and
/// leaves the ring alone, so no decoded audio plays into a muted DAC.
static AUDIBLE: AtomicBool = AtomicBool::new(false);
/// Set by the feeder when the DMA failed while playing; see [`failed`].
static FAILED: AtomicBool = AtomicBool::new(false);

/// Output counters since the last [`start`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// DMA refills that found the PCM ring short.
    pub underruns: u32,
    /// Silent bytes pushed in their place.
    pub underrun_bytes: u32,
    /// Decoded bytes played.
    pub played_bytes: u32,
}

/// True when the DMA failed since the last [`start`]: output has stopped.
pub fn failed() -> bool {
    FAILED.load(Ordering::Acquire)
}

/// Counters since the last [`start`].
pub fn stats() -> Stats {
    Stats {
        underruns: UNDERRUNS.load(Ordering::Relaxed),
        underrun_bytes: UNDERRUN_BYTES.load(Ordering::Relaxed),
        played_bytes: PLAYED_BYTES.load(Ordering::Relaxed),
    }
}

/// Starts I2S at `rate` Hz then brings the codec and amplifier up.
///
/// Call with the PCM ring already holding a lead. The codec gets
/// [`CODEC_ON_ATTEMPTS`] tries; on failure the output is stopped again and
/// `false` returned.
pub async fn start(rate: u32) -> bool {
    UNDERRUNS.store(0, Ordering::Relaxed);
    UNDERRUN_BYTES.store(0, Ordering::Relaxed);
    PLAYED_BYTES.store(0, Ordering::Relaxed);
    AUDIBLE.store(false, Ordering::Release);
    FAILED.store(false, Ordering::Release);
    FEED_DONE.reset();
    FEED.signal(Feed::Start(rate));
    if with_timeout(FEED_TIMEOUT, FEED_DONE.wait()).await != Ok(true) {
        log::error!("audio: I2S did not start at {rate} Hz");
        stop().await;
        return false;
    }
    if !attempts(CODEC_ON_ATTEMPTS, |_| codec(Codec::On)).await {
        log::error!("audio: codec did not come up in {CODEC_ON_ATTEMPTS} attempts");
        stop().await;
        return false;
    }
    AUDIBLE.store(true, Ordering::Release);
    true
}

/// Mutes, turns the amplifier off, drains the DMA with silence and stops.
pub async fn stop() {
    AUDIBLE.store(false, Ordering::Release);
    if !codec(Codec::Off).await {
        log::warn!("audio: codec mute timed out");
    }
    FEED_DONE.reset();
    FEED.signal(Feed::Stop);
    if with_timeout(FEED_TIMEOUT, FEED_DONE.wait()).await.is_err() {
        log::warn!("audio: I2S drain timed out");
    }
}

/// The playback volume in percent.
pub fn volume() -> u8 {
    VOLUME.load(Ordering::Relaxed)
}

/// Sets the playback volume in percent (0 is −95.5 dB, 100 is 0 dB), now if
/// playing and for every later [`start`].
pub fn set_volume(percent: u8) {
    VOLUME.store(percent.min(100), Ordering::Relaxed);
    VOLUME_CHANGED.signal(());
}

async fn codec(command: Codec) -> bool {
    CODEC_DONE.reset();
    CODEC.signal(command);
    with_timeout(CODEC_TIMEOUT * 2, CODEC_DONE.wait()).await == Ok(true)
}

/// Owns the codec and the amplifier on core0; serves [`start`]/[`stop`].
#[embassy_executor::task]
async fn control(hw: ControlHw) {
    let mut codec = Es8311::new(I2cDevice::new(hw.i2c));
    let mut amp = Output::new(hw.amp, Level::Low, OutputConfig::default());
    // The codec has been initialised and not powered down since.
    let mut on = false;
    loop {
        let command = match select(CODEC.wait(), VOLUME_CHANGED.wait()).await {
            Either::First(command) => command,
            Either::Second(()) => {
                if on {
                    let percent = VOLUME.load(Ordering::Relaxed);
                    // One retry: a lost write would leave the codec at the
                    // old level while `VOL` was acknowledged.
                    for attempt in 1..=2 {
                        let result = with_timeout(CODEC_TIMEOUT, codec.set_volume(percent)).await;
                        if matches!(result, Ok(Ok(()))) {
                            break;
                        }
                        log::warn!(
                            "audio: volume {percent} % attempt {attempt} failed: {result:?}"
                        );
                    }
                }
                continue;
            }
        };
        let began = Instant::now();
        let result = with_timeout(CODEC_TIMEOUT, async {
            match command {
                Codec::On => {
                    codec.init(VOLUME.load(Ordering::Relaxed)).await?;
                    amp.set_high();
                    // NS4150B start-up before the first sample.
                    Timer::after_millis(20).await;
                    codec.unmute().await
                }
                Codec::Off => {
                    let muted = codec.mute().await;
                    amp.set_low();
                    muted
                }
            }
        })
        .await;
        let ok = matches!(result, Ok(Ok(())));
        on = ok && matches!(command, Codec::On);
        if !ok {
            amp.set_low();
            log::warn!(
                "audio: codec {command:?} failed after {} ms: {result:?}",
                began.elapsed().as_millis()
            );
        }
        CODEC_DONE.signal(ok);
    }
}

/// Keeps I2S fed on core1, from `ring` or with silence (interrupt executor).
#[embassy_executor::task]
async fn feed(mut hw: FeedHw, mut ring: Consumer) {
    let mut buffer = Some(dma_tx_stream_buffer!(DMA_BYTES, DMA_CHUNK));
    loop {
        let Feed::Start(rate) = FEED.wait().await else {
            FEED_DONE.signal(true);
            continue;
        };
        let Some(stream) = buffer.take() else {
            FEED_DONE.signal(false);
            return;
        };
        // Regression (t-201): `play` used to signal a failed start, then this
        // loop signalled `true` over it, so the player never saw the failure.
        let (stream, started) = play(&mut hw, stream, rate, &mut ring).await;
        buffer = Some(stream);
        ring.clear();
        if started {
            FEED_DONE.signal(true);
        }
    }
}

/// Streams until [`Feed::Stop`], then drains with silence; returns the
/// buffer, left all silent so the next start plays no stale audio, and
/// whether I2S started. A failed start has already signalled `FEED_DONE`.
async fn play(
    hw: &mut FeedHw,
    stream: DmaTxStreamBuf,
    rate: u32,
    ring: &mut Consumer,
) -> (DmaTxStreamBuf, bool) {
    let config = TdmConfig::new_tdm_philips()
        .with_sample_rate(Rate::from_hz(rate))
        .with_data_format(DataFormat::Data16Channel16)
        .with_channels(Channels::STEREO);
    let i2s = match I2s::new(hw.i2s.reborrow(), hw.dma.reborrow(), config) {
        Ok(i2s) => i2s.with_mclk(hw.mclk.reborrow()).into_async(),
        Err(error) => {
            log::error!("audio: I2S config at {rate} Hz: {error:?}");
            FEED_DONE.signal(false);
            return (stream, false);
        }
    };
    let tx = i2s
        .i2s_tx
        .with_bclk(hw.bclk.reborrow())
        .with_ws(hw.ws.reborrow())
        .with_dout(hw.dout.reborrow())
        .build();
    let mut transfer = match tx.write(stream) {
        Ok(transfer) => transfer,
        Err((error, _, stream)) => {
            log::error!("audio: DMA start: {error:?}");
            FEED_DONE.signal(false);
            return (stream, false);
        }
    };
    FEED_DONE.signal(true);
    // Silence pushed since the stop request; the DMA ring holds DMA_BYTES.
    let mut silent: Option<usize> = None;
    while silent.is_none_or(|bytes| bytes < DMA_BYTES) {
        if let Err(error) = transfer.wait_for_available_async().await {
            log::error!("audio: DMA error: {error:?}");
            FAILED.store(true, Ordering::Release);
            break;
        }
        if silent.is_none() && FEED.try_take() == Some(Feed::Stop) {
            silent = Some(0);
        }
        let audible = silent.is_none() && AUDIBLE.load(Ordering::Acquire);
        let pushed = transfer.push_with(|bytes| {
            let audio = if audible {
                ring.pop_bytes(bytes) * 4
            } else {
                0
            };
            bytes[audio..].fill(0);
            if audible {
                PLAYED_BYTES.fetch_add(audio as u32, Ordering::Relaxed);
                if audio < bytes.len() {
                    UNDERRUNS.fetch_add(1, Ordering::Relaxed);
                    UNDERRUN_BYTES.fetch_add((bytes.len() - audio) as u32, Ordering::Relaxed);
                }
            }
            bytes.len()
        });
        if let Some(bytes) = silent.as_mut() {
            *bytes += pushed;
        }
    }
    let (_, stream) = transfer.stop();
    (stream, true)
}
