//! Sequential AAC access units through the MP4 sample tables.
//!
//! - [`Frames`]: iterator reading each table in pages of a borrowed buffer.
//! - [`Frame`]: where one access unit lies in the file.

use crate::{Error, Fail, Source, be32, be64, mp4::Track, read_exact};

/// Largest access unit accepted, in bytes.
pub const MAX_FRAME_SIZE: u32 = 8192;
/// Most samples one chunk may hold.
const MAX_PER_CHUNK: u32 = 1 << 16;

/// One AAC access unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Position in the track, from 0.
    pub index: u32,
    /// Offset of its first byte in the file.
    pub offset: u64,
    /// Length in bytes.
    pub size: u32,
}

/// Window of fixed-size table entries cached in a page buffer.
struct Table {
    base: u64,
    entry: usize,
    count: u32,
    win_start: u32,
    win_len: u32,
}

impl Table {
    fn new(base: u64, entry: usize, count: u32) -> Self {
        Self {
            base,
            entry,
            count,
            win_start: 0,
            win_len: 0,
        }
    }

    /// Bytes of entry `i`, loading a page starting at it if needed.
    async fn get<'b, S: Source>(
        &mut self,
        src: &mut S,
        buf: &'b mut [u8],
        i: u32,
    ) -> Result<&'b [u8], Error<S::Error>> {
        if i >= self.count {
            return Err(Error::Malformed);
        }
        let cached = i >= self.win_start && i - self.win_start < self.win_len;
        if !cached {
            self.win_len = 0;
            let cap = buf.len() / self.entry;
            if cap == 0 {
                return Err(Error::Malformed);
            }
            let n = cap.min((self.count - i) as usize);
            let bytes = n * self.entry;
            let off = self
                .base
                .checked_add(u64::from(i) * self.entry as u64)
                .ok_or(Error::Malformed)?;
            let dst = buf.get_mut(..bytes).ok_or(Error::Malformed)?;
            read_exact(src, off, dst).await?;
            self.win_start = i;
            self.win_len = n as u32;
        }
        let k = (i - self.win_start) as usize * self.entry;
        buf.get(k..k + self.entry).ok_or(Error::Malformed)
    }
}

/// Iterator over the access units of a [`Track`].
///
/// Each table is read through its own caller-provided page buffer, of any
/// length that holds at least one entry (12 bytes).
pub struct Frames<'a> {
    track: Track,
    stsz_page: &'a mut [u8],
    stsc_page: &'a mut [u8],
    stco_page: &'a mut [u8],
    stsz: Table,
    stsc: Table,
    stco: Table,
    index: u32,
    offset: u64,
    chunk: u32,
    in_chunk: u32,
    per_chunk: u32,
    run: u32,
    run_end: u32,
    pending: bool,
}

impl<'a> Frames<'a> {
    /// Starts at the first frame of `track`.
    pub fn new(
        track: &Track,
        stsz_page: &'a mut [u8],
        stsc_page: &'a mut [u8],
        stco_page: &'a mut [u8],
    ) -> Self {
        let stco_entry = if track.stco_wide { 8 } else { 4 };
        Self {
            stsz: Table::new(track.stsz_off, 4, track.samples),
            stsc: Table::new(track.stsc_off, 12, track.stsc_count),
            stco: Table::new(track.stco_off, stco_entry, track.stco_count),
            track: track.clone(),
            stsz_page,
            stsc_page,
            stco_page,
            index: 0,
            offset: 0,
            chunk: 0,
            in_chunk: 0,
            per_chunk: 0,
            run: 0,
            run_end: 0,
            pending: true,
        }
    }

    async fn size_at<S: Source>(&mut self, src: &mut S, i: u32) -> Result<u32, Error<S::Error>> {
        let size = if self.track.stsz_fixed != 0 {
            self.track.stsz_fixed
        } else {
            let b = self.stsz.get(src, &mut *self.stsz_page, i).await?;
            be32(b, 0)?
        };
        if size > MAX_FRAME_SIZE {
            return Err(Error::Malformed);
        }
        Ok(size)
    }

    async fn chunk_offset<S: Source>(
        &mut self,
        src: &mut S,
        i: u32,
    ) -> Result<u64, Error<S::Error>> {
        let b = self.stco.get(src, &mut *self.stco_page, i).await?;
        Ok(if self.track.stco_wide {
            be64(b, 0)?
        } else {
            u64::from(be32(b, 0)?)
        })
    }

    /// `(first_chunk (1-based), samples_per_chunk)` of `stsc` entry `r`.
    async fn run_entry<S: Source>(
        &mut self,
        src: &mut S,
        r: u32,
    ) -> Result<(u32, u32), Error<S::Error>> {
        let b = self.stsc.get(src, &mut *self.stsc_page, r).await?;
        let first = be32(b, 0)?;
        let per = be32(b, 4)?;
        // Regression (t-198): an empty run made `next` walk the chunk table
        // one chunk per step, up to the file size, deaf to STOP.
        if first == 0 || per == 0 || per > MAX_PER_CHUNK {
            return Err(Error::Malformed);
        }
        Ok((first, per))
    }

