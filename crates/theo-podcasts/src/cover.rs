//! Show covers (ADR-0045): bounds shared by the fetch, decode and store steps.
//!
//! A cover is fetched as a JPEG of at most [`COVER_MAX_JPEG`] bytes, decoded
//! with `zune-jpeg` and scaled to [`COVER_SIDE`] square RGB565, stored in
//! [`COVER_CHUNKS`] catalogue rows of at most [`COVER_CHUNK`] bytes.

use allocator_api2::alloc::{Allocator, Global};
use allocator_api2::boxed::Box;
use allocator_api2::vec::Vec as AllocVec;
use core::mem::MaybeUninit;
use heapless::String;

use crate::catalogue::SubscriptionId;
use crate::worker::Error;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Side of the stored cover, in pixels.
pub const COVER_SIDE: usize = 96;
/// Bytes of a stored cover: `COVER_SIDE` squared RGB565 pixels.
pub const COVER_BYTES: usize = COVER_SIDE * COVER_SIDE * 2;
/// Largest catalogue row of cover pixels, in bytes.
pub const COVER_CHUNK: usize = 4096;
/// Catalogue rows per cover.
pub const COVER_CHUNKS: usize = COVER_BYTES.div_ceil(COVER_CHUNK);
/// Longest cover URL kept, in bytes; longer ones are dropped.
pub const COVER_URL_BYTES: usize = 256;
/// Largest JPEG body downloaded, in bytes.
pub const COVER_MAX_JPEG: usize = 64 * 1024;
/// Largest decoded width or height accepted, in pixels: above the 200x200
/// preset fetched, below the 568x568 one, whose decode time on core0 is
/// unmeasured against the input-stall watch (ADR-0045).
pub const COVER_MAX_SIDE: usize = 320;

/// Largest decoder state allowed (ADR-0045). The decoder is boxed in PSRAM,
/// never on a stack nor in the network future. This also makes every build
/// (firmware included) type-check `zune-jpeg` for its target.
pub const COVER_DECODER_BUDGET: usize = 32 * 1024;
const _: () = assert!(
    core::mem::size_of::<zune_jpeg::JpegDecoder<zune_jpeg::zune_core::bytestream::ZCursor<&[u8]>>>(
    ) <= COVER_DECODER_BUDGET
);

/// Cover URL to fetch: `https` only, with the feed's 568x568 size
/// (`preset=568x568`, or the `/568x568?` path segment of `/sapik/images/`
/// URLs) rewritten to 200x200 (a 96x96 cover needs no more). Any other URL
/// is kept as is; `None` when not `https` or longer than [`COVER_URL_BYTES`].
pub fn fetch_url(url: &str) -> Option<String<COVER_URL_BYTES>> {
    const SIZES: [(&str, &str); 2] = [
        ("preset=568x568", "preset=200x200"),
        ("/568x568?", "/200x200?"),
    ];
    if !url.starts_with("https://") {
        return None;
    }
    let mut out = String::new();
    match SIZES
        .iter()
        .find_map(|(from, to)| Some((url.split_once(from)?, to)))
    {
        Some(((head, tail), to)) => {
            out.push_str(head).ok()?;
            out.push_str(to).ok()?;
            out.push_str(tail).ok()?;
        }
        None => out.push_str(url).ok()?,
    }
    Some(out)
}

/// Why a cover could not be decoded.
#[derive(Debug, PartialEq)]
pub enum CoverError {
    /// Not a JPEG this decoder reads, or truncated or corrupt.
    Format,
    /// Wider or taller than [`COVER_MAX_SIDE`].
    TooLarge,
    /// The allocator refused the decoder or the pixels.
    Memory,
}

/// A decoded cover: exactly [`COVER_BYTES`] of little-endian RGB565, row by
/// row.
#[derive(Debug)]
pub struct CoverPixels<A: Allocator = Global>(pub AllocVec<u8, A>);

/// Expands one stored pixel (little-endian RGB565) to 8-bit `[r, g, b]`,
/// replicating the high bits so white stays white.
#[must_use]
pub fn rgb565_to_rgb8(pixel: [u8; 2]) -> [u8; 3] {
    let v = u16::from_le_bytes(pixel);
    let expand = |value: u16, bits: u32| {
        let wide = u32::from(value) << (8 - bits) | u32::from(value) >> (2 * bits - 8);
        u8::try_from(wide).unwrap_or(u8::MAX)
    };
    [
        expand(v >> 11, 5),
        expand((v >> 5) & 0x3f, 6),
        expand(v & 0x1f, 5),
    ]
}

