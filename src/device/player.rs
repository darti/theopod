//! Podcast player on core1 (t-202, ADR-0026).
//!
//! Runs in core1's thread-mode executor next to the SD owner. On
//! [`request`]`(Play)` it leases an episode (`PlayStart`), parses its MP4
//! index through `ReadAudio` requests, decodes AAC access units with
//! [`AacDecoder`] into the PCM ring, which [`audio_out::feed`] drains to I2S.
//! On a stop or at the end it saves the position (`PlayStop`, an AAC frame
//! index), marks a finished episode read (ADR-0055) and releases the
//! lease. The codec is mono: both slots carry `(L + R) / 2`. Large buffers
//! live in PSRAM, never on core1's stack.

use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use allocator_api2::boxed::Box;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Instant, Timer};
use esp_alloc::ExternalMemory;
use esp_hal::xtensa_lx::timer::get_cycle_count;
use theo_audio::{Format, Frame, Frames, Producer, Source, Track};
use theo_podcasts::{
    catalogue::{EpisodeId, SubscriptionId},
    media::AUDIO_CHUNK,
    runtime::{Command, Reply},
};

use super::{
    aac::{AacDecoder, PCM_SAMPLES},
    audio_out, storage,
};

/// PCM ring capacity in stereo frames: 2 s at 48 kHz (384 KB, PSRAM).
pub const RING_FRAMES: usize = 96_000;
/// Decoded lead the ring holds before the speaker starts.
const LEAD: Duration = Duration::from_millis(500);
/// Pause while the ring is full.
const FULL_PAUSE: Duration = Duration::from_millis(20);
/// Bound on the final drain after the last frame.
const DRAIN: Duration = Duration::from_secs(3);
/// Index page per sample table (`Frames`).
const PAGE: usize = 4096;

/// What the serial console and the UI ask the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Play this episode, or the first downloaded one.
    Play(Option<EpisodeId>),
    /// Play this paused episode `shift_s` seconds from where it stopped
    /// (seeks while paused, t-277), showing `position_s` of `duration_s`
    /// until its first frame decodes.
    Resume {
        id: EpisodeId,
        shift_s: i32,
        position_s: u32,
        duration_s: u32,
    },
    /// Stop and save the position.
    Stop,
}

static REQUEST: Signal<CriticalSectionRawMutex, Request> = Signal::new();

/// Hands `request` to the player; a newer request replaces a pending one.
pub fn request(request: Request) {
    REQUEST.signal(request);
}

/// Seconds to jump from what is heard, summed until the decoder takes them.
/// Apart from [`REQUEST`] so a seek never replaces a pending stop or play.
static SEEK: AtomicI32 = AtomicI32::new(0);

/// Jumps `seconds` from what is heard in the playing episode, by restarting
/// it there (t-269). Taps add up; dropped when nothing plays.
pub fn seek_by(seconds: i32) {
    SEEK.fetch_add(seconds, Ordering::AcqRel);
}

/// Seconds a resume still has to jump, applied once the rate is known.
/// A stop keeps them for the next resume, so a pause right after a resume
/// loses no seek; a play drops them.
static SHIFT_S: AtomicI32 = AtomicI32::new(0);

/// The episode playing or being opened; 0 when none (ids start at 1).
/// No 64-bit atomics on Xtensa: an id past `u32::MAX` reads as none.
static EPISODE: AtomicU32 = AtomicU32::new(0);
/// Show of [`EPISODE`], 0 with it (t-378).
static SHOW: AtomicU32 = AtomicU32::new(0);
/// Seconds heard so far in [`EPISODE`].
static POSITION_S: AtomicU32 = AtomicU32::new(0);
/// Length of [`EPISODE`] in seconds; 0 until its first frame decodes.
static DURATION_S: AtomicU32 = AtomicU32::new(0);

/// What the player is doing, for the UI (t-269).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// The episode playing, or being opened or restarted after a seek.
    pub episode: Option<EpisodeId>,
    /// Its show, even when the UI never listed the episode (t-378).
    pub show: Option<SubscriptionId>,
    pub position_s: u32,
    pub duration_s: u32,
}

