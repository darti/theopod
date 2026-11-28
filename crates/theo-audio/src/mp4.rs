//! Minimal MP4 reader for one AAC track.
//!
//! - [`open`]: walks the boxes and records where the sample tables are.
//! - [`Track`]: stream parameters and table positions.
//!
//! Only headers are read, in reads of at most 64 bytes (the `esds` box in one
//! read of at most 256). The sample tables stay on the source.

use crate::{Error, Fail, Source, be32, be64, read_exact};

const MAX_ESDS: usize = 256;
const MAX_TOP_BOXES: u32 = 256;
const MAX_CHILD_BOXES: u32 = 1024;
/// Tracks examined before giving up: each `find` restarts its box budget.
const MAX_TRAKS: u32 = 16;

/// AAC track of an MP4 file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Output rate in Hz, from the `AudioSpecificConfig`.
    pub sample_rate: u32,
    /// Channel count.
    pub channels: u8,
    /// Ticks per second of [`Track::duration`] (`mdhd`).
    pub timescale: u32,
    /// Length in `timescale` ticks (`mdhd`).
    pub duration: u64,
    /// Number of access units (`stsz`).
    pub samples: u32,
    /// `AudioSpecificConfig` (`esds` decoder-specific info).
    pub asc: [u8; 16],
    /// Valid bytes of [`Track::asc`].
    pub asc_len: u8,
    pub(crate) file_len: u64,
    pub(crate) stsz_off: u64,
    pub(crate) stsz_fixed: u32,
    pub(crate) stsc_off: u64,
    pub(crate) stsc_count: u32,
    pub(crate) stco_off: u64,
    pub(crate) stco_count: u32,
    pub(crate) stco_wide: bool,
}

/// Header of one box.
#[derive(Clone, Copy)]
struct BoxHdr {
    typ: [u8; 4],
    payload: u64,
    end: u64,
}

impl BoxHdr {
    fn payload_len(&self) -> u64 {
        self.end - self.payload
    }
}

/// Reads the header of the box at `pos`, or `None` at `end`.
async fn next_box<S: Source>(
    src: &mut S,
    pos: u64,
    end: u64,
) -> Result<Option<BoxHdr>, Error<S::Error>> {
    if pos >= end {
        return Ok(None);
    }
    if end - pos < 8 {
        return Err(Error::Malformed);
    }
    let mut h = [0u8; 16];
    let (head, _) = h.split_at_mut(8);
    read_exact(src, pos, head).await?;
    let size32 = be32(&h, 0)?;
    let typ = [h[4], h[5], h[6], h[7]];
    let (hdr_len, size) = match size32 {
        0 => (8, end - pos),
        1 => {
            if end - pos < 16 {
                return Err(Error::Malformed);
            }
            let (_, ext) = h.split_at_mut(8);
            read_exact(src, pos + 8, ext).await?;
            (16, be64(&h, 8)?)
        }
        n => (8, u64::from(n)),
    };
    if size < hdr_len {
        return Err(Error::Malformed);
    }
    let mut box_end = pos.checked_add(size).ok_or(Error::Malformed)?;
    if box_end > end {
        // A download cut inside `mdat` is still a readable prefix.
        if &typ == b"mdat" {
            box_end = end;
        } else {
            return Err(Error::Malformed);
        }
    }
    Ok(Some(BoxHdr {
        typ,
        payload: pos + hdr_len,
        end: box_end,
    }))
}

/// Finds the first box of type `typ` in `[pos, end)`.
async fn find<S: Source>(
    src: &mut S,
    mut pos: u64,
    end: u64,
    typ: &[u8; 4],
    limit: u32,
) -> Result<Option<BoxHdr>, Error<S::Error>> {
    for _ in 0..limit {
        match next_box(src, pos, end).await? {
            None => return Ok(None),
            Some(b) if &b.typ == typ => return Ok(Some(b)),
            Some(b) => pos = b.end,
        }
    }
    Err(Error::Malformed)
}

async fn require<S: Source>(
    src: &mut S,
    b: &BoxHdr,
    typ: &[u8; 4],
) -> Result<BoxHdr, Error<S::Error>> {
    find(src, b.payload, b.end, typ, MAX_CHILD_BOXES)
        .await?
        .ok_or(Error::Malformed)
}

/// Reads the AAC track of the MP4 file of `len` bytes behind `src`.
pub async fn open<S: Source>(src: &mut S, len: u64) -> Result<Track, Error<S::Error>> {
    let moov = find(src, 0, len, b"moov", MAX_TOP_BOXES)
        .await?
        .ok_or(Error::Malformed)?;
    let mut pos = moov.payload;
    // Regression (t-198): without a total, a `moov` of tiny non-audio tracks
    // kept the player reading the card until the end of the file.
    for _ in 0..MAX_TRAKS {
        let Some(trak) = find(src, pos, moov.end, b"trak", MAX_CHILD_BOXES).await? else {
            break;
        };
        if let Some(track) = parse_trak(src, &trak, len).await? {
            return Ok(track);
        }
        pos = trak.end;
    }
    Err(Error::Unsupported)
}

