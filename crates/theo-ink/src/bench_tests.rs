use crate::bench::{BENCH_HASH, bench_strokes, fnv1a, probes};
use crate::rasterise;
use crate::sidecar_tests::sidecar;
use speculoos::prelude::*;
use std::vec::Vec;

#[test]
fn bench_probes_match_sidecar() {
    let expected: Vec<(Vec<u8>, usize)> = sidecar()["probes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let input: Vec<u8> = p["input"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64().and_then(|v| u8::try_from(v).ok()))
                .collect();
            let scores: Vec<f64> = p["scores"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_f64)
                .collect();
            let argmax = (0..scores.len())
                .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
                .unwrap_or(0);
            (input, argmax)
        })
        .collect();
    let actual: Vec<(Vec<u8>, usize)> = probes().map(|(r, a)| (r.to_vec(), a)).collect();
    assert_that!(actual.len()).is_greater_than_or_equal_to(4);
    assert_that!(actual).is_equal_to(expected);
}

#[test]
fn bench_hash_matches_rasterised_fixture() {
    assert_that!(fnv1a(&rasterise(&bench_strokes()))).is_equal_to(BENCH_HASH);
}