    /// First chunk (0-based) of run `r + 1`, if there is one.
    async fn run_end_of<S: Source>(
        &mut self,
        src: &mut S,
        r: u32,
        first: u32,
    ) -> Result<u32, Error<S::Error>> {
        if r + 1 >= self.track.stsc_count {
            return Ok(u32::MAX);
        }
        let (next, _) = self.run_entry(src, r + 1).await?;
        if next <= first {
            return Err(Error::Malformed);
        }
        Ok(next - 1)
    }

    async fn load_run<S: Source>(&mut self, src: &mut S, r: u32) -> Result<(), Error<S::Error>> {
        let (first, per) = self.run_entry(src, r).await?;
        self.run_end = self.run_end_of(src, r, first).await?;
        self.per_chunk = per;
        self.run = r;
        Ok(())
    }

    /// Positions the iterator so that [`Frames::next`] returns frame `index`.
    ///
    /// `index` is clamped to the sample count, which ends the iteration.
    pub async fn seek<S: Source>(
        &mut self,
        src: &mut S,
        index: u32,
    ) -> Result<(), Error<S::Error>> {
        self.pending = true;
        let samples = self.track.samples;
        let target = u64::from(index.min(samples));
        if target == u64::from(samples) {
            self.index = samples;
            self.pending = false;
            return Ok(());
        }
        let mut acc = 0u64;
        let mut r = 0u32;
        let (chunk, in_chunk, per, run_end) = loop {
            if r >= self.track.stsc_count {
                return Err(Error::Malformed);
            }
            let (first, per) = self.run_entry(src, r).await?;
            if r == 0 && first != 1 {
                return Err(Error::Malformed);
            }
            let next = self.run_end_of(src, r, first).await?;
            let chunks = if next == u32::MAX {
                u64::from(self.track.stco_count)
                    .checked_sub(u64::from(first - 1))
                    .ok_or(Error::Malformed)?
            } else {
                u64::from(next - (first - 1))
            };
            let in_run = chunks * u64::from(per);
            if target < acc + in_run {
                let k = target - acc;
                let per64 = u64::from(per);
                // `per > 0` here: `in_run > k >= 0`.
                let chunk = u64::from(first - 1) + k / per64;
                break (chunk as u32, (k % per64) as u32, per, next);
            }
            acc += in_run;
            r += 1;
        };
        let mut offset = self.chunk_offset(src, chunk).await?;
        let first_in_chunk = index.min(samples) - in_chunk;
        if self.track.stsz_fixed != 0 {
            offset = offset
                .checked_add(u64::from(self.track.stsz_fixed) * u64::from(in_chunk))
                .ok_or(Error::Malformed)?;
        } else {
            for i in first_in_chunk..first_in_chunk + in_chunk {
                // Regression (t-198): a `co64` offset near `u64::MAX` wrapped.
                offset = offset
                    .checked_add(u64::from(self.size_at(src, i).await?))
                    .ok_or(Error::Malformed)?;
            }
        }
        self.offset = offset;
        self.chunk = chunk;
        self.in_chunk = in_chunk;
        self.per_chunk = per;
        self.run = r;
        self.run_end = run_end;
        self.index = index.min(samples);
        self.pending = false;
        Ok(())
    }

    /// Returns the next access unit, or `None` after the last.
    pub async fn next<S: Source>(&mut self, src: &mut S) -> Result<Option<Frame>, Error<S::Error>> {
        if self.pending {
            self.seek(src, 0).await?;
        }
        if self.index >= self.track.samples {
            return Ok(None);
        }
        while self.in_chunk >= self.per_chunk {
            self.chunk = self.chunk.checked_add(1).ok_or(Fail::Malformed)?;
            if self.chunk >= self.track.stco_count {
                self.pending = true;
                return Err(Error::Malformed);
            }
            if self.chunk >= self.run_end {
                self.load_run(src, self.run.saturating_add(1)).await?;
            }
            self.offset = self.chunk_offset(src, self.chunk).await?;
            self.in_chunk = 0;
        }
        let size = self.size_at(src, self.index).await?;
        let end = self
            .offset
            .checked_add(u64::from(size))
            .ok_or(Error::Malformed)?;
        if end > self.track.file_len {
            return Err(Error::Malformed);
        }
        let frame = Frame {
            index: self.index,
            offset: self.offset,
            size,
        };
        self.index += 1;
        self.in_chunk += 1;
        self.offset = end;
        Ok(Some(frame))
    }
}
