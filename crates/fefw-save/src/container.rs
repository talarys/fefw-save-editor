use std::io::Read;

use crate::error::{Result, SaveError};
use crate::hash::fnv1_32;

pub const MAGIC: u32 = 0xCDEF_BCDD;
const HEADER_LEN: usize = 0x100;
const FRAME_AT: usize = 0x124;
const ZSTD_LEVEL: i32 = 12;
/// Largest payload accepted after decompression (real saves are a few MiB).
const MAX_PAYLOAD: usize = 256 << 20;

/// A slot file: the 0x100-byte header and the decompressed payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotFile {
    pub header: [u8; HEADER_LEN],
    pub payload: Vec<u8>,
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    if let Some(s) = b.get_mut(at..at + 4) {
        s.copy_from_slice(&v.to_le_bytes());
    }
}

impl SlotFile {
    pub fn read(raw: &[u8]) -> Result<SlotFile> {
        if raw.len() < FRAME_AT
            || u32_at(raw, 0) != Some(MAGIC)
            || u32_at(raw, 0x104) != Some(MAGIC)
        {
            return Err(SaveError::NotASave);
        }
        let corrupt = || SaveError::Corrupt("truncated slot file".into());
        if u32_at(raw, 0x08).ok_or_else(corrupt)? != fnv1_32(&raw[0x20..HEADER_LEN]) {
            return Err(SaveError::Checksum { what: "header" });
        }
        let total = u32_at(raw, 0x100).ok_or_else(corrupt)? as usize;
        if total != raw.len() - 0x104 {
            return Err(SaveError::Corrupt(
                "file length does not match header".into(),
            ));
        }
        let size = u32_at(raw, 0x108).ok_or_else(corrupt)? as usize;
        let body = FRAME_AT
            .checked_add(size)
            .and_then(|end| raw.get(FRAME_AT..end))
            .ok_or_else(corrupt)?;
        let payload = if u32_at(raw, 0x110) == Some(3) {
            let mut out = Vec::new();
            let dec = zstd::stream::Decoder::new(body)
                .map_err(|e| SaveError::Corrupt(format!("zstd: {e}")))?;
            // read one byte past the cap to tell "exactly at the cap" from "over it"
            dec.take(MAX_PAYLOAD as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| SaveError::Corrupt(format!("zstd: {e}")))?;
            if out.len() > MAX_PAYLOAD {
                return Err(SaveError::Corrupt(format!(
                    "payload larger than {} MiB",
                    MAX_PAYLOAD >> 20
                )));
            }
            out
        } else {
            body.to_vec()
        };
        if u32_at(raw, 0x10C).ok_or_else(corrupt)? != fnv1_32(&payload) {
            return Err(SaveError::Checksum { what: "payload" });
        }
        let mut header = [0u8; HEADER_LEN];
        header.copy_from_slice(&raw[..HEADER_LEN]);
        Ok(SlotFile { header, payload })
    }

    /// The payload as `to_bytes` writes it: embedded-save checksums recomputed.
    pub fn hashed_payload(&self) -> Vec<u8> {
        let mut payload = self.payload.clone();
        fix_embedded_hashes(&mut payload);
        payload
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        let payload = self.hashed_payload();
        let frame = zstd::bulk::compress(&payload, ZSTD_LEVEL)
            .map_err(|e| SaveError::Corrupt(format!("zstd: {e}")))?;
        let mut out = vec![0u8; FRAME_AT + frame.len()];
        out[..HEADER_LEN].copy_from_slice(&self.header);
        if self.header[0x24] == 15 && payload.len() > 16 {
            out[0x26] = payload[14];
            out[0x27] = payload[15];
        }
        let h = fnv1_32(&out[0x20..HEADER_LEN]);
        put_u32(&mut out, 0x08, h);
        let total = (out.len() - 0x104) as u32;
        put_u32(&mut out, 0x100, total);
        put_u32(&mut out, 0x104, MAGIC);
        put_u32(&mut out, 0x108, frame.len() as u32);
        put_u32(&mut out, 0x10C, fnv1_32(&payload));
        put_u32(&mut out, 0x110, 3);
        out[FRAME_AT..].copy_from_slice(&frame);
        Ok(out)
    }
}

/// Recompute the checksum of every embedded save whose body moved.
fn fix_embedded_hashes(payload: &mut [u8]) {
    let magic = MAGIC.to_le_bytes();
    let spots: Vec<usize> = payload
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == magic)
        .map(|(i, _)| i)
        .collect();
    for &at in spots.iter().rev() {
        let (Some(size), Some(flag)) = (u32_at(payload, at + 4), u32_at(payload, at + 12)) else {
            continue;
        };
        let Some(end) = (at + 32).checked_add(size as usize) else {
            continue;
        };
        if end <= payload.len() && flag == 1 {
            let h = fnv1_32(&payload[at + 32..end]);
            put_u32(payload, at + 8, h);
        }
    }
}
