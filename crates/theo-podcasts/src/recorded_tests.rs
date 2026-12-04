use super::*;
use core::cell::Cell;
use embedded_tls::TlsError;
use futures::executor::block_on;
use std::collections::VecDeque;

/// A connection that answers each operation from a script; running past
/// the script is a test bug.
struct Scripted(VecDeque<Result<usize, TlsError>>);
impl Scripted {
    fn next(&mut self) -> Result<usize, TlsError> {
        self.0.pop_front().expect("operation past the script")
    }
}
impl ErrorType for Scripted {
    type Error = TlsError;
}
impl Read for Scripted {
    async fn read(&mut self, _: &mut [u8]) -> Result<usize, TlsError> {
        self.next()
    }
}
impl Write for Scripted {
    async fn write(&mut self, _: &[u8]) -> Result<usize, TlsError> {
        self.next()
    }
    async fn flush(&mut self) -> Result<(), TlsError> {
        self.next().map(|_| ())
    }
}
fn scripted(steps: impl IntoIterator<Item = Result<usize, TlsError>>) -> Scripted {
    Scripted(steps.into_iter().collect())
}

#[test]
fn read_failing_with_tls_error_records_and_returns_it() {
    // Regression (t-207): reqwless reports this as `Network(Other)`.
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Err(TlsError::DecodeError)]), &last);
    let result = block_on(conn.read(&mut [0; 4]));
    assert!(matches!(result, Err(TlsError::DecodeError)));
    assert!(matches!(last.get(), Some(TlsError::DecodeError)));
}

#[test]
fn read_succeeding_returns_count_and_records_nothing() {
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Ok(4)]), &last);
    assert!(matches!(block_on(conn.read(&mut [0; 4])), Ok(4)));
    assert!(last.get().is_none());
}

#[test]
fn write_failing_records_the_error() {
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Err(TlsError::ConnectionClosed)]), &last);
    assert!(matches!(
        block_on(conn.write(&[1])),
        Err(TlsError::ConnectionClosed)
    ));
    assert!(matches!(last.get(), Some(TlsError::ConnectionClosed)));
}

#[test]
fn flush_failing_records_the_error() {
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Err(TlsError::IoError)]), &last);
    assert!(matches!(block_on(conn.flush()), Err(TlsError::IoError)));
    assert!(matches!(last.get(), Some(TlsError::IoError)));
}

#[test]
fn write_and_flush_succeeding_return_ok_and_record_nothing() {
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Ok(1), Ok(0)]), &last);
    assert!(matches!(block_on(conn.write(&[1])), Ok(1)));
    assert!(matches!(block_on(conn.flush()), Ok(())));
    assert!(last.get().is_none());
}

#[test]
fn operation_succeeding_after_failure_clears_the_stale_error() {
    // Regression (t-207): a swallowed error must not be blamed for a later failure.
    let last = Cell::new(None);
    let mut conn = Recorded::new(scripted([Err(TlsError::DecodeError), Ok(2)]), &last);
    let _ = block_on(conn.read(&mut [0; 4]));
    assert!(matches!(block_on(conn.read(&mut [0; 4])), Ok(2)));
    assert!(last.get().is_none());
}
