use std::{vec, vec::Vec};

use speculoos::prelude::*;

use crate::{
    Error, Frame, Frames, mp4,
    test_support::{Spec, VecSource, block_on},
};

const SIZES: [u32; 10] = [11, 22, 33, 44, 55, 66, 77, 88, 99, 100];
const CHUNKS: [u32; 5] = [1, 3, 3, 2, 1];

fn expected(offsets: &[u64], sizes: &[u32]) -> Vec<Frame> {
    offsets
        .iter()
        .zip(sizes)
        .enumerate()
        .map(|(i, (&offset, &size))| Frame {
            index: i as u32,
            offset,
            size,
        })
        .collect()
}

fn setup(s: &Spec) -> (VecSource, mp4::Track, Vec<Frame>) {
    let (file, offsets) = s.build();
    let len = file.len() as u64;
    let mut src = VecSource::new(file);
    let track = block_on(mp4::open(&mut src, len)).unwrap();
    let want = expected(&offsets, &s.sizes);
    (src, track, want)
}

fn drain(f: &mut Frames<'_>, src: &mut VecSource) -> Result<Vec<Frame>, Error<()>> {
    let mut out = Vec::new();
    while let Some(fr) = block_on(f.next(src))? {
        out.push(fr);
        assert!(out.len() < 100_000);
    }
    Ok(out)
}

fn pages(n: usize) -> [Vec<u8>; 3] {
    [vec![0; n], vec![0; n], vec![0; n]]
}

#[test]
fn next_walks_all_frames_for_every_page_size() {
    for page in [12, 24, 36, 4096] {
        let (mut src, track, want) = setup(&Spec::new(&SIZES, &CHUNKS));
        let [mut a, mut b, mut c] = pages(page);
        let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

        assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want);
    }
}

#[test]
fn next_reads_the_frame_bytes_the_table_points_to() {
    let s = Spec::new(&SIZES, &CHUNKS);
    let (mut src, track, _) = setup(&s);
    let bytes = s.sample_bytes();
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    while let Some(fr) = block_on(f.next(&mut src)).unwrap() {
        let at = fr.offset as usize;
        let got = &src.data[at..at + fr.size as usize];
        assert_that!(got).is_equal_to(&bytes[fr.index as usize][..]);
    }
}

#[test]
fn next_with_co64_walks_all_frames() {
    let mut s = Spec::new(&SIZES, &CHUNKS);
    s.co64 = true;
    let (mut src, track, want) = setup(&s);
    let [mut a, mut b, mut c] = pages(12);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want);
}

#[test]
fn next_with_fixed_sample_size_walks_all_frames() {
    let mut s = Spec::new(&[40; 9], &[4, 4, 1]);
    s.fixed = Some(40);
    let (mut src, track, want) = setup(&s);
    let [mut a, mut b, mut c] = pages(12);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want);
}

#[test]
fn next_with_moov_after_mdat_walks_all_frames() {
    let mut s = Spec::new(&SIZES, &CHUNKS);
    s.moov_last = true;
    let (mut src, track, want) = setup(&s);
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want);
}

#[test]
fn seek_to_every_index_then_next_returns_that_frame() {
    for page in [12, 24, 4096] {
        let (mut src, track, want) = setup(&Spec::new(&SIZES, &CHUNKS));
        let [mut a, mut b, mut c] = pages(page);
        let mut f = Frames::new(&track, &mut a, &mut b, &mut c);
        // Walk backwards and forwards to exercise page reloads.
        let order: Vec<u32> = (0..10).rev().chain(0..10).collect();

        for i in order {
            block_on(f.seek(&mut src, i)).unwrap();
            let got = block_on(f.next(&mut src)).unwrap();
            assert_that!(got).is_equal_to(Some(want[i as usize]));
        }
    }
}

#[test]
fn seek_then_next_continues_across_chunks() {
    let (mut src, track, want) = setup(&Spec::new(&SIZES, &CHUNKS));
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    block_on(f.seek(&mut src, 5)).unwrap();

    assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want[5..].to_vec());
}

#[test]
fn seek_past_end_clamps_and_ends_iteration() {
    let (mut src, track, _) = setup(&Spec::new(&SIZES, &CHUNKS));
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    block_on(f.seek(&mut src, 10)).unwrap();
    assert_that!(block_on(f.next(&mut src)).unwrap()).is_none();
    block_on(f.seek(&mut src, u32::MAX)).unwrap();
    assert_that!(block_on(f.next(&mut src)).unwrap()).is_none();
    block_on(f.seek(&mut src, 0)).unwrap();
    assert_that!(block_on(f.next(&mut src)).unwrap().map(|f| f.index)).is_equal_to(Some(0));
}

#[test]
fn seek_in_a_fixed_size_file_uses_the_size() {
    let mut s = Spec::new(&[40; 9], &[4, 4, 1]);
    s.fixed = Some(40);
    let (mut src, track, want) = setup(&s);
    let [mut a, mut b, mut c] = pages(12);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    block_on(f.seek(&mut src, 6)).unwrap();

    assert_that!(block_on(f.next(&mut src)).unwrap()).is_equal_to(Some(want[6]));
}

