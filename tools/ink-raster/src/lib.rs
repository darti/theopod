//! Runs the board's handwriting code on stroke lines from the training tools.
//!
//! One input line is one character: `{"strokes": [[[x, y], …], …], "mode":
//! "abc" | "123" | "sym"}` with box-relative coordinates (0..1, y down).

use serde::{Deserialize, Serialize};
use snafu::{Backtrace, ResultExt, Snafu, ensure};
use std::io::{BufRead, Write};
use theo_ink::strokes::{MAX_POINTS, MAX_STROKES};
use theo_ink::{Mode, Point, Raster, Strokes, classify, rasterise, select};

/// Longest input line accepted, in bytes.
pub const MAX_LINE: usize = 1 << 20;
/// Most points accepted in one line, before resampling.
pub const MAX_RAW_POINTS: usize = 65_536;

/// Why a line cannot be rasterised or classified.
#[derive(Debug, Snafu)]
pub enum InkRasterError {
    /// The line is not a stroke object.
    #[snafu(display("line {line}: invalid stroke json"))]
    Parse {
        /// 1-based input line.
        line: usize,
        /// The JSON error.
        source: serde_json::Error,
        /// Where it was raised.
        backtrace: Backtrace,
    },
    /// The line has no point.
    #[snafu(display("line {line}: no point"))]
    Empty {
        /// 1-based input line.
        line: usize,
        /// Where it was raised.
        backtrace: Backtrace,
    },
    /// The line is over 1 MB or 65 536 points.
    #[snafu(display("line {line}: over {MAX_LINE} bytes or {MAX_RAW_POINTS} points"))]
    TooLong {
        /// 1-based input line.
        line: usize,
        /// Where it was raised.
        backtrace: Backtrace,
    },
    /// The line has more strokes than the board keeps.
    #[snafu(display("line {line}: more than {MAX_STROKES} strokes"))]
    TooManyStrokes {
        /// 1-based input line.
        line: usize,
        /// Where it was raised.
        backtrace: Backtrace,
    },
    /// Reading the input or writing the output failed.
    #[snafu(display("cannot read the input or write the output"))]
    Io {
        /// The I/O error.
        source: std::io::Error,
        /// Where it was raised.
        backtrace: Backtrace,
    },
}

/// The input mode of a line, as the training tools name it.
#[derive(Debug, Clone, Copy, Deserialize)]
enum InputMode {
    #[serde(rename = "abc")]
    Letters,
    #[serde(rename = "123")]
    Digits,
    #[serde(rename = "sym")]
    Symbols,
}

impl From<InputMode> for Mode {
    fn from(mode: InputMode) -> Mode {
        match mode {
            InputMode::Letters => Mode::Letters,
            InputMode::Digits => Mode::Digits,
            InputMode::Symbols => Mode::Symbols,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    strokes: Vec<Vec<[f32; 2]>>,
    #[serde(default)]
    mode: Option<InputMode>,
}

/// One `eval` output line.
#[derive(Debug, Serialize)]
struct Eval {
    best: [&'static str; 3],
}

/// Parses a line into strokes and its mode (letters when absent).
fn parse(line: &str, line_no: usize) -> Result<(Strokes, Mode), InkRasterError> {
    ensure!(line.len() <= MAX_LINE, TooLongSnafu { line: line_no });
    let input: Input = serde_json::from_str(line).context(ParseSnafu { line: line_no })?;
    let raw: Vec<&[[f32; 2]]> = input
        .strokes
        .iter()
        .filter(|s| !s.is_empty())
        .map(Vec::as_slice)
        .collect();
    let total: usize = raw.iter().map(|s| s.len()).sum();
    ensure!(total > 0, EmptySnafu { line: line_no });
    ensure!(total <= MAX_RAW_POINTS, TooLongSnafu { line: line_no });
    ensure!(
        raw.len() <= MAX_STROKES,
        TooManyStrokesSnafu { line: line_no }
    );

    // Each stroke keeps its ends and a share of the rest proportional to its length.
    let budget = MAX_POINTS - 2 * raw.len();
    let mut strokes = Strokes::new();
    let mut now_ms = 0;
    for stroke in raw {
        let len = stroke.len();
        let keep = if total > MAX_POINTS {
            len.min(2 + len * budget / total)
        } else {
            len
        };
        let picks = (0..keep).filter_map(|k| {
            let i = if keep > 1 {
                (k * (len - 1) + (keep - 1) / 2) / (keep - 1)
            } else {
                0
            };
            stroke.get(i)
        });
        for (k, &[x, y]) in picks.enumerate() {
            let p = Point { x, y };
            if k == 0 {
                strokes.down(p, now_ms);
            } else {
                strokes.moved(p, now_ms);
            }
            now_ms += 1;
        }
        strokes.up();
    }
    let mode = input.mode.map_or(Mode::Letters, Mode::from);
    Ok((strokes, mode))
}

/// Parses one input line into the strokes the board would record.
pub fn parse_line(line: &str, line_no: usize) -> Result<Strokes, InkRasterError> {
    parse(line, line_no).map(|(strokes, _)| strokes)
}

/// Rasterises one input line as the board does.
pub fn raster_line(line: &str, line_no: usize) -> Result<Raster, InkRasterError> {
    parse_line(line, line_no).map(|strokes| rasterise(&strokes))
}

/// Classifies one input line and returns the board's three candidates.
pub fn eval_line(line: &str, line_no: usize) -> Result<[&'static str; 3], InkRasterError> {
    let (strokes, mode) = parse(line, line_no)?;
    Ok(select(&classify(&rasterise(&strokes)), mode, &strokes).best)
}

/// What `run` writes for each input line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// The 784 raster bytes.
    Raster,
    /// One JSON line `{"best": [c1, c2, c3]}`.
    Eval,
}

/// Runs `command` over every line of `input`, stopping at the first error.
pub fn run(
    command: Command,
    input: impl BufRead,
    mut output: impl Write,
) -> Result<(), InkRasterError> {
    for (i, line) in input.lines().enumerate() {
        let line = line.context(IoSnafu)?;
        let line_no = i + 1;
        match command {
            Command::Raster => {
                output
                    .write_all(&raster_line(&line, line_no)?)
                    .context(IoSnafu)?;
            }
            Command::Eval => {
                let best = eval_line(&line, line_no)?;
                let json =
                    serde_json::to_string(&Eval { best }).context(ParseSnafu { line: line_no })?;
                writeln!(output, "{json}").context(IoSnafu)?;
            }
        }
    }
    output.flush().context(IoSnafu)
}

#[cfg(test)]
mod lib_tests;
