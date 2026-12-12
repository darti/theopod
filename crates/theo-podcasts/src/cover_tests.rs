// Fixtures are synthetic (ImageMagick), never real artwork:
//   magick -size 200x200 gradient:red-blue -interlace JPEG -quality 80 fixtures/cover-progressive-200.jpg
//   magick -size 200x200 gradient:red-blue -interlace none -quality 80 fixtures/cover-baseline-200.jpg
//   magick -size 321x321 gradient:red-blue -interlace JPEG -quality 80 fixtures/cover-too-large.jpg
//   magick -size 320x320 gradient:red-blue -interlace JPEG -quality 80 fixtures/cover-progressive-320.jpg
//   magick -size 200x200 gradient:white-black -colorspace Gray -interlace none -quality 80 fixtures/cover-gray-200.jpg
//   head -c 1000 fixtures/cover-progressive-200.jpg > fixtures/cover-truncated.jpg
use super::*;
use allocator_api2::alloc::Global;
use core::cell::Cell;
use speculoos::prelude::*;
use std::alloc::{GlobalAlloc, Layout, System};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;

/// ADR-0045: the decoder is 29,176 B on xtensa; the 32 KiB budget assumes it
/// is boxed in PSRAM, never on the stack nor in the network future.
#[test]
fn cover_decoder_state_fits_budget() {
    let size = core::mem::size_of::<JpegDecoder<ZCursor<&[u8]>>>();
    std::println!("zune-jpeg decoder state: {size} bytes");
    assert_that!(size).is_less_than_or_equal_to(32 * 1024);
}

#[test]
fn cover_constants_chunks_cover_exactly_the_bitmap() {
    assert_that!(COVER_BYTES).is_equal_to(18_432);
    assert_that!(COVER_CHUNKS).is_equal_to(5);
    assert_that!(COVER_CHUNKS * COVER_CHUNK).is_greater_than_or_equal_to(COVER_BYTES);
}

#[test]
fn cover_progressive_fixture_decodes_to_its_size() {
    let jpeg = include_bytes!("../fixtures/cover-progressive-200.jpg");
    let mut decoder = JpegDecoder::new(ZCursor::new(&jpeg[..]));
    let pixels = decoder.decode().expect("progressive fixture decodes");
    let info = decoder.info().expect("info after decode");
    assert_that!((info.width, info.height)).is_equal_to((200, 200));
    assert_that!(pixels.len()).is_equal_to(200 * 200 * 3);
}

// Per-thread live/peak byte counters (const-initialised, so the allocator
// never allocates to reach them; parallel tests do not disturb each other).
std::thread_local! {
    static LIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call is forwarded unchanged to `System`; the counters only
// observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: same contract as the caller's.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let _ = LIVE.try_with(|live| {
                live.set(live.get() + layout.size());
                let _ = PEAK.try_with(|peak| peak.set(peak.get().max(live.get())));
            });
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = LIVE.try_with(|live| live.set(live.get().saturating_sub(layout.size())));
        // SAFETY: same contract as the caller's.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn decode_fixture(jpeg: &[u8]) -> Result<CoverPixels<Global>, CoverError> {
    decode(jpeg, Global)
}

fn pixel(pixels: &CoverPixels<Global>, x: usize, y: usize) -> (u16, u16, u16) {
    let at = (y * COVER_SIDE + x) * 2;
    let v = u16::from_le_bytes([pixels.0[at], pixels.0[at + 1]]);
    (v >> 11, (v >> 5) & 0x3f, v & 0x1f)
}

#[test]
fn fetch_url_568_preset_becomes_200() {
    let url = "https://api.radiofrance.fr/v1/services/embed/image/abc?preset=568x568";
    let out = fetch_url(url).expect("https url");
    assert_that!(out.as_str())
        .is_equal_to("https://api.radiofrance.fr/v1/services/embed/image/abc?preset=200x200");
}