/// Parses a `trak`; `None` if it is not an AAC audio track.
async fn parse_trak<S: Source>(
    src: &mut S,
    trak: &BoxHdr,
    len: u64,
) -> Result<Option<Track>, Error<S::Error>> {
    let mdia = require(src, trak, b"mdia").await?;
    let hdlr = require(src, &mdia, b"hdlr").await?;
    if hdlr.payload_len() < 12 {
        return Err(Error::Malformed);
    }
    let mut h = [0u8; 12];
    read_exact(src, hdlr.payload, &mut h).await?;
    if &h[8..12] != b"soun" {
        return Ok(None);
    }

    let mdhd = require(src, &mdia, b"mdhd").await?;
    let mut m = [0u8; 32];
    let want = (mdhd.payload_len()).min(32) as usize;
    let (mbuf, _) = m.split_at_mut(want);
    read_exact(src, mdhd.payload, mbuf).await?;
    let (timescale, duration) = match m[0] {
        0 if want >= 20 => (be32(&m, 12)?, u64::from(be32(&m, 16)?)),
        1 if want >= 32 => (be32(&m, 20)?, be64(&m, 24)?),
        _ => return Err(Error::Malformed),
    };

    let minf = require(src, &mdia, b"minf").await?;
    let stbl = require(src, &minf, b"stbl").await?;

    // stsd: first entry must be mp4a with an esds.
    let stsd = require(src, &stbl, b"stsd").await?;
    if stsd.payload_len() < 8 {
        return Err(Error::Malformed);
    }
    let mut d = [0u8; 8];
    read_exact(src, stsd.payload, &mut d).await?;
    if be32(&d, 4)? == 0 {
        return Err(Error::Malformed);
    }
    let Some(entry) = next_box(src, stsd.payload + 8, stsd.end).await? else {
        return Err(Error::Malformed);
    };
    if &entry.typ != b"mp4a" {
        return Ok(None);
    }
    if entry.payload_len() < 28 {
        return Err(Error::Malformed);
    }
    let mut e = [0u8; 28];
    read_exact(src, entry.payload, &mut e).await?;
    let version = u16::from_be_bytes([e[8], e[9]]);
    let child_start = match version {
        0 => entry.payload + 28,
        1 => entry.payload + 28 + 16,
        _ => return Ok(None),
    };
    let entry_channels = u16::from_be_bytes([e[16], e[17]]);
    let entry_rate = be32(&e, 24)? >> 16;
    let Some(esds) = find(src, child_start, entry.end, b"esds", MAX_CHILD_BOXES).await? else {
        return Ok(None);
    };
    let esds_len = usize::try_from(esds.payload_len()).map_err(|_| Error::Malformed)?;
    if esds_len > MAX_ESDS {
        return Err(Error::Malformed);
    }
    let mut buf = [0u8; MAX_ESDS];
    let esds_bytes = buf.get_mut(..esds_len).ok_or(Error::Malformed)?;
    read_exact(src, esds.payload, esds_bytes).await?;
    let (asc, asc_len) = parse_esds(esds_bytes)?;
    let (sample_rate, channels) = parse_asc(asc.get(..asc_len).unwrap_or(&[]))
        .map(|(r, c)| (r, if c == 0 { entry_channels } else { c.into() }))
        .unwrap_or((entry_rate, entry_channels));
    if sample_rate == 0 || channels == 0 || channels > 8 {
        return Err(Error::Unsupported);
    }

    // stsz
    let stsz = require(src, &stbl, b"stsz").await?;
    if stsz.payload_len() < 12 {
        return Err(Error::Malformed);
    }
    let mut z = [0u8; 12];
    read_exact(src, stsz.payload, &mut z).await?;
    let fixed = be32(&z, 4)?;
    let samples = be32(&z, 8)?;
    if fixed == 0 {
        let table = u64::from(samples) * 4;
        if stsz.payload_len() - 12 < table {
            return Err(Error::Malformed);
        }
    } else if fixed > crate::frames::MAX_FRAME_SIZE {
        return Err(Error::Malformed);
    }

    // stsc
    let stsc = require(src, &stbl, b"stsc").await?;
    if stsc.payload_len() < 8 {
        return Err(Error::Malformed);
    }
    let mut c = [0u8; 8];
    read_exact(src, stsc.payload, &mut c).await?;
    let stsc_count = be32(&c, 4)?;
    if stsc.payload_len() - 8 < u64::from(stsc_count) * 12 {
        return Err(Error::Malformed);
    }

    // stco or co64
    let (stco, wide) = match find(src, stbl.payload, stbl.end, b"stco", MAX_CHILD_BOXES).await? {
        Some(b) => (b, false),
        None => (require(src, &stbl, b"co64").await?, true),
    };
    if stco.payload_len() < 8 {
        return Err(Error::Malformed);
    }
    read_exact(src, stco.payload, &mut c).await?;
    let stco_count = be32(&c, 4)?;
    let entry_size = if wide { 8 } else { 4 };
    if stco.payload_len() - 8 < u64::from(stco_count) * entry_size {
        return Err(Error::Malformed);
    }
    if samples > 0 && (stsc_count == 0 || stco_count == 0) {
        return Err(Error::Malformed);
    }

    let mut out = [0u8; 16];
    if let (Some(dst), Some(src_b)) = (out.get_mut(..asc_len), asc.get(..asc_len)) {
        dst.copy_from_slice(src_b);
    }
    Ok(Some(Track {
        sample_rate,
        channels: channels as u8,
        timescale,
        duration,
        samples,
        asc: out,
        asc_len: asc_len as u8,
        file_len: len,
        stsz_off: stsz.payload + 12,
        stsz_fixed: fixed,
        stsc_off: stsc.payload + 8,
        stsc_count,
        stco_off: stco.payload + 8,
        stco_count,
        stco_wide: wide,
    }))
}

