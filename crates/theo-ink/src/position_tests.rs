use crate::select::select;
use crate::strokes::{Point, Strokes};
use crate::{CLASS_COUNT, Class, Mode};
use serde_json::Value;
use speculoos::prelude::*;

fn strokes(value: &Value) -> Strokes {
    let mut s = Strokes::new();
    for stroke in value.as_array().into_iter().flatten() {
        for (i, q) in stroke.as_array().into_iter().flatten().enumerate() {
            let x = q[0].as_f64().unwrap_or(f64::NAN) as f32;
            let y = q[1].as_f64().unwrap_or(f64::NAN) as f32;
            if i == 0 {
                s.down(Point { x, y }, 0)
            } else {
                s.moved(Point { x, y }, i as u64)
            }
        }
        s.up();
    }
    s
}

#[test]
fn position_cases_match_fixture() {
    let cases: Value = serde_json::from_str(include_str!("../tests/fixtures/position_cases.json"))
        .unwrap_or_default();
    let cases = cases.as_array().cloned().unwrap_or_default();
    assert_that!(cases.len()).is_greater_than_or_equal_to(6);
    for case in &cases {
        let mode = match case["mode"].as_str() {
            Some("123") => Mode::Digits,
            Some("sym") => Mode::Symbols,
            _ => Mode::Letters,
        };
        let best = Class::ALL
            .iter()
            .copied()
            .find(|c| Some(c.name()) == case["best"].as_str());
        assert_that!(best).is_some();
        let mut scores = [0.0; CLASS_COUNT];
        if let Some(best) = best {
            scores[best.index()] = 1.0;
        }
        let got = select(&scores, mode, &strokes(&case["strokes"]));
        assert_that!(got.best[0])
            .named(case["name"].as_str().unwrap_or("?"))
            .is_equal_to(case["expect"].as_str().unwrap_or(""));
    }
}