/// The player's current [`Status`].
pub fn status() -> Status {
    // `publish` stores the show, then the episode: an episode unchanged
    // across the show's load names that show (one retry, then as read).
    let mut id = EPISODE.load(Ordering::Acquire);
    let mut show = SHOW.load(Ordering::Acquire);
    let again = EPISODE.load(Ordering::Acquire);
    if again != id {
        id = again;
        show = SHOW.load(Ordering::Acquire);
    }
    Status {
        episode: (id != 0).then_some(EpisodeId(u64::from(id))),
        show: (id != 0 && show != 0).then_some(SubscriptionId(u64::from(show))),
        position_s: POSITION_S.load(Ordering::Relaxed),
        duration_s: DURATION_S.load(Ordering::Relaxed),
    }
}

fn publish(episode: Option<(EpisodeId, SubscriptionId)>, position_s: u32, duration_s: u32) {
    if episode.is_none() {
        // A seek asked of nothing playing is void.
        SEEK.store(0, Ordering::Release);
    }
    POSITION_S.store(position_s, Ordering::Relaxed);
    DURATION_S.store(duration_s, Ordering::Relaxed);
    let (id, show) = episode.map_or((0, 0), |(id, show)| {
        (
            u32::try_from(id.0).unwrap_or(0),
            u32::try_from(show.0).unwrap_or(0),
        )
    });
    // The show first: a reader that sees the new episode sees its show. An
    // id past `u32::MAX` reads as none, like the episode's.
    SHOW.store(show, Ordering::Release);
    EPISODE.store(id, Ordering::Release);
}

/// Seconds in `frames` AAC frames of `per_frame` samples at `rate` Hz.
fn seconds(frames: u64, per_frame: usize, rate: u32) -> u32 {
    if rate == 0 {
        return 0;
    }
    u32::try_from(frames * per_frame as u64 / u64::from(rate)).unwrap_or(u32::MAX)
}

/// PSRAM working set of one playback, zero-initialized in place.
struct Buffers {
    pcm: [i16; PCM_SAMPLES],
    mono: [u32; PCM_SAMPLES / 2],
    stsz: [u8; PAGE],
    stsc: [u8; PAGE],
    stco: [u8; PAGE],
    /// Contiguous file bytes holding the next access units.
    window: [u8; AUDIO_CHUNK],
}

/// Byte source over `ReadAudio` requests for the leased episode.
struct Sd {
    id: EpisodeId,
    requests: u32,
    slowest: Duration,
}

impl Source for Sd {
    type Error = ();

    async fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, ()> {
        let mut done = 0;
        while done < buf.len() {
            let max = (buf.len() - done).min(AUDIO_CHUNK) as u32;
            let start = Instant::now();
            let reply = storage::command(Command::ReadAudio {
                id: self.id,
                offset: offset + done as u64,
                max,
            })
            .await?;
            self.requests += 1;
            self.slowest = self.slowest.max(start.elapsed());
            let Reply::Audio(chunk) = reply else {
                return Err(());
            };
            if chunk.is_empty() {
                break;
            }
            let n = chunk.len().min(buf.len() - done);
            buf[done..done + n].copy_from_slice(&chunk[..n]);
            done += n;
        }
        Ok(done)
    }
}

/// File bytes `[start, start + len)` cached in `Buffers::window`.
#[derive(Default)]
struct Window {
    start: u64,
    len: usize,
}

impl Window {
    /// The bytes of `frame`, refilling the window from its offset if needed.
    async fn frame<'b>(
        &mut self,
        sd: &mut Sd,
        window: &'b mut [u8; AUDIO_CHUNK],
        frame: &Frame,
    ) -> Result<&'b [u8], ()> {
        let size = frame.size as usize;
        if size > window.len() {
            return Err(());
        }
        let end = self.start + self.len as u64;
        if frame.offset < self.start || frame.offset + size as u64 > end {
            self.len = sd.read_at(frame.offset, window).await?;
            self.start = frame.offset;
            if self.len < size {
                return Err(());
            }
        }
        let at = (frame.offset - self.start) as usize;
        Ok(&window[at..at + size])
    }
}

/// Consecutive undecodable frames after which the episode is abandoned.
const MAX_BAD_FRAMES: u32 = 64;

/// Cap on [`serve`]'s future, in PSRAM: the decoder loop keeps its
/// `Frames`, `Track` and request state inline.
const FUTURE_BYTES: usize = 32 * 1024;

