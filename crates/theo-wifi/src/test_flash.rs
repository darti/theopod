//! In-RAM NOR flash with fault injection, for the store tests.

use embedded_storage_async::nor_flash::{
    ErrorType, MultiwriteNorFlash, NorFlash, NorFlashError, NorFlashErrorKind, ReadNorFlash,
};

/// Erase size of the simulated flash.
pub(crate) const ERASE: usize = 4096;
/// Write granularity of the simulated flash.
const WORD: usize = 4;

/// A write or erase that the injected fault interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Interrupted;

impl NorFlashError for Interrupted {
    fn kind(&self) -> NorFlashErrorKind {
        NorFlashErrorKind::Other
    }
}

/// RAM flash: erased bytes are 0xFF, a write only clears bits.
#[derive(Clone)]
pub(crate) struct FaultFlash {
    data: std::vec::Vec<u8>,
    ops: usize,
    erases: usize,
    fail_at: Option<usize>,
}

impl FaultFlash {
    /// A fresh erased flash of `pages` pages.
    pub(crate) fn new(pages: usize) -> Self {
        Self {
            data: vec![0xFF; pages * ERASE],
            ops: 0,
            erases: 0,
            fail_at: None,
        }
    }

    /// Makes the `n`-th write or erase from now (0-based) fail.
    pub(crate) fn fail_after(&mut self, n: usize) {
        self.ops = 0;
        self.fail_at = Some(n);
    }

    /// Stops injecting faults.
    pub(crate) fn heal(&mut self) {
        self.fail_at = None;
    }

    /// Writes and erases done since the last `fail_after` or `reset_ops`.
    pub(crate) fn ops(&self) -> usize {
        self.ops
    }

    /// Restarts the operation count.
    pub(crate) fn reset_ops(&mut self) {
        self.ops = 0;
    }

    /// Sectors erased since the last `reset_erases`.
    pub(crate) fn erases(&self) -> usize {
        self.erases
    }

    /// Restarts the count of erased sectors.
    pub(crate) fn reset_erases(&mut self) {
        self.erases = 0;
    }

    /// Overwrites the raw content.
    pub(crate) fn fill(&mut self, byte: u8) {
        self.data.fill(byte);
    }

    /// Counts an operation; whether it must fail.
    fn tick(&mut self) -> bool {
        let fail = self.fail_at == Some(self.ops);
        self.ops += 1;
        fail
    }
}

impl ErrorType for FaultFlash {
    type Error = Interrupted;
}

impl ReadNorFlash for FaultFlash {
    const READ_SIZE: usize = 1;

    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Interrupted> {
        let start = offset as usize;
        let src = self
            .data
            .get(start..start + bytes.len())
            .ok_or(Interrupted)?;
        bytes.copy_from_slice(src);
        Ok(())
    }

    fn capacity(&self) -> usize {
        self.data.len()
    }
}

impl NorFlash for FaultFlash {
    const WRITE_SIZE: usize = WORD;
    const ERASE_SIZE: usize = ERASE;

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Interrupted> {
        let (from, to) = (from as usize, to as usize);
        assert!(
            from.is_multiple_of(ERASE) && to.is_multiple_of(ERASE),
            "unaligned erase"
        );
        let fail = self.tick();
        self.erases += (to - from) / ERASE;
        // A fault erases only the first page of the range.
        let end = if fail { (from + ERASE).min(to) } else { to };
        self.data.get_mut(from..end).ok_or(Interrupted)?.fill(0xFF);
        if fail { Err(Interrupted) } else { Ok(()) }
    }

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Interrupted> {
        let start = offset as usize;
        assert!(
            start.is_multiple_of(WORD) && bytes.len().is_multiple_of(WORD),
            "unaligned write"
        );
        let fail = self.tick();
        // A fault programs only the first half of the words, like a cut supply.
        let done = if fail {
            bytes.len() / WORD / 2 * WORD
        } else {
            bytes.len()
        };
        let dst = self.data.get_mut(start..start + done).ok_or(Interrupted)?;
        for (cell, byte) in dst.iter_mut().zip(bytes) {
            *cell &= byte;
        }
        if fail { Err(Interrupted) } else { Ok(()) }
    }
}

// A write only clears bits, so a word can be rewritten.
impl MultiwriteNorFlash for FaultFlash {}