#[test]
fn fetch_url_sapik_568_size_becomes_200() {
    // Regression (t-265): real Radio France feeds give
    // `/sapik/images/<uuid>/568x568?webp=false`; the board fetched nothing.
    let url = "https://api.radiofrance.fr/sapik/images/cdf1fa82/568x568?webp=false";
    let out = fetch_url(url).expect("https url");
    assert_that!(out.as_str())
        .is_equal_to("https://api.radiofrance.fr/sapik/images/cdf1fa82/200x200?webp=false");
}

#[test]
fn fetch_url_other_url_unchanged() {
    let url = "https://www.radiofrance.fr/s3/cover.jpg";
    assert_that!(fetch_url(url).expect("https url").as_str()).is_equal_to(url);
}

#[test]
fn fetch_url_http_is_none() {
    assert_that!(fetch_url("http://www.radiofrance.fr/s3/cover.jpg")).is_none();
}

#[test]
fn fetch_url_over_capacity_is_none() {
    let long = std::format!(
        "https://www.radiofrance.fr/s3/{}",
        "a".repeat(COVER_URL_BYTES)
    );
    assert_that!(fetch_url(&long)).is_none();
}

#[test]
fn decode_progressive_200_gives_96x96_rgb565() {
    let pixels = decode_fixture(include_bytes!("../fixtures/cover-progressive-200.jpg"))
        .expect("progressive decodes");
    assert_that!(pixels.0.len()).is_equal_to(COVER_BYTES);
    let (r0, _, b0) = pixel(&pixels, 0, 0);
    let (r1, _, b1) = pixel(&pixels, 95, 95);
    assert_that!(r0).is_greater_than(b0);
    assert_that!(b1).is_greater_than(r1);
}

#[test]
fn decode_baseline_200_gives_96x96_rgb565() {
    let pixels = decode_fixture(include_bytes!("../fixtures/cover-baseline-200.jpg"))
        .expect("baseline decodes");
    assert_that!(pixels.0.len()).is_equal_to(COVER_BYTES);
    let (r0, _, b0) = pixel(&pixels, 0, 0);
    let (r1, _, b1) = pixel(&pixels, 95, 95);
    assert_that!(r0).is_greater_than(b0);
    assert_that!(b1).is_greater_than(r1);
}

#[test]
fn decode_truncated_is_format_error() {
    let result = decode_fixture(include_bytes!("../fixtures/cover-truncated.jpg"));
    assert_that!(result.err()).is_equal_to(Some(CoverError::Format));
}

#[test]
fn decode_not_jpeg_is_format_error() {
    let result = decode_fixture(b"<html>");
    assert_that!(result.err()).is_equal_to(Some(CoverError::Format));
}

#[test]
fn decode_321_is_too_large() {
    // Regression (t-265): 568x568 decodes on core0 were unmeasured against
    // the 3 s input-stall watch; the limit is 320, above the 200x200 preset.
    let result = decode_fixture(include_bytes!("../fixtures/cover-too-large.jpg"));
    assert_that!(result.err()).is_equal_to(Some(CoverError::TooLarge));
}

#[test]
fn decode_progressive_320_gives_96x96_rgb565() {
    let pixels = decode_fixture(include_bytes!("../fixtures/cover-progressive-320.jpg"))
        .expect("the largest accepted side decodes");
    assert_that!(pixels.0.len()).is_equal_to(COVER_BYTES);
    // Red at the top, blue at the bottom.
    let (r0, _, b0) = pixel(&pixels, 0, 0);
    let (r1, _, b1) = pixel(&pixels, 95, 95);
    assert_that!(r0).is_greater_than(b0);
    assert_that!(b1).is_greater_than(r1);
}