/// Serves [`request`] forever; the future lives in PSRAM (t-121).
#[embassy_executor::task]
pub async fn run(producer: Producer) {
    match theo_storage::future::try_pin_in(move || serve(producer), &ExternalMemory, FUTURE_BYTES) {
        Ok(future) => future.await,
        Err(_) => {
            log::warn!("player offline: PSRAM future allocation failed (cap {FUTURE_BYTES} B)")
        }
    }
}

async fn serve(mut producer: Producer) {
    let mut next = None;
    loop {
        let request = match next.take() {
            Some(request) => request,
            None => REQUEST.wait().await,
        };
        let (id, shown) = match request {
            Request::Play(id) => {
                SHIFT_S.store(0, Ordering::Release);
                (id, (0, 0))
            }
            Request::Resume {
                id,
                shift_s,
                position_s,
                duration_s,
            } => {
                // The closure always returns `Some`, so this never fails.
                let _ = SHIFT_S.fetch_update(Ordering::AcqRel, Ordering::Acquire, |left| {
                    Some(left.saturating_add(shift_s))
                });
                (Some(id), (position_s, duration_s))
            }
            Request::Stop => {
                log::info!("player: nothing playing");
                publish(None, 0, 0);
                continue;
            }
        };
        let Ok(mut buffers) = Box::<Buffers, _>::try_new_uninit_in(&ExternalMemory) else {
            log::error!("player: no PSRAM for buffers");
            publish(None, 0, 0);
            continue;
        };
        // SAFETY: Buffers holds only integer arrays, for which all-zero bytes
        // are valid, so zeroing initializes it fully.
        let mut buffers = unsafe {
            buffers.as_mut_ptr().write_bytes(0, 1);
            buffers.assume_init()
        };
        next = play(id, shown, &mut producer, &mut buffers).await;
        if next.is_none() {
            publish(None, 0, 0);
        }
    }
}

/// Plays one episode from its saved position shifted by [`SHIFT_S`],
/// showing `shown` (position, duration) until it decodes; returns a request
/// that arrived meanwhile, to serve next.
async fn play(
    id: Option<EpisodeId>,
    (position_s, duration_s): (u32, u32),
    producer: &mut Producer,
    buffers: &mut Buffers,
) -> Option<Request> {
    let (id, show, len, position) = match storage::command(Command::PlayStart(id)).await {
        Ok(Reply::Playing {
            id,
            show,
            len,
            position,
        }) => (id, show, len, position),
        Ok(Reply::NothingToPlay) => {
            log::warn!("player: no downloaded episode");
            return None;
        }
        other => {
            log::warn!("player: PlayStart refused: {:?}", other.map(|r| r.name()));
            return None;
        }
    };
    // Keep the status of a seek's restart: same episode, same place.
    if u64::from(EPISODE.load(Ordering::Acquire)) != id.0 {
        publish(Some((id, show)), position_s, duration_s);
    }
    let mut sd = Sd {
        id,
        requests: 0,
        slowest: Duration::from_ticks(0),
    };
    log::info!("player: episode {} ({len} B) from frame {position}", id.0);
    let mut outcome = Outcome::default();
    let next = match open(&mut sd, len, buffers).await {
        Ok(track) => decode(&mut sd, &track, position, producer, buffers, &mut outcome).await,
        Err(why) => {
            log::warn!("player: episode {} not playable: {why}", id.0);
            None
        }
    };
    let saved = outcome.seek_to.or(outcome.position).unwrap_or(position);
    match storage::command(Command::PlayStop {
        id,
        position: saved,
        finished: outcome.finished,
    })
    .await
    {
        Ok(Reply::Done) => {}
        _ => log::warn!("player: position {saved} (or read mark) not saved"),
    }
    log::info!(
        "player: stopped at frame {saved}; {} requests, slowest {} ms",
        sd.requests,
        sd.slowest.as_millis()
    );
    next
}

/// Where and how a playback ended.
#[derive(Default)]
struct Outcome {
    /// The frame to resume from, once decoding started.
    position: Option<u64>,
    /// The frame a seek restarts from: saved instead of `position`.
    seek_to: Option<u64>,
    /// The end was heard: the episode is rewound and marked read (t-388).
    finished: bool,
}

