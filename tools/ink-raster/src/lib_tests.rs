use super::*;
use speculoos::prelude::*;
use theo_ink::{Mode, Point, Strokes, classify, rasterise, select};

/// Two strokes drawing a plus sign.
const PLUS: &str = r#"{"strokes": [[[0.5, 0.1], [0.5, 0.5], [0.5, 0.9]], [[0.1, 0.5], [0.9, 0.5]]], "mode": "sym"}"#;

fn plus() -> Strokes {
    let mut s = Strokes::new();
    s.down(Point { x: 0.5, y: 0.1 }, 0);
    s.moved(Point { x: 0.5, y: 0.5 }, 1);
    s.moved(Point { x: 0.5, y: 0.9 }, 2);
    s.up();
    s.down(Point { x: 0.1, y: 0.5 }, 3);
    s.moved(Point { x: 0.9, y: 0.5 }, 4);
    s.up();
    s
}

fn points(strokes: &Strokes) -> Vec<Vec<Point>> {
    strokes.strokes().map(<[Point]>::to_vec).collect()
}

#[test]
fn parse_line_matches_strokes() {
    let parsed = parse_line(PLUS, 1).expect("valid line");
    assert_that!(points(&parsed)).is_equal_to(points(&plus()));
}

#[test]
fn raster_line_matches_rasterise() {
    let raster = raster_line(PLUS, 1).expect("valid line");
    assert_that!(raster.to_vec()).is_equal_to(rasterise(&plus()).to_vec());
}

#[test]
fn parse_line_malformed_json_is_parse_error() {
    let err = parse_line(r#"{"strokes": [[[0.5"#, 7).expect_err("malformed");
    assert_that!(matches!(err, InkRasterError::Parse { line: 7, .. })).is_true();
    let unknown =
        parse_line(r#"{"strokes": [[[0.5, 0.5]]], "pen": 1}"#, 2).expect_err("unknown field");
    assert_that!(matches!(unknown, InkRasterError::Parse { line: 2, .. })).is_true();
}

#[test]
fn parse_line_empty_strokes_is_error() {
    let none = parse_line(r#"{"strokes": []}"#, 3).expect_err("no stroke");
    assert_that!(matches!(none, InkRasterError::Empty { line: 3, .. })).is_true();
    let pointless = parse_line(r#"{"strokes": [[]]}"#, 4).expect_err("no point");
    assert_that!(matches!(pointless, InkRasterError::Empty { line: 4, .. })).is_true();
}

#[test]
fn parse_line_too_long_is_error() {
    let line = format!(r#"{{"strokes": [[[0.5, 0.5]]]{}}}"#, " ".repeat(MAX_LINE));
    let err = parse_line(&line, 5).expect_err("over 1 MB");
    assert_that!(matches!(err, InkRasterError::TooLong { line: 5, .. })).is_true();
    let many: Vec<String> = (0..=MAX_RAW_POINTS)
        .map(|i| format!("[{}, 0.5]", i % 2))
        .collect();
    let line = format!(r#"{{"strokes": [[{}]]}}"#, many.join(","));
    let err = parse_line(&line, 6).expect_err("over 65 536 points");
    assert_that!(matches!(err, InkRasterError::TooLong { line: 6, .. })).is_true();
}

#[test]
fn parse_line_nine_strokes_is_error() {
    let stroke = "[[0.1, 0.1], [0.9, 0.9]]";
    let line = format!(r#"{{"strokes": [{}]}}"#, [stroke; 9].join(","));
    let err = parse_line(&line, 8).expect_err("nine strokes");
    assert_that!(matches!(
        err,
        InkRasterError::TooManyStrokes { line: 8, .. }
    ))
    .is_true();
    let eight = format!(r#"{{"strokes": [{}]}}"#, [stroke; 8].join(","));
    assert_that!(parse_line(&eight, 9).ok().map(|s| s.strokes().count())).is_equal_to(Some(8));
}

#[test]
fn parse_line_long_input_is_resampled_not_truncated() {
    // Two strokes of 1500 points each: truncation would drop the second.
    let stroke = |y: f32| {
        let pts: Vec<String> = (0..1500)
            .map(|i| format!("[{}, {y}]", i as f32 / 1499.0))
            .collect();
        format!("[{}]", pts.join(","))
    };
    let line = format!(r#"{{"strokes": [{}, {}]}}"#, stroke(0.2), stroke(0.8));
    let parsed = parse_line(&line, 1).expect("valid line");
    let strokes = points(&parsed);
    assert_that!(strokes.len()).is_equal_to(2);
    for s in &strokes {
        assert_that!(s.first().map(|p| p.x)).is_equal_to(Some(0.0));
        assert_that!(s.last().map(|p| p.x > 0.99)).is_equal_to(Some(true));
    }
}

#[test]
fn eval_line_matches_select() {
    let strokes = plus();
    let expected = select(&classify(&rasterise(&strokes)), Mode::Symbols, &strokes).best;
    assert_that!(eval_line(PLUS, 1).expect("valid line")).is_equal_to(expected);
}

#[test]
fn eval_line_without_mode_uses_letters() {
    let line = r#"{"strokes": [[[0.5, 0.1], [0.5, 0.9]]]}"#;
    let strokes = parse_line(line, 1).expect("valid line");
    let expected = select(&classify(&rasterise(&strokes)), Mode::Letters, &strokes).best;
    assert_that!(eval_line(line, 1).expect("valid line")).is_equal_to(expected);
}
