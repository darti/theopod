use crate::sidecar_tests::sidecar;
use crate::{Classification, Mode, Point, RASTER, Raster, Strokes, classify, rasterise, select};
use serde_json::Value;
use speculoos::prelude::*;
use std::vec::Vec;

/// One output step of the int8 logits, from the sidecar.
fn lsb() -> f32 {
    sidecar()["output_scale"].as_f64().unwrap_or(f64::NAN) as f32
}

struct Probe {
    input: Raster,
    scores: Vec<f32>,
}

fn probes() -> Vec<Probe> {
    sidecar()["probes"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    let mut input = [0u8; RASTER * RASTER];
                    let values = p["input"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                    for (dst, v) in input.iter_mut().zip(values) {
                        *dst = v.as_u64().and_then(|v| u8::try_from(v).ok()).unwrap_or(0);
                    }
                    let scores = p["scores"]
                        .as_array()
                        .map(|s| {
                            s.iter()
                                .filter_map(Value::as_f64)
                                .map(|v| v as f32)
                                .collect()
                        })
                        .unwrap_or_default();
                    Probe { input, scores }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn top3(scores: &[f32]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..scores.len()).collect();
    idx.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    idx.truncate(3);
    idx
}

#[test]
fn classify_probe_matches_sidecar_argmax_and_top3() {
    let probes = probes();
    assert_that!(probes.len()).is_greater_than_or_equal_to(4);
    for probe in &probes {
        assert_that!(top3(&classify(&probe.input))).is_equal_to(top3(&probe.scores));
    }
}

#[test]
fn classify_probe_scores_within_two_lsb() {
    let lsb = lsb();
    assert_that!(lsb.is_finite() && lsb > 0.0).is_true();
    for probe in probes() {
        let scores = classify(&probe.input);
        for (got, want) in scores.iter().zip(&probe.scores) {
            assert_that!((got - want).abs()).is_less_than_or_equal_to(2.0 * lsb);
        }
    }
}

#[test]
fn classify_blank_probe_matches_sidecar() {
    // Only the dummy model exports a blank probe: a trained model's logits on
    // an empty raster are too close for a stable argmax (t-406).
    let probes = probes();
    if let Some(blank) = probes.iter().find(|p| p.input.iter().all(|&v| v == 0)) {
        assert_that!(top3(&classify(&[0; RASTER * RASTER])).first().copied())
            .is_equal_to(top3(&blank.scores).first().copied());
    }
}

#[test]
fn model_file_is_under_60_kb() {
    assert_that!(include_bytes!("../model/ink.tflite").len()).is_less_than_or_equal_to(60 * 1024);
}

/// One held-out character per mode, from writer UJI_W04 of UJI Pen Characters v2
/// (UCI 177, CC BY 4.0), never trained on (`tools/ink-train`).
const HELD_OUT: &str = include_str!("../tests/fixtures/held_out.jsonl");

#[test]
fn classify_select_smoke_on_probe_strokes() {
    for line in HELD_OUT.lines() {
        let sample: Value = serde_json::from_str(line).unwrap_or_default();
        let mode = match sample["mode"].as_str() {
            Some("abc") => Mode::Letters,
            Some("123") => Mode::Digits,
            _ => Mode::Symbols,
        };
        let mut strokes = Strokes::new();
        let mut now_ms = 0;
        for stroke in sample["strokes"].as_array().into_iter().flatten() {
            for (k, xy) in stroke.as_array().into_iter().flatten().enumerate() {
                let coord = |i: usize| xy[i].as_f64().unwrap_or(0.0) as f32;
                let p = Point {
                    x: coord(0),
                    y: coord(1),
                };
                if k == 0 {
                    strokes.down(p, now_ms);
                } else {
                    strokes.moved(p, now_ms);
                }
                now_ms += 10;
            }
            strokes.up();
        }
        let best = select(&classify(&rasterise(&strokes)), mode, &strokes).best;
        assert_that!(best[0]).is_equal_to(sample["char"].as_str().unwrap_or("missing"));
    }
}

#[test]
fn classification_steps_match_classify_on_probes() {
    for probe in &probes() {
        let mut job = Classification::new(&probe.input);
        let mut steps = 1;
        let scores = loop {
            if let Some(scores) = job.step() {
                break scores;
            }
            steps += 1;
            assert_that!(steps).is_less_than_or_equal_to(Classification::STEPS);
        };

        assert_that!(steps).is_equal_to(Classification::STEPS);
        assert_that!(scores).is_equal_to(classify(&probe.input));
    }
}

#[test]
fn classification_step_after_done_returns_the_same_scores() {
    let raster = [0u8; RASTER * RASTER];
    let mut job = Classification::new(&raster);
    let first = (0..Classification::STEPS).find_map(|_| job.step());

    assert_that!(first).is_equal_to(Some(classify(&raster)));
    assert_that!(job.step()).is_equal_to(first);
}

#[test]
fn classification_of_reports_its_raster() {
    let mut raster = [0u8; RASTER * RASTER];
    raster[100] = 255;
    let job = Classification::new(&raster);

    assert_that!(job.raster()).is_equal_to(&raster);
}
