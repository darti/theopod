//! `ink-raster raster|eval`: stroke lines on stdin, rasters or candidates on stdout.

use ink_raster::{Command, run};
use std::io::{self, BufWriter};
use std::process::ExitCode;

fn main() -> ExitCode {
    let command = match std::env::args().nth(1).as_deref() {
        Some("raster") => Command::Raster,
        Some("eval") => Command::Eval,
        _ => {
            eprintln!("usage: ink-raster raster|eval < strokes.jsonl");
            return ExitCode::from(2);
        }
    };
    match run(
        command,
        io::stdin().lock(),
        BufWriter::new(io::stdout().lock()),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ink-raster: {e}");
            ExitCode::FAILURE
        }
    }
}
