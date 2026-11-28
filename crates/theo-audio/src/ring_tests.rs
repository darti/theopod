use std::{boxed::Box, sync::Mutex, thread, vec, vec::Vec};

use speculoos::prelude::*;

use crate::ring::{Consumer, PcmRing, Producer};

/// Rings are leaked to be `'static`; keeping them in a static keeps Miri's leak check quiet.
static LEAKED: Mutex<Vec<&'static PcmRing>> = Mutex::new(Vec::new());

fn leak_ring() -> &'static PcmRing {
    let ring: &'static PcmRing = Box::leak(Box::new(PcmRing::new()));
    LEAKED.lock().unwrap().push(ring);
    ring
}

fn ring(len: usize) -> (Producer, Consumer) {
    let ring = leak_ring();
    let storage: &'static mut [u32] = Box::leak(vec![0u32; len].into_boxed_slice());
    ring.split(storage).unwrap()
}

fn pop_all(c: &mut Consumer, max: usize) -> Vec<u32> {
    let mut bytes = vec![0u8; max * 4];
    let n = c.pop_bytes(&mut bytes);
    bytes[..n * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect()
}

#[test]
fn split_twice_returns_none_the_second_time() {
    let ring = leak_ring();
    let both: &'static mut [u32] = Box::leak(vec![0u32; 8].into_boxed_slice());
    let (a, b) = both.split_at_mut(4);

    assert_that!(ring.split(a).is_some()).is_true();
    assert_that!(ring.split(b).is_none()).is_true();
}

#[test]
fn split_empty_storage_returns_none() {
    let ring = leak_ring();

    assert_that!(ring.split(&mut []).is_none()).is_true();
}

#[test]
fn new_ring_is_empty_with_all_slots_free() {
    let (p, c) = ring(8);

    assert_that!(p.free()).is_equal_to(8);
    assert_that!(c.available()).is_equal_to(0);
}

#[test]
fn push_into_a_full_ring_accepts_only_what_fits() {
    let (mut p, c) = ring(4);

    assert_that!(p.push(&[1, 2, 3])).is_equal_to(3);
    assert_that!(p.push(&[4, 5, 6])).is_equal_to(1);
    assert_that!(p.push(&[7])).is_equal_to(0);
    assert_that!(p.free()).is_equal_to(0);
    assert_that!(c.available()).is_equal_to(4);
}

#[test]
fn pop_from_an_empty_ring_returns_zero() {
    let (_p, mut c) = ring(4);

    assert_that!(c.pop_bytes(&mut [0u8; 16])).is_equal_to(0);
}

#[test]
fn pop_bytes_writes_left_then_right_little_endian() {
    let (mut p, mut c) = ring(4);
    let left = -2i16 as u16 as u32;
    let right = 0x1234u32;
    p.push(&[left | (right << 16)]);
    let mut out = [0u8; 4];

    assert_that!(c.pop_bytes(&mut out)).is_equal_to(1);
    assert_that!(out).is_equal_to([0xFE, 0xFF, 0x34, 0x12]);
}

#[test]
fn pop_bytes_copies_whole_frames_only() {
    let (mut p, mut c) = ring(4);
    p.push(&[1, 2, 3]);
    let mut out = [0u8; 10];

    assert_that!(c.pop_bytes(&mut out)).is_equal_to(2);
    assert_that!(c.available()).is_equal_to(1);
}

#[test]
fn push_and_pop_wrap_around_keep_order() {
    let (mut p, mut c) = ring(5);
    let mut next = 0u32;
    let mut seen = Vec::new();

    for round in 0..40 {
        let batch: Vec<u32> = (0..(round % 5 + 1)).map(|i| next + i as u32).collect();
        let n = p.push(&batch);
        next += n as u32;
        seen.extend(pop_all(&mut c, 1 + round % 4));
    }
    seen.extend(pop_all(&mut c, 100));

    assert_that!(seen).is_equal_to((0..next).collect::<Vec<_>>());
}

#[test]
fn clear_drops_everything_queued() {
    let (mut p, mut c) = ring(4);
    p.push(&[1, 2, 3]);

    c.clear();

    assert_that!(c.available()).is_equal_to(0);
    assert_that!(p.free()).is_equal_to(4);
    p.push(&[9]);
    assert_that!(pop_all(&mut c, 4)).is_equal_to(vec![9]);
}

#[test]
fn clear_request_drops_frames_queued_before_but_not_after() {
    let (mut p, mut c) = ring(8);
    p.push(&[1, 2, 3]);
    p.clear_request();
    p.push(&[4, 5]);

    assert_that!(pop_all(&mut c, 8)).is_equal_to(vec![4, 5]);
}

#[test]
fn clear_request_after_the_consumer_drained_it_is_harmless() {
    let (mut p, mut c) = ring(8);
    p.push(&[1, 2, 3]);
    p.clear_request();
    pop_all(&mut c, 8);
    p.push(&[4]);
    p.clear_request();
    assert_that!(pop_all(&mut c, 8)).is_equal_to(Vec::<u32>::new());
    p.push(&[5]);

    assert_that!(pop_all(&mut c, 8)).is_equal_to(vec![5]);
}

#[test]
fn halves_are_send() {
    fn is_send<T: Send>() {}
    is_send::<Producer>();
    is_send::<Consumer>();
}

#[test]
fn two_threads_transfer_every_frame_in_order() {
    let total: u32 = if cfg!(miri) { 2_000 } else { 400_000 };
    let (mut p, mut c) = ring(61);

    let producer = thread::spawn(move || {
        let mut next = 0u32;
        let mut batch = [0u32; 17];
        while next < total {
            let want = ((next % 17) + 1).min(total - next) as usize;
            for (i, slot) in batch.iter_mut().enumerate().take(want) {
                *slot = next + i as u32;
            }
            let n = p.push(&batch[..want]);
            next += n as u32;
            if n < want {
                thread::yield_now();
            }
        }
    });
    let consumer = thread::spawn(move || {
        let mut expect = 0u32;
        let mut out = [0u8; 4 * 23];
        while expect < total {
            let n = c.pop_bytes(&mut out);
            if n == 0 {
                thread::yield_now();
            }
            for b in out.as_chunks::<4>().0.iter().take(n) {
                assert_eq!(u32::from_le_bytes(*b), expect);
                expect += 1;
            }
        }
        expect
    });

    producer.join().unwrap();
    assert_that!(consumer.join().unwrap()).is_equal_to(total);
}
