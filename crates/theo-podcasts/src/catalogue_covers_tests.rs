use super::*;
use crate::{
    cover::{COVER_BYTES, COVER_CHUNK, COVER_CHUNKS},
    sync::Checkpoint,
    test_support::Image,
};
use heapless::String as HString;
use speculoos::prelude::*;
use std::{format, vec::Vec};

const URL: &str = "https://www.radiofrance.fr/s3/cover.jpg";

/// Follow show `n` and save a checkpoint carrying `cover`.
fn show(cat: &mut Catalogue, n: u64, cover: &str) -> SubscriptionId {
    let feed = format!("https://rss-rf.aerion.me/rss/00000000-0000-0000-0000-{n:012}");
    let id = cat.follow(&feed).unwrap();
    let checkpoint = Checkpoint {
        feed: HString::try_from(feed.as_str()).unwrap(),
        etag: HString::new(),
        last_modified: HString::new(),
        pages: 1,
        generation: 1,
        title: HString::new(),
        cover: HString::try_from(cover).unwrap(),
        current: true,
    };
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.save_sync_checkpoint(id, &checkpoint, &mut scratch)
        .unwrap();
    id
}

/// The pixels of a cover: byte `i` is `i % 251`.
fn pixels() -> Vec<u8> {
    (0..COVER_BYTES).map(|i| (i % 251) as u8).collect()
}

fn write_chunks(cat: &mut Catalogue, id: SubscriptionId, pixels: &[u8], count: usize) {
    for (index, chunk) in pixels.chunks(COVER_CHUNK).take(count).enumerate() {
        cat.put_cover_chunk(id, u8::try_from(index).unwrap(), chunk)
            .unwrap();
    }
}

fn job(cat: &mut Catalogue, after: Option<SubscriptionId>) -> CoverScan {
    let mut scratch = [0; MAX_RECORD_BYTES];
    cat.next_cover_job(after, &mut scratch).unwrap()
}

fn store(cat: &mut Catalogue, id: SubscriptionId, url: &str) {
    cat.begin_cover(id).unwrap();
    write_chunks(cat, id, &pixels(), COVER_CHUNKS);
    cat.finish_cover(id, url).unwrap();
}

#[test]
fn next_cover_job_new_cover_is_listed() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    let scan = job(&mut cat, None);
    assert_that!(scan.job.map(|(show, url)| (show, url.as_str() == URL)))
        .is_equal_to(Some((id, true)));
    assert_that!(scan.resume).is_none();
}

#[test]
fn next_cover_job_stored_same_url_is_skipped() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    store(&mut cat, id, URL);
    let scan = job(&mut cat, None);
    assert_that!(scan.job).is_none();
    assert_that!(scan.resume).is_none();
}

#[test]
fn next_cover_job_changed_url_is_listed() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, "https://www.radiofrance.fr/s3/new.jpg");
    store(&mut cat, id, URL);
    let scan = job(&mut cat, None);
    assert_that!(scan.job.map(|(show, _)| show)).is_equal_to(Some(id));
}

#[test]
fn next_cover_job_no_cover_is_skipped() {
    let image = Image::new();
    let mut cat = image.create();
    show(&mut cat, 1, "");
    let scan = job(&mut cat, None);
    assert_that!(scan.job).is_none();
    assert_that!(scan.resume).is_none();
}

#[test]
fn next_cover_job_resumes_after_eight() {
    let image = Image::new();
    let mut cat = image.create();
    let ids: Vec<_> = (1..=9)
        .map(|n| show(&mut cat, n, if n == 9 { URL } else { "" }))
        .collect();
    let first = job(&mut cat, None);
    assert_that!(first.job).is_none();
    assert_that!(first.resume).is_equal_to(Some(ids[7]));
    let second = job(&mut cat, first.resume);
    assert_that!(second.job.map(|(show, _)| show)).is_equal_to(Some(ids[8]));
    assert_that!(second.resume).is_none();
}