#[test]
fn decode_grayscale_gives_grey_pixels() {
    let pixels = decode_fixture(include_bytes!("../fixtures/cover-gray-200.jpg"))
        .expect("grayscale decodes");
    assert_that!(pixels.0.len()).is_equal_to(COVER_BYTES);
    for (x, y) in [(0, 0), (48, 48), (95, 95)] {
        let (r, g, b) = pixel(&pixels, x, y);
        // RGB565 green has one more bit than red and blue.
        assert_that!(r.abs_diff(b)).is_less_than_or_equal_to(1);
        assert_that!((g >> 1).abs_diff(r)).is_less_than_or_equal_to(1);
    }
    // White to black: top-left bright, bottom-right dark.
    assert_that!(pixel(&pixels, 0, 0).0).is_greater_than(pixel(&pixels, 95, 95).0);
}

#[test]
fn decode_progressive_200_peak_allocation_is_recorded() {
    let jpeg = include_bytes!("../fixtures/cover-progressive-200.jpg");
    LIVE.with(|live| live.set(0));
    PEAK.with(|peak| peak.set(0));
    let pixels = decode_fixture(jpeg).expect("progressive decodes");
    let peak = PEAK.with(Cell::get);
    std::println!("zune-jpeg decode peak global allocation: {peak} bytes");
    drop(pixels);
    assert_that!(peak).is_less_than(512 * 1024);
}

#[test]
fn rgb565_to_rgb8_expands_extremes_and_primaries() {
    assert_that!(rgb565_to_rgb8([0x00, 0x00])).is_equal_to([0, 0, 0]);
    assert_that!(rgb565_to_rgb8([0xff, 0xff])).is_equal_to([255, 255, 255]);
    assert_that!(rgb565_to_rgb8(0xf800u16.to_le_bytes())).is_equal_to([255, 0, 0]);
    assert_that!(rgb565_to_rgb8(0x07e0u16.to_le_bytes())).is_equal_to([0, 255, 0]);
    assert_that!(rgb565_to_rgb8(0x001fu16.to_le_bytes())).is_equal_to([0, 0, 255]);
}

const RETRY: core::time::Duration = core::time::Duration::from_secs(30);

fn read(show: u64, found: bool) -> Option<CoverRead> {
    Some(CoverRead {
        show: Some(SubscriptionId(show)),
        found,
    })
}

// Regression (t-265): a missing cover was cached until the playing show changed.
#[test]
fn cover_read_due_missing_cover_is_retried_after_the_period() {
    let want = Some(SubscriptionId(2));
    let short = core::time::Duration::from_secs(29);
    assert_that!(cover_read_due(want, read(2, false), short, RETRY)).is_false();
    assert_that!(cover_read_due(want, read(2, false), RETRY, RETRY)).is_true();
}

#[test]
fn cover_read_due_loaded_cover_is_not_read_again() {
    let want = Some(SubscriptionId(2));
    let long = core::time::Duration::from_secs(3600);
    assert_that!(cover_read_due(want, read(2, true), long, RETRY)).is_false();
}

#[test]
fn cover_read_due_other_or_first_show_is_read_at_once() {
    let none = core::time::Duration::ZERO;
    assert_that!(cover_read_due(
        Some(SubscriptionId(3)),
        read(2, true),
        none,
        RETRY
    ))
    .is_true();
    assert_that!(cover_read_due(Some(SubscriptionId(2)), None, none, RETRY)).is_true();
    assert_that!(cover_read_due(None, read(2, true), none, RETRY)).is_true();
}

#[test]
fn cover_error_ends_pass_transport_errors_end_it() {
    // Regression (t-265): a dead network cost ~20 s per remaining show.
    assert_that!(cover_error_ends_pass(Error::Network)).is_true();
    assert_that!(cover_error_ends_pass(Error::Retry(30))).is_true();
    assert_that!(cover_error_ends_pass(Error::Stopped)).is_true();
}

#[test]
fn cover_error_ends_pass_per_cover_errors_continue() {
    for error in [
        Error::Protocol,
        Error::Trust,
        Error::Storage,
        Error::Waiting,
    ] {
        assert_that!(cover_error_ends_pass(error)).is_false();
    }
}
