//! Reader for the game's message files (`Msg/<lang>/*.msbt.zst`): label to text.
use crate::error::{DataError, Result};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Largest decompressed message file accepted.
const MAX_DECOMPRESSED: u64 = 64 * 1024 * 1024;
const MAGIC: &[u8; 8] = b"MsgStdBn";
const SECTIONS_AT: usize = 0x20;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

/// Text from UTF-16 units: control tags removed, cut at the first NUL.
pub fn strip_tags(units: &[u16]) -> String {
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let mut i = 0usize;
    while let Some(&u) = units.get(i) {
        match u {
            0 => break,
            // 0x0E, group, type, byte size, then size/2 parameter units
            0x0E => {
                let size = units.get(i + 3).map_or(0, |&s| usize::from(s));
                i = i.saturating_add(4 + size / 2);
            }
            // 0x0F, group, type
            0x0F => i = i.saturating_add(3),
            _ => {
                out.push(u);
                i += 1;
            }
        }
    }
    String::from_utf16_lossy(&out)
}

/// Same as [`strip_tags`] for UTF-8 files, where tag fields are bytes.
pub fn strip_tags_utf8(bytes: &[u8]) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while let Some(&b) = bytes.get(i) {
        match b {
            0 => break,
            0x0E => {
                let size = u16_at(bytes, i + 5).map_or(0, usize::from);
                i = i.saturating_add(7 + size);
            }
            0x0F => i = i.saturating_add(5),
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Label to text for one message file. Entries with bad offsets are dropped.
pub fn read(bytes: &[u8]) -> Result<HashMap<String, String>> {
    let bad = |d: &str| DataError::malformed("message file", d);
    if bytes.len() < SECTIONS_AT || &bytes[..8] != MAGIC {
        return Err(bad("not a message file"));
    }
    // byte 0x0C: 0 = UTF-8, 1 = UTF-16
    let utf16 = match bytes[0x0C] {
        0 => false,
        1 => true,
        e => return Err(bad(&format!("unknown encoding {e}"))),
    };
    let (mut lbl1, mut txt2) = (None, None);
    let mut at = SECTIONS_AT;
    while let (Some(magic), Some(size)) = (bytes.get(at..at + 4), u32_at(bytes, at + 4)) {
        let body_start = at + 16;
        let Some(body_end) = body_start.checked_add(size as usize) else {
            break;
        };
        let Some(body) = bytes.get(body_start..body_end) else {
            break;
        };
        match magic {
            b"LBL1" => lbl1 = Some(body),
            b"TXT2" => txt2 = Some(body),
            _ => {}
        }
        at = body_start.saturating_add((size as usize + 15) & !15);
    }
    let (Some(lbl1), Some(txt2)) = (lbl1, txt2) else {
        return Err(bad("missing LBL1 or TXT2 section"));
    };

    let count = u32_at(txt2, 0).unwrap_or(0) as usize;
    let decode = |k: usize| -> Option<String> {
        let start = u32_at(txt2, 4usize.checked_add(k.checked_mul(4)?)?)? as usize;
        let end = if k + 1 < count {
            u32_at(txt2, 4 + (k + 1) * 4)? as usize
        } else {
            txt2.len()
        };
        let raw = txt2.get(start..end)?;
        Some(if utf16 {
            let units: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            strip_tags(&units)
        } else {
            strip_tags_utf8(raw)
        })
    };

    let mut out = HashMap::new();
    let buckets = u32_at(lbl1, 0).unwrap_or(0) as usize;
    // a label takes at least 5 bytes, so an honest file never has more labels than this; crafted
    // buckets that overlap and repeat the same labels would otherwise cost buckets x labels
    let mut budget = lbl1.len() / 5;
    for b in 0..buckets.min(lbl1.len() / 8) {
        let (Some(n), Some(off)) = (u32_at(lbl1, 4 + b * 8), u32_at(lbl1, 8 + b * 8)) else {
            continue;
        };
        let mut p = off as usize;
        for _ in 0..n {
            if budget == 0 {
                return Err(bad("more labels than the label section can hold"));
            }
            budget -= 1;
            let Some(&len) = lbl1.get(p) else { break };
            let name_end = p + 1 + usize::from(len);
            let (Some(name), Some(index)) = (lbl1.get(p + 1..name_end), u32_at(lbl1, name_end))
            else {
                break;
            };
            p = name_end + 4;
            let index = index as usize;
            if index >= count {
                continue;
            }
            if let Some(text) = decode(index) {
                out.insert(String::from_utf8_lossy(name).into_owned(), text);
            }
        }
    }
    Ok(out)
}

/// Reads a message file; `.zst` files are decompressed (at most 64 MiB).
pub fn read_file(path: &Path) -> Result<HashMap<String, String>> {
    let io = |source| DataError::Io {
        path: path.to_path_buf(),
        source,
    };
    let raw = std::fs::read(path).map_err(io)?;
    if path.extension().is_some_and(|e| e == "zst") {
        let decoder = zstd::stream::read::Decoder::new(raw.as_slice()).map_err(io)?;
        let mut bytes = Vec::new();
        decoder
            .take(MAX_DECOMPRESSED + 1)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        if bytes.len() as u64 > MAX_DECOMPRESSED {
            return Err(DataError::malformed(
                "message file",
                "decompressed size over 64 MiB",
            ));
        }
        read(&bytes)
    } else {
        read(&raw)
    }
}

/// The English message folder: `EUen`, else `USen`.
pub fn english_dir(msg: &Path) -> Option<PathBuf> {
    ["EUen", "USen"]
        .iter()
        .map(|d| msg.join(d))
        .find(|p| p.is_dir())
}
