use crate::record::{EncodeError, MIN_RECORD_LEN, encode};
use crate::strokes::{Point, Strokes};
use speculoos::prelude::*;
use std::string::{String, ToString};
use std::vec::Vec;

fn strokes(lines: &[&[(f32, f32)]]) -> Strokes {
    let mut s = Strokes::new();
    let mut t = 0;
    for line in lines {
        for (i, &(x, y)) in line.iter().enumerate() {
            let q = Point { x, y };
            if i == 0 {
                s.down(q, t)
            } else {
                s.moved(q, t)
            }
            t += 10;
        }
        s.up();
    }
    s
}

fn lines(target: &str, s: &Strokes, max_len: usize) -> Vec<String> {
    let mut out = Vec::new();
    let n = encode(3, target, s, max_len, &mut |l| out.push(l.to_string()));
    assert_that!(n).is_equal_to(Ok(out.len()));
    out
}

fn long() -> Strokes {
    let a: Vec<(f32, f32)> = (0..20).map(|i| (i as f32 / 20.0, 0.25)).collect();
    let b: Vec<(f32, f32)> = (0..20).map(|i| (0.5, i as f32 / 20.0)).collect();
    strokes(&[&a, &b])
}

#[test]
fn record_matches_fixture() {
    let got = lines("t", &crate::raster::bench_strokes(), 160).join("\n") + "\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/record.txt");
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        let _ = std::fs::write(path, &got);
    }
    assert_that!(got.as_str()).is_equal_to(include_str!("../tests/fixtures/record.txt"));
}

#[test]
fn record_split_mid_stroke_continues_stroke() {
    let out = lines("t", &long(), MIN_RECORD_LEN);
    assert_that!(out.len()).is_greater_than(2);
    let body = |l: &String| {
        l.split_once(" s=")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default()
    };
    // Joining the bodies gives back one record with two strokes of 20 points.
    let joined: String = out.iter().map(body).collect();
    let parts: Vec<&str> = joined.split('|').collect();
    assert_that!(parts.len()).is_equal_to(2);
    for stroke in parts {
        assert_that!(stroke.split(';').count()).is_equal_to(20);
    }
    assert_that!(out[0].ends_with(';')).is_true();
    assert_that!(out[0].starts_with("ink w=3 c=74 p=1/")).is_true();
}

#[test]
fn record_parts_respect_max_len() {
    for max_len in [MIN_RECORD_LEN, 120, 200] {
        for line in lines("t", &long(), max_len) {
            assert_that!(line.len()).is_less_than_or_equal_to(max_len);
        }
    }
}

#[test]
fn record_rejects_too_short_max_len() {
    let r = encode(0, "t", &long(), MIN_RECORD_LEN - 1, &mut |_| {});
    assert_that!(r).is_equal_to(Err(EncodeError::TooShort));
}

#[test]
fn record_multibyte_target_is_hex() {
    let out = lines("é", &long(), 400);
    assert_that!(out[0].starts_with("ink w=3 c=c3a9 p=1/")).is_true();
}