/// Byte cursor over a descriptor buffer.
struct Cursor<'a> {
    b: &'a [u8],
    p: usize,
}

impl Cursor<'_> {
    fn u8(&mut self) -> Result<u8, Fail> {
        let v = *self.b.get(self.p).ok_or(Fail::Malformed)?;
        self.p += 1;
        Ok(v)
    }

    fn skip(&mut self, n: usize) -> Result<(), Fail> {
        self.p = self.p.checked_add(n).ok_or(Fail::Malformed)?;
        if self.p > self.b.len() {
            return Err(Fail::Malformed);
        }
        Ok(())
    }

    /// MPEG-4 descriptor length: up to four 7-bit groups.
    fn varlen(&mut self) -> Result<usize, Fail> {
        let mut n = 0usize;
        for _ in 0..4 {
            let b = self.u8()?;
            n = (n << 7) | usize::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Ok(n);
            }
        }
        Err(Fail::Malformed)
    }
}

/// Extracts the decoder-specific info from an `esds` payload.
fn parse_esds(b: &[u8]) -> Result<([u8; 16], usize), Fail> {
    let mut c = Cursor { b, p: 4 };
    if c.u8()? != 0x03 {
        return Err(Fail::Malformed);
    }
    c.varlen()?;
    c.skip(2)?;
    let flags = c.u8()?;
    if flags & 0x80 != 0 {
        c.skip(2)?;
    }
    if flags & 0x40 != 0 {
        let n = usize::from(c.u8()?);
        c.skip(n)?;
    }
    if flags & 0x20 != 0 {
        c.skip(2)?;
    }
    if c.u8()? != 0x04 {
        return Err(Fail::Malformed);
    }
    c.varlen()?;
    // 0x40: MPEG-4 audio; 0x66..=0x68: MPEG-2 AAC. 0x6B (MP3) is not AAC.
    let object = c.u8()?;
    if object != 0x40 && !(0x66..=0x68).contains(&object) {
        return Err(Fail::Unsupported);
    }
    c.skip(12)?;
    if c.u8()? != 0x05 {
        return Err(Fail::Malformed);
    }
    let n = c.varlen()?;
    if n == 0 {
        return Err(Fail::Malformed);
    }
    if n > 16 {
        return Err(Fail::Unsupported);
    }
    let s = b.get(c.p..c.p + n).ok_or(Fail::Malformed)?;
    let mut asc = [0u8; 16];
    asc.get_mut(..n).ok_or(Fail::Malformed)?.copy_from_slice(s);
    Ok((asc, n))
}

const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];
const CHANNELS: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 8];

/// Reads the rate and channel configuration (0 if unspecified) of an ASC.
fn parse_asc(asc: &[u8]) -> Option<(u32, u8)> {
    let mut bit = 0usize;
    let mut take = |n: usize| -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *asc.get(bit / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - bit % 8)) & 1);
            bit += 1;
        }
        Some(v)
    };
    if take(5)? == 31 {
        take(6)?;
    }
    let rate = match take(4)? {
        15 => take(24)?,
        i => *RATES.get(i as usize)?,
    };
    let channels = *CHANNELS.get(take(4)? as usize)?;
    Some((rate, channels))
}