/// Sniffs and parses the episode's MP4 index.
async fn open(sd: &mut Sd, len: u64, buffers: &mut Buffers) -> Result<Track, &'static str> {
    let head = &mut buffers.window[..64];
    let read = sd.read_at(0, head).await.map_err(|_| "read failed")?;
    match theo_audio::sniff(&head[..read]) {
        Format::Mp4 => {}
        Format::Mp3 => return Err("MP3 is not supported yet"),
        Format::Unknown => return Err("unknown format"),
    }
    theo_audio::open(sd, len)
        .await
        .map_err(|error| match error {
            theo_audio::Error::Source(()) => "read failed",
            theo_audio::Error::Malformed => "malformed MP4",
            theo_audio::Error::Unsupported => "no AAC track",
        })
}

/// Decode-loop counters for the log.
#[derive(Default)]
struct Load {
    frames: u64,
    cycles: u64,
    slowest: u32,
    errors: u32,
}

async fn decode(
    sd: &mut Sd,
    track: &Track,
    position: u64,
    producer: &mut Producer,
    buffers: &mut Buffers,
    outcome: &mut Outcome,
) -> Option<Request> {
    let Buffers {
        pcm,
        mono,
        stsz,
        stsc,
        stco,
        window,
    } = buffers;
    let mut decoder = match AacDecoder::new(&track.asc[..usize::from(track.asc_len)]) {
        Ok(decoder) => decoder,
        Err(error) => {
            log::warn!("player: decoder: {error:?}");
            return None;
        }
    };
    let mut frames = Frames::new(track, stsz, stsc, stco);
    let start = u32::try_from(position).unwrap_or(0).min(track.samples);
    if frames.seek(sd, start).await.is_err() {
        log::warn!("player: seek to frame {start} failed");
        return None;
    }
    let mut cache = Window::default();
    let mut load = Load::default();
    let mut rate = 0u32;
    let mut per_frame = 0usize;
    let mut started = false;
    let mut index = u64::from(start);
    let mut next = None;
    let mut failures = 0u32;
    let duration = |per_frame, rate| seconds(u64::from(track.samples), per_frame, rate);
    loop {
        if let Some(request) = REQUEST.try_take() {
            next = (request != Request::Stop).then_some(request);
            break;
        }
        // `per_frame` is set with `rate`, never 0 once it is.
        if rate != 0 {
            let delta = SEEK
                .swap(0, Ordering::AcqRel)
                .saturating_add(SHIFT_S.swap(0, Ordering::AcqRel));
            if delta != 0 {
                let heard = index.saturating_sub(queued(producer).div_ceil(per_frame) as u64);
                let shift = i64::from(delta) * i64::from(rate) / per_frame as i64;
                let last = u64::from(track.samples.saturating_sub(1));
                let target = heard.saturating_add_signed(shift).min(last);
                outcome.seek_to = Some(target);
                POSITION_S.store(seconds(target, per_frame, rate), Ordering::Relaxed);
                next = Some(Request::Play(Some(sd.id)));
                break;
            }
        }
        if started && audio_out::failed() {
            log::warn!("player: output failed, stopping");
            break;
        }
        if per_frame != 0 && producer.free() < per_frame {
            if !started {
                started = audio_out::start(rate).await;
                if !started {
                    break;
                }
            }
            Timer::after(FULL_PAUSE).await;
            continue;
        }
        let frame = match frames.next(sd).await {
            Ok(Some(frame)) => frame,
            Ok(None) => {
                log::info!("player: end of episode");
                if !started && rate != 0 {
                    started = audio_out::start(rate).await;
                }
                // Heard to the end: rewind and mark read (t-388). Without
                // output nothing was heard, so the position stays.
                if started {
                    drain(producer).await;
                    index = 0;
                    outcome.finished = true;
                }
                break;
            }
            Err(_) => {
                log::warn!("player: frame index read failed at {index}");
                break;
            }
        };
        let Ok(bytes) = cache.frame(sd, window, &frame).await else {
            log::warn!("player: frame {} read failed", frame.index);
            break;
        };
        let begin = get_cycle_count();
        let decoded = decoder.decode(bytes, pcm);
        let cycles = get_cycle_count().wrapping_sub(begin);
        index = u64::from(frame.index) + 1;
        let output = match decoded {
            Ok(output) => output,
            Err(error) => {
                load.errors += 1;
                failures += 1;
                log::trace!("player: frame {} skipped: {error:?}", frame.index);
                // Regression (t-202): this path skipped the yield, so a run of
                // bad frames from cached pages starved the SD owner on core1.
                if failures >= MAX_BAD_FRAMES {
                    log::warn!("player: {failures} undecodable frames in a row, stopping");
                    break;
                }
                embassy_futures::yield_now().await;
                continue;
            }
        };
        if output.frames == 0 {
            // Nothing to hear, and `per_frame` must not be 0 (it divides).
            embassy_futures::yield_now().await;
            continue;
        }
        failures = 0;
        load.frames += 1;
        load.cycles += u64::from(cycles);
        load.slowest = load.slowest.max(cycles);
        if rate == 0 {
            rate = output.rate;
            per_frame = output.frames;
            DURATION_S.store(duration(per_frame, rate), Ordering::Relaxed);
            log::info!(
                "player: AAC {} Hz, {} samples per frame, {} ch",
                rate,
                per_frame,
                track.channels
            );
        }
        for (out, pair) in mono.iter_mut().zip(pcm.chunks_exact(2)).take(output.frames) {
            let sample = ((i32::from(pair[0]) + i32::from(pair[1])) / 2) as i16 as u16;
            *out = u32::from(sample) | u32::from(sample) << 16;
        }
        let pushed = producer.push(&mono[..output.frames]);
        if pushed < output.frames {
            // The frame size grew after the first frame (SBR switched on).
            log::warn!(
                "player: frame {} cut to {pushed} of {} samples",
                frame.index,
                output.frames
            );
        }
        // A shift still to apply restarts next turn: keep the shown position
        // (the resume's) rather than flash the unshifted one.
        if SHIFT_S.load(Ordering::Acquire) == 0 {
            let heard = index.saturating_sub(queued(producer).div_ceil(per_frame) as u64);
            POSITION_S.store(seconds(heard, per_frame, rate), Ordering::Relaxed);
        }
        if !started && queued(producer) as u64 * 1000 >= u64::from(rate) * LEAD.as_millis() {
            started = audio_out::start(rate).await;
            if !started {
                break;
            }
        }
        embassy_futures::yield_now().await;
    }
    // Frames still in the ring were decoded but not heard.
    let backlog = if per_frame == 0 {
        0
    } else {
        queued(producer).div_ceil(per_frame) as u64
    };
    if started {
        let stats = audio_out::stats();
        audio_out::stop().await;
        log::info!(
            "player: {} underruns ({} B silence), {} B played",
            stats.underruns,
            stats.underrun_bytes,
            stats.played_bytes
        );
    }
    producer.clear_request();
    outcome.position = Some(if index == 0 {
        0
    } else {
        index.saturating_sub(backlog)
    });
    if load.frames != 0 && rate != 0 {
        let per_second = u64::from(rate) / per_frame as u64;
        let average = load.cycles / load.frames;
        log::info!(
            "player: {} frames decoded ({} errors), {} cycles avg, {} max; {} MHz of 240 for real time",
            load.frames,
            load.errors,
            average,
            load.slowest,
            average * per_second / 1_000_000
        );
    }
    next
}

