use std::{vec, vec::Vec};

use speculoos::prelude::*;

use crate::{
    Error, mp4,
    test_support::{Spec, VecSource, block_on, boxed},
};

fn open(file: Vec<u8>) -> Result<mp4::Track, Error<()>> {
    let len = file.len() as u64;
    let mut src = VecSource::new(file);
    block_on(mp4::open(&mut src, len))
}

fn spec() -> Spec {
    Spec::new(&[10, 20, 30, 40, 50, 60, 70], &[2, 2, 3])
}

#[test]
fn open_faststart_file_reports_track_parameters() {
    let (file, _) = spec().build();
    let len = file.len() as u64;
    let mut src = VecSource::new(file);

    let t = block_on(mp4::open(&mut src, len)).unwrap();

    assert_that!(t.sample_rate).is_equal_to(48_000);
    assert_that!(t.channels).is_equal_to(2);
    assert_that!(t.timescale).is_equal_to(48_000);
    assert_that!(t.duration).is_equal_to(480_000);
    assert_that!(t.samples).is_equal_to(7);
    assert_that!(t.asc_len).is_equal_to(2);
    assert_that!(t.asc[..2].to_vec()).is_equal_to(vec![0x11, 0x90]);
    assert_that!(src.max_read).is_less_than_or_equal_to(64);
}

#[test]
fn open_moov_after_mdat_finds_the_track() {
    let mut s = spec();
    s.moov_last = true;
    let (file, _) = s.build();

    let t = open(file).unwrap();

    assert_that!(t.samples).is_equal_to(7);
}

#[test]
fn open_version_1_mdhd_reads_64_bit_duration() {
    let mut s = spec();
    s.mdhd_v1 = true;
    let (file, _) = s.build();

    assert_that!(open(file).unwrap().duration).is_equal_to(1_234_567_890_123);
}

#[test]
fn open_44100_mono_asc_reports_rate_and_channels() {
    let mut s = spec();
    s.asc = vec![0x12, 0x08];
    let (file, _) = s.build();

    let t = open(file).unwrap();

    assert_that!(t.sample_rate).is_equal_to(44_100);
    assert_that!(t.channels).is_equal_to(1);
}

#[test]
fn open_video_track_first_is_skipped() {
    let mut s = spec();
    s.video_traks = 1;
    let (file, _) = s.build();

    assert_that!(open(file).unwrap().samples).is_equal_to(7);
}

#[test]
fn open_64_bit_box_size_is_followed() {
    let (file, _) = spec().build();
    // Rewrite the `free` box (second box) as a 16-byte-header box.
    let ftyp = u32::from_be_bytes(file[0..4].try_into().unwrap()) as usize;
    let free = u32::from_be_bytes(file[ftyp..ftyp + 4].try_into().unwrap()) as usize;
    let mut v = file[..ftyp].to_vec();
    v.extend_from_slice(&1u32.to_be_bytes());
    v.extend_from_slice(b"free");
    v.extend_from_slice(&((free + 8) as u64).to_be_bytes());
    v.extend_from_slice(&file[ftyp + 8..ftyp + free]);
    v.extend_from_slice(&file[ftyp + free..]);
    // Chunk offsets moved by 8, which `open` does not check.

    assert_that!(open(v).unwrap().samples).is_equal_to(7);
}

#[test]
fn open_trailing_box_with_size_zero_runs_to_the_end() {
    let (mut file, _) = spec().build();
    file.extend_from_slice(&0u32.to_be_bytes());
    file.extend_from_slice(b"junk");
    file.extend_from_slice(&[1, 2, 3]);

    assert_that!(open(file).unwrap().samples).is_equal_to(7);
}

#[test]
fn open_without_moov_is_malformed() {
    let file = boxed(b"ftyp", b"M4A \0\0\0\0");

    assert_that!(open(file).unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn open_without_audio_track_is_unsupported() {
    let file = [
        boxed(b"ftyp", b"M4A \0\0\0\0"),
        boxed(b"moov", &boxed(b"mvhd", &[0; 100])),
    ]
    .concat();

    assert_that!(open(file).unwrap_err()).is_equal_to(Error::Unsupported);
}

#[test]
fn open_oversized_asc_is_unsupported() {
    let mut s = spec();
    s.asc = vec![0x11; 17];
    let (file, _) = s.build();

    assert_that!(open(file).unwrap_err()).is_equal_to(Error::Unsupported);
}

#[test]
fn open_box_larger_than_parent_is_malformed() {
    let (mut file, _) = spec().build();
    // Grow the size of `moov`.
    let ftyp = u32::from_be_bytes(file[0..4].try_into().unwrap()) as usize;
    let free = u32::from_be_bytes(file[ftyp..ftyp + 4].try_into().unwrap()) as usize;
    let moov = ftyp + free;
    file[moov..moov + 4].copy_from_slice(&u32::MAX.to_be_bytes());

    assert_that!(open(file).unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn open_garbage_never_panics() {
    let (file, _) = Spec::new(&[10, 20, 30, 40, 50], &[2, 3]).build();
    let flips = if cfg!(miri) { 40 } else { 3000 };
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut rand = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };

    for n in 0..file.len() {
        if cfg!(miri) && n % 7 != 0 {
            continue;
        }
        let _ = open(file[..n].to_vec());
    }
    for _ in 0..flips {
        let mut v = file.clone();
        for _ in 0..=(rand() % 3) {
            let at = (rand() as usize) % v.len();
            v[at] = rand() as u8;
        }
        let _ = open(v);
    }
}

// Regression (t-198): each `find` restarted its box budget, so a `moov` of
// many non-audio tracks was walked to its end.
#[test]
fn open_audio_track_after_the_track_cap_is_unsupported() {
    let mut s = spec();
    s.video_traks = 15;
    assert_that!(open(s.build().0)).is_ok();

    s.video_traks = 16;
    assert_that!(open(s.build().0)).is_equal_to(Err(Error::Unsupported));
}
