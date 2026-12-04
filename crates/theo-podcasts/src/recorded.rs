//! A connection wrapper that keeps the transport's own errors (t-207).
//!
//! reqwless flattens an embedded-tls error into `Network(ErrorKind)`: every
//! non-I/O `TlsError` (a bad record, a closed session) reads as
//! `Network(Other)`. Wrapping the TLS connection keeps the original error,
//! so the firmware can log what actually ended a body.
use core::cell::Cell;
use embedded_io_async::{ErrorType, Read, Write};

/// Holds the outcome of the wrapped connection's latest operation.
///
/// After each `read`, `write` or `flush`, the shared cell holds that
/// operation's error, or `None` if it succeeded: an error that reqwless
/// swallowed cannot be blamed for a later, unrelated failure. Requires a
/// `Copy` error type, as `TlsError` is.
pub struct Recorded<'f, C: ErrorType> {
    inner: C,
    last: &'f Cell<Option<C::Error>>,
}

impl<'f, C: ErrorType> Recorded<'f, C>
where
    C::Error: Copy,
{
    /// Wraps `inner`, recording each operation's outcome in `last`.
    pub fn new(inner: C, last: &'f Cell<Option<C::Error>>) -> Self {
        Self { inner, last }
    }

    fn keep<T>(&self, result: Result<T, C::Error>) -> Result<T, C::Error> {
        self.last.set(result.as_ref().err().copied());
        result
    }
}

impl<C: ErrorType> core::fmt::Debug for Recorded<'_, C> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Recorded").finish_non_exhaustive()
    }
}

impl<C: ErrorType> ErrorType for Recorded<'_, C> {
    type Error = C::Error;
}

impl<C: Read> Read for Recorded<'_, C>
where
    C::Error: Copy,
{
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let result = self.inner.read(buf).await;
        self.keep(result)
    }
}

impl<C: Write> Write for Recorded<'_, C>
where
    C::Error: Copy,
{
    async fn write(&mut self, buf: &[u8]) -> Result<usize, Self::Error> {
        let result = self.inner.write(buf).await;
        self.keep(result)
    }

    async fn flush(&mut self) -> Result<(), Self::Error> {
        let result = self.inner.flush().await;
        self.keep(result)
    }
}

#[cfg(test)]
#[path = "recorded_tests.rs"]
mod tests;