/// Frames waiting in the ring.
fn queued(producer: &Producer) -> usize {
    RING_FRAMES.saturating_sub(producer.free())
}

/// Waits, bounded, for the feeder to play what the ring holds.
async fn drain(producer: &Producer) {
    let deadline = Instant::now() + DRAIN;
    while queued(producer) != 0 && Instant::now() < deadline {
        Timer::after(FULL_PAUSE).await;
    }
}

/// On core1: starts the feeder on the PCM ring; the player's half, or
/// `None` (logged) when the ring or the audio peripherals are missing.
pub fn start_core1() -> Option<Producer> {
    let Some((producer, consumer)) = ring() else {
        log::warn!("player offline: no PSRAM for the PCM ring");
        return None;
    };
    if !audio_out::start_feeder(consumer) {
        log::warn!("player offline: audio peripherals missing");
        return None;
    }
    Some(producer)
}

/// Splits the ring over `RING_FRAMES` of PSRAM, once per boot.
fn ring() -> Option<(Producer, theo_audio::Consumer)> {
    static RING: theo_audio::PcmRing = theo_audio::PcmRing::new();
    let storage = Box::<[u32], _>::try_new_zeroed_slice_in(RING_FRAMES, &ExternalMemory).ok()?;
    // SAFETY: zero is a valid u32.
    let storage = unsafe { storage.assume_init() };
    RING.split(Box::leak(storage))
}