/// Whether a failed cover ends the fetch pass rather than moving on to the
/// next show (ADR-0045). Transport errors (DNS, connect, timeouts, a
/// `Retry` status) would repeat for every show, each costing up to its
/// deadline while the sync status stays busy; `Stopped` must propagate. A
/// per-cover error (status, policy, size, decode, storage) moves on.
#[must_use]
pub fn cover_error_ends_pass(error: Error) -> bool {
    matches!(error, Error::Network | Error::Retry(_) | Error::Stopped)
}

/// What the last cover read for the playing show found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoverRead {
    /// The show asked for.
    pub show: Option<SubscriptionId>,
    /// A cover came back (or no show was asked for, so nothing to find).
    pub found: bool,
}

/// Whether the mirror reads the cover of `wanted` now: at once for a show
/// not read yet, never again once found, and a missing cover only after
/// `retry` (the fetch pass may store it later, t-265).
#[must_use]
pub fn cover_read_due(
    wanted: Option<SubscriptionId>,
    last: Option<CoverRead>,
    since_last: core::time::Duration,
    retry: core::time::Duration,
) -> bool {
    match last {
        Some(read) if read.show == wanted => !read.found && since_last >= retry,
        _ => true,
    }
}

/// Decodes `jpeg` (baseline or progressive) to a [`COVER_SIDE`] square
/// RGB565 bitmap. The header is checked first: an image over
/// [`COVER_MAX_SIDE`] is refused before any pixel is decoded. A non-square
/// source is scaled to the square. The decoder state is allocated in `alloc`
/// (PSRAM on the board) and built through that pointer by `write_decoder`;
/// whether it is constructed in place or on the stack and then copied
/// depends on codegen, and `just frame-check` guards the frames. Not
/// inlined: its frame stays off the callers' frames (the network task's
/// state machine, t-265).
#[inline(never)]
pub fn decode<A: Allocator + Clone>(jpeg: &[u8], alloc: A) -> Result<CoverPixels<A>, CoverError> {
    let mut slot =
        Box::<Decoder<'_>, A>::try_new_uninit_in(alloc.clone()).map_err(|_| CoverError::Memory)?;
    write_decoder(&mut slot, jpeg);
    // SAFETY: `write_decoder` initialised the whole value through `slot`.
    let mut decoder = unsafe { slot.assume_init() };
    decoder.decode_headers().map_err(|_| CoverError::Format)?;
    let (width, height) = decoder.dimensions().ok_or(CoverError::Format)?;
    if width > COVER_MAX_SIDE || height > COVER_MAX_SIDE {
        return Err(CoverError::TooLarge);
    }
    let rgb = decoder.decode().map_err(|_| CoverError::Format)?;
    // The decoder state is no longer needed: free it before the pixels.
    drop(decoder);
    if width == 0 || height == 0 || rgb.len() != width * height * 3 {
        return Err(CoverError::Format);
    }
    let mut out = AllocVec::new_in(alloc);
    out.try_reserve_exact(COVER_BYTES)
        .map_err(|_| CoverError::Memory)?;
    for oy in 0..COVER_SIDE {
        let (y0, y1) = span(oy, height);
        for ox in 0..COVER_SIDE {
            let (x0, x1) = span(ox, width);
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                let row = &rgb[(y * width + x0) * 3..(y * width + x1) * 3];
                for px in row.as_chunks::<3>().0 {
                    for (acc, &c) in sum.iter_mut().zip(px) {
                        *acc += u32::from(c);
                    }
                }
            }
            let count = u32::try_from((y1 - y0) * (x1 - x0)).map_err(|_| CoverError::Format)?;
            let [r, g, b] = sum.map(|v| u8::try_from(v / count).unwrap_or(u8::MAX));
            let packed = (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3);
            out.extend_from_slice(&packed.to_le_bytes());
        }
    }
    Ok(CoverPixels(out))
}

/// The decoder state, 29 KiB on the board.
type Decoder<'a> = JpegDecoder<ZCursor<&'a [u8]>>;

/// Builds the decoder for `jpeg` in `slot`. Not inlined, so any temporary
/// the construction needs stays in this frame, not the caller's (zune-jpeg
/// has no in-place constructor). Whether the value is written straight
/// through `slot` or built on this stack and copied depends on codegen;
/// `just frame-check` is the guard.
#[inline(never)]
fn write_decoder<'a>(slot: &mut MaybeUninit<Decoder<'a>>, jpeg: &'a [u8]) {
    // Strict: a truncated body is an error, not a grey-filled picture.
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_strict_mode(true);
    slot.write(JpegDecoder::new_with_options(ZCursor::new(jpeg), options));
}

/// Source range `[start, end)` averaged into output index `index` of a
/// [`COVER_SIDE`] axis over `len` source pixels; never empty.
fn span(index: usize, len: usize) -> (usize, usize) {
    let start = (index * len / COVER_SIDE).min(len - 1);
    let end = ((index + 1) * len / COVER_SIDE).clamp(start + 1, len);
    (start, end)
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod cover_tests;