#[test]
fn next_cover_job_exactly_eight_has_no_resume() {
    let image = Image::new();
    let mut cat = image.create();
    for n in 1..=8 {
        show(&mut cat, n, "");
    }
    let scan = job(&mut cat, None);
    assert_that!(scan.job).is_none();
    assert_that!(scan.resume).is_none();
}

#[test]
fn cover_round_trip_reads_all_chunks() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    store(&mut cat, id, URL);
    drop(cat);
    let mut cat = image.reopen();
    let expected = pixels();
    let mut read = Vec::new();
    for index in 0..COVER_CHUNKS {
        let mut out = [0; COVER_CHUNK];
        let n = cat
            .cover_chunk(id, u8::try_from(index).unwrap(), &mut out)
            .unwrap()
            .unwrap();
        read.extend_from_slice(&out[..n]);
    }
    assert_that!(read).is_equal_to(expected);
}

#[test]
fn cover_torn_write_reads_none() {
    // Regression (t-265): a cover cut before `finish_cover` has no source row
    // and must read as absent, not as a partial image.
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    store(&mut cat, id, URL);
    cat.begin_cover(id).unwrap();
    write_chunks(&mut cat, id, &pixels(), 3);
    let mut out = [0; COVER_CHUNK];
    assert_that!(cat.cover_chunk(id, 0, &mut out).unwrap()).is_none();
    // The same after a reopen.
    drop(cat);
    let mut cat = image.reopen();
    assert_that!(cat.cover_chunk(id, 0, &mut out).unwrap()).is_none();
    assert_that!(job(&mut cat, None).job.map(|(show, _)| show)).is_equal_to(Some(id));
}

#[test]
fn finish_cover_missing_chunk_refuses() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    cat.begin_cover(id).unwrap();
    write_chunks(&mut cat, id, &pixels(), COVER_CHUNKS - 1);
    assert_that!(cat.finish_cover(id, URL)).is_equal_to(Err(Error::InvalidState));
    let mut out = [0; COVER_CHUNK];
    assert_that!(cat.cover_chunk(id, 0, &mut out).unwrap()).is_none();
}

#[test]
fn finish_cover_short_chunk_refuses() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    cat.begin_cover(id).unwrap();
    write_chunks(&mut cat, id, &pixels(), COVER_CHUNKS);
    cat.put_cover_chunk(id, 1, &[0; 10]).unwrap();
    assert_that!(cat.finish_cover(id, URL)).is_equal_to(Err(Error::InvalidState));
}

#[test]
fn put_cover_chunk_out_of_bounds_refuses() {
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    let too_big = [0; COVER_CHUNK + 1];
    assert_that!(cat.put_cover_chunk(id, 0, &too_big)).is_equal_to(Err(Error::InvalidState));
    let index = u8::try_from(COVER_CHUNKS).unwrap();
    assert_that!(cat.put_cover_chunk(id, index, &[0; 4])).is_equal_to(Err(Error::InvalidState));
    let mut out = [0; COVER_CHUNK];
    assert_that!(cat.cover_chunk(id, index, &mut out)).is_equal_to(Err(Error::InvalidState));
}

#[test]
fn begin_cover_discards_the_old_cover_and_its_pixels() {
    // Regression (t-265): old chunks must not complete a new, interrupted cover.
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    store(&mut cat, id, URL);
    cat.begin_cover(id).unwrap();
    write_chunks(&mut cat, id, &pixels(), 2);
    assert_that!(cat.finish_cover(id, URL)).is_equal_to(Err(Error::InvalidState));
}

#[test]
fn cover_tables_absent_on_old_catalogue_reads_none() {
    // Regression (t-265): a catalogue written before covers has neither table
    // and must keep opening and reading.
    let image = Image::new();
    let mut cat = image.create();
    let id = show(&mut cat, 1, URL);
    drop(cat);
    let mut cat = image.reopen();
    let mut out = [0; COVER_CHUNK];
    assert_that!(cat.cover_chunk(id, 0, &mut out).unwrap()).is_none();
    assert_that!(job(&mut cat, None).job.map(|(show, _)| show)).is_equal_to(Some(id));
    cat.begin_cover(id).unwrap();
}
