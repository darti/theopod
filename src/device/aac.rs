//! AAC decoder for the podcast player (t-200, ADR-0026, ADR-0028).
//!
//! Wraps the opencore-aacdec shim (`tools/audio-bench/shim/theo_opencore.cpp`).
//! The shim keeps its external structure in a static, so only one
//! [`AacDecoder`] may exist at a time; [`AacDecoder::new`] enforces it. The
//! 108 KB decoder state lives in PSRAM, never on a stack (t-121).

use core::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use allocator_api2::vec::Vec;
use esp_alloc::ExternalMemory;

/// PCM samples one decode call may write: 2048 core plus 2048 SBR (shim).
pub const PCM_SAMPLES: usize = 4096;

unsafe extern "C" {
    fn theo_opencore_size() -> u32;
    fn theo_opencore_init(mem: *mut c_void, asc: *const u8, asc_len: i32) -> i32;
    fn theo_opencore_decode(
        mem: *mut c_void,
        frame: *const u8,
        len: i32,
        pcm: *mut i16,
        used: *mut i32,
    ) -> i32;
    fn theo_opencore_output(samples: *mut i32, channels: *mut i32, rate: *mut i32);
}

/// Set while an [`AacDecoder`] exists: the shim state is a single static.
static IN_USE: AtomicBool = AtomicBool::new(false);

/// Why the decoder could not be built or a frame not decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AacError {
    /// Another decoder is alive.
    Busy,
    /// PSRAM could not hold the decoder state.
    NoMemory,
    /// The AudioSpecificConfig was rejected (decoder error code).
    Config(i32),
    /// The access unit was rejected (decoder error code).
    Frame(i32),
}

/// One decoded access unit, interleaved stereo in the caller's buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output {
    /// Samples per channel (1024, or 2048 when SBR doubled the rate).
    pub frames: usize,
    /// Output channels (always 2: the shim asks for stereo).
    pub channels: usize,
    /// Output sample rate in Hz.
    pub rate: u32,
}

/// The single AAC decoder, its state in PSRAM.
pub struct AacDecoder {
    /// `u64` words: the C state holds ints and pointers, and a byte `Vec`
    /// promises no alignment.
    state: Vec<u64, &'static ExternalMemory>,
}

impl AacDecoder {
    /// Builds the decoder for `asc`, the track's AudioSpecificConfig.
    pub fn new(asc: &[u8]) -> Result<Self, AacError> {
        if IN_USE.swap(true, Ordering::Acquire) {
            return Err(AacError::Busy);
        }
        // From here `Drop` releases IN_USE on every error path.
        let mut decoder = Self {
            state: Vec::new_in(&ExternalMemory),
        };
        // SAFETY: plain C function without arguments.
        let words = (unsafe { theo_opencore_size() } as usize).div_ceil(8);
        decoder
            .state
            .try_reserve_exact(words)
            .map_err(|_| AacError::NoMemory)?;
        decoder.state.resize(words, 0);
        let len = i32::try_from(asc.len()).map_err(|_| AacError::Config(-1))?;
        // SAFETY: `state` holds at least the bytes the decoder asked for,
        // 8-byte aligned, and lives as long as `decoder`; IN_USE makes this
        // the only user of the shim's static; `asc` is read during the call
        // only.
        let err =
            unsafe { theo_opencore_init(decoder.state.as_mut_ptr().cast(), asc.as_ptr(), len) };
        if err != 0 {
            return Err(AacError::Config(err));
        }
        Ok(decoder)
    }

    /// Decodes one raw access unit into `pcm` (interleaved stereo i16).
    pub fn decode(
        &mut self,
        frame: &[u8],
        pcm: &mut [i16; PCM_SAMPLES],
    ) -> Result<Output, AacError> {
        let len = i32::try_from(frame.len()).map_err(|_| AacError::Frame(-1))?;
        let mut used = 0;
        // SAFETY: the state was initialized by `new`; `frame` is read and
        // `pcm` (the 4096 samples the shim writes at most) written during the
        // call only; IN_USE makes `self` the shim's only user.
        let err = unsafe {
            theo_opencore_decode(
                self.state.as_mut_ptr().cast(),
                frame.as_ptr(),
                len,
                pcm.as_mut_ptr(),
                &mut used,
            )
        };
        if err != 0 {
            return Err(AacError::Frame(err));
        }
        let (mut samples, mut channels, mut rate) = (0, 0, 0);
        // SAFETY: writes three ints read from the shim's static.
        unsafe { theo_opencore_output(&mut samples, &mut channels, &mut rate) };
        let frames = usize::try_from(samples).unwrap_or(0);
        let channels = usize::try_from(channels).unwrap_or(0);
        if frames == 0 || channels == 0 || frames * channels > PCM_SAMPLES {
            return Err(AacError::Frame(-2));
        }
        Ok(Output {
            frames,
            channels,
            rate: u32::try_from(rate).unwrap_or(0),
        })
    }
}

impl Drop for AacDecoder {
    fn drop(&mut self) {
        IN_USE.store(false, Ordering::Release);
    }
}