#[test]
fn seek_reads_only_the_target_chunks_sizes() {
    // 400 samples in 4 chunks of 100: seeking to 250 reads 50 sizes.
    let sizes = vec![20; 400];
    let (mut src, track, want) = setup(&Spec::new(&sizes, &[100, 100, 100, 100]));
    let [mut a, mut b, mut c] = pages(4096);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    block_on(f.seek(&mut src, 250)).unwrap();

    assert_that!(block_on(f.next(&mut src)).unwrap()).is_equal_to(Some(want[250]));
}

#[test]
fn next_with_empty_page_buffers_is_malformed() {
    let (mut src, track, _) = setup(&Spec::new(&SIZES, &CHUNKS));
    let mut f = Frames::new(&track, &mut [], &mut [], &mut []);

    assert_that!(block_on(f.next(&mut src)).unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn next_frame_past_end_of_file_is_malformed() {
    let (file, _) = Spec::new(&SIZES, &CHUNKS).build();
    let full_len = file.len();
    let mut src = VecSource::new(file);
    let track = block_on(mp4::open(&mut src, full_len as u64)).unwrap();
    let [mut a, mut b, mut c] = pages(24);
    // Same tables, file length cut inside the last frame.
    let mut short = track.clone();
    short.file_len = full_len as u64 - 1;
    let mut f = Frames::new(&short, &mut a, &mut b, &mut c);

    let result = drain(&mut f, &mut src);

    assert_that!(result.unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn next_sample_larger_than_8192_is_malformed() {
    let (mut src, track, _) = setup(&Spec::new(&[100, 8193, 100], &[3]));
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn next_sample_of_exactly_8192_is_accepted() {
    let (mut src, track, want) = setup(&Spec::new(&[8192, 5], &[2]));
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap()).is_equal_to(want);
}

#[test]
fn next_with_fewer_chunks_than_samples_is_malformed() {
    let (file, _) = Spec::new(&SIZES, &CHUNKS).build();
    let len = file.len() as u64;
    let mut src = VecSource::new(file);
    let mut track = block_on(mp4::open(&mut src, len)).unwrap();
    track.samples = 11;
    let [mut a, mut b, mut c] = pages(24);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src).unwrap_err()).is_equal_to(Error::Malformed);
}

#[test]
fn frames_garbage_never_panics() {
    let (file, _) = Spec::new(&SIZES, &CHUNKS).build();
    let iterations = if cfg!(miri) { 30 } else { 4000 };
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut rand = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };

    for round in 0..iterations {
        let mut v = file.clone();
        for _ in 0..=(rand() % 4) {
            let at = (rand() as usize) % v.len();
            v[at] = rand() as u8;
        }
        if round % 5 == 0 {
            v.truncate((rand() as usize) % v.len());
        }
        let vlen = v.len() as u64;
        let mut src = VecSource::new(v);
        let Ok(track) = block_on(mp4::open(&mut src, vlen)) else {
            continue;
        };
        let [mut a, mut b, mut c] = pages(12 * (1 + (rand() as usize) % 3));
        let mut f = Frames::new(&track, &mut a, &mut b, &mut c);
        let _ = block_on(f.seek(&mut src, (rand() % 20) as u32));
        for _ in 0..50 {
            match block_on(f.next(&mut src)) {
                Ok(Some(_)) => {}
                _ => break,
            }
        }
    }
}

// Regression (t-198): an empty `stsc` run made `next` step through the chunk
// table one chunk at a time.
#[test]
fn next_with_an_empty_chunk_run_is_malformed() {
    let (mut src, track, _) = setup(&Spec::new(&SIZES, &[1, 0, 3, 3, 2, 1]));
    let [mut a, mut b, mut c] = pages(4096);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(drain(&mut f, &mut src)).is_equal_to(Err(Error::Malformed));
}

// Regression (t-198): `seek` added the sizes before the target to a `co64`
// offset near `u64::MAX` without a check.
#[test]
fn seek_with_a_co64_offset_near_the_maximum_is_malformed() {
    let mut s = Spec::new(&SIZES, &CHUNKS);
    s.co64 = true;
    let (mut file, _) = s.build();
    let at = file.windows(4).position(|w| w == b"co64").unwrap() + 4 + 4 + 4 + 8;
    file[at..at + 8].copy_from_slice(&(u64::MAX - 5).to_be_bytes());
    let len = file.len() as u64;
    let mut src = VecSource::new(file);
    let track = block_on(mp4::open(&mut src, len)).unwrap();
    let [mut a, mut b, mut c] = pages(4096);
    let mut f = Frames::new(&track, &mut a, &mut b, &mut c);

    assert_that!(block_on(f.seek(&mut src, 3))).is_equal_to(Err(Error::Malformed));
}
