//! Test fixtures: an in-memory source and an MP4 builder.

use std::{vec, vec::Vec};

use crate::Source;

pub use embassy_futures::block_on;

/// In-memory file that records its largest read.
pub struct VecSource {
    pub data: Vec<u8>,
    pub max_read: usize,
}

impl VecSource {
    pub fn new(data: Vec<u8>) -> Self {
        Self { data, max_read: 0 }
    }
}

impl Source for VecSource {
    type Error = ();

    async fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, ()> {
        self.max_read = self.max_read.max(buf.len());
        let Ok(start) = usize::try_from(offset) else {
            return Ok(0);
        };
        let Some(rest) = self.data.get(start..) else {
            return Ok(0);
        };
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        Ok(n)
    }
}

pub fn boxed(typ: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut v = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ);
    v.extend_from_slice(payload);
    v
}

pub fn full(typ: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
    let mut p = vec![version, 0, 0, 0];
    p.extend_from_slice(body);
    boxed(typ, &p)
}

fn be(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

/// How to lay out a fixture file.
#[derive(Clone)]
pub struct Spec {
    pub sizes: Vec<u32>,
    pub per_chunk: Vec<u32>,
    pub co64: bool,
    /// `stsz` sample_size field (sizes are then ignored for the table).
    pub fixed: Option<u32>,
    pub moov_last: bool,
    /// Video tracks before the audio one.
    pub video_traks: usize,
    /// AudioSpecificConfig bytes.
    pub asc: Vec<u8>,
    pub mdhd_v1: bool,
}

impl Spec {
    /// 48 kHz stereo AAC, 10 samples in chunks of 3, 3, 4 (no, 2, 2, 3, 3).
    pub fn new(sizes: &[u32], per_chunk: &[u32]) -> Self {
        Self {
            sizes: sizes.to_vec(),
            per_chunk: per_chunk.to_vec(),
            co64: false,
            fixed: None,
            moov_last: false,
            video_traks: 0,
            asc: vec![0x11, 0x90],
            mdhd_v1: false,
        }
    }

    pub fn sample_bytes(&self) -> Vec<Vec<u8>> {
        self.sizes
            .iter()
            .enumerate()
            .map(|(i, &s)| vec![(i % 251) as u8 + 1; s as usize])
            .collect()
    }

    fn esds(&self) -> Vec<u8> {
        let asc_len = self.asc.len();
        let mut dec = vec![0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        dec.push(0x05);
        dec.push(asc_len as u8);
        dec.extend_from_slice(&self.asc);
        let mut es = vec![0, 1, 0, 0x04, dec.len() as u8];
        es.extend_from_slice(&dec);
        es.extend_from_slice(&[0x06, 0x01, 0x02]);
        let mut body = vec![0x03, es.len() as u8];
        body.extend_from_slice(&es);
        full(b"esds", 0, &body)
    }

    fn audio_trak(&self, chunk_offsets: &[u64]) -> Vec<u8> {
        let mut mdhd = Vec::new();
        if self.mdhd_v1 {
            mdhd.extend_from_slice(&[0; 16]);
            mdhd.extend_from_slice(&be(48_000));
            mdhd.extend_from_slice(&(1_234_567_890_123u64).to_be_bytes());
        } else {
            mdhd.extend_from_slice(&[0; 8]);
            mdhd.extend_from_slice(&be(48_000));
            mdhd.extend_from_slice(&be(480_000));
        }
        mdhd.extend_from_slice(&[0; 4]);
        let mdhd = full(b"mdhd", u8::from(self.mdhd_v1), &mdhd);
        let mut h = vec![0; 4];
        h.extend_from_slice(b"soun");
        h.extend_from_slice(&[0; 13]);
        let hdlr = full(b"hdlr", 0, &h);

        let mut entry = vec![0u8; 6];
        entry.extend_from_slice(&[0, 1]);
        entry.extend_from_slice(&[0; 8]);
        entry.extend_from_slice(&[0, 2, 0, 16, 0, 0, 0, 0]);
        entry.extend_from_slice(&be(48_000 << 16));
        entry.extend_from_slice(&self.esds());
        let mut stsd = be(1).to_vec();
        stsd.extend_from_slice(&boxed(b"mp4a", &entry));
        let stsd = full(b"stsd", 0, &stsd);

        let mut z = be(self.fixed.unwrap_or(0)).to_vec();
        z.extend_from_slice(&be(self.sizes.len() as u32));
        if self.fixed.is_none() {
            for s in &self.sizes {
                z.extend_from_slice(&be(*s));
            }
        }
        let stsz = full(b"stsz", 0, &z);

        let mut runs: Vec<(u32, u32)> = Vec::new();
        for (i, &spc) in self.per_chunk.iter().enumerate() {
            if runs.last().map(|r| r.1) != Some(spc) {
                runs.push((i as u32 + 1, spc));
            }
        }
        let mut c = be(runs.len() as u32).to_vec();
        for (first, spc) in runs {
            c.extend_from_slice(&be(first));
            c.extend_from_slice(&be(spc));
            c.extend_from_slice(&be(1));
        }
        let stsc = full(b"stsc", 0, &c);

        let mut o = be(chunk_offsets.len() as u32).to_vec();
        for &off in chunk_offsets {
            if self.co64 {
                o.extend_from_slice(&off.to_be_bytes());
            } else {
                o.extend_from_slice(&be(off as u32));
            }
        }
        let stco = full(if self.co64 { b"co64" } else { b"stco" }, 0, &o);

        let stbl = boxed(b"stbl", &[stsd, stsz, stsc, stco].concat());
        let minf = boxed(b"minf", &stbl);
        let mdia = boxed(b"mdia", &[mdhd, hdlr, minf].concat());
        boxed(b"trak", &mdia)
    }

    fn video_trak() -> Vec<u8> {
        let mut h = vec![0; 4];
        h.extend_from_slice(b"vide");
        h.extend_from_slice(&[0; 13]);
        let hdlr = full(b"hdlr", 0, &h);
        boxed(b"trak", &boxed(b"mdia", &hdlr))
    }

    fn moov(&self, chunk_offsets: &[u64]) -> Vec<u8> {
        let mut p = Vec::new();
        for _ in 0..self.video_traks {
            p.extend_from_slice(&Self::video_trak());
        }
        p.extend_from_slice(&self.audio_trak(chunk_offsets));
        boxed(b"moov", &p)
    }

    /// The file, and the offset of each sample.
    pub fn build(&self) -> (Vec<u8>, Vec<u64>) {
        let mut head = boxed(b"ftyp", b"M4A \0\0\0\0M4A mp42");
        head.extend_from_slice(&boxed(b"free", &[0; 5]));
        let samples = self.sample_bytes();
        let mdat_payload: Vec<u8> = samples.concat();
        let size_of_moov = self.moov(&vec![0; self.per_chunk.len()]).len() as u64;
        let mdat_start = head.len() as u64 + if self.moov_last { 0 } else { size_of_moov } + 8;
        let (mut offsets, mut chunk_offsets) = (Vec::new(), Vec::new());
        let mut at = mdat_start;
        let mut i = 0;
        for &spc in &self.per_chunk {
            chunk_offsets.push(at);
            for _ in 0..spc {
                offsets.push(at);
                at += u64::from(self.sizes[i]);
                i += 1;
            }
        }
        let moov = self.moov(&chunk_offsets);
        let mut file = head;
        if !self.moov_last {
            file.extend_from_slice(&moov);
        }
        file.extend_from_slice(&boxed(b"mdat", &mdat_payload));
        if self.moov_last {
            file.extend_from_slice(&moov);
        }
        (file, offsets)
    }
}
