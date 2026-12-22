//! Flag maps in `GameUserData`: lists of `[u32 name hash][value]` pairs.
//!
//! A map is: end pointer, a kind byte (0), entry count u16, then per entry the hash and a
//! value that is either one byte (0-254) or `0xFF` followed by an i32.
use crate::blocks::Payload;
use crate::bytes::{get_i32, get_u8, get_u16, get_u32, ptr_of, put_i32, put_u8};
use crate::error::{Result, SaveError};
use crate::tree::Tree;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flag {
    pub map: usize,
    pub hash: u32,
    /// Where the value starts (after the `0xFF` marker for a wide value).
    pub offset: usize,
    pub wide: bool,
    pub value: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagMap {
    pub index: usize,
    pub start: usize,
    pub flags: Vec<Flag>,
}

fn rejected(msg: impl Into<String>) -> SaveError {
    SaveError::Rejected(msg.into())
}

/// Reads one map at `i` (limited to `limit`); returns the flags and where the map's entries end.
fn read_map(b: &[u8], i: usize, limit: usize, index: usize) -> Option<(Vec<Flag>, usize)> {
    if get_u8(b, i + 4).ok()? != 0 {
        return None;
    }
    let end = usize::try_from(ptr_of(get_u32(b, i).ok()?)).ok()?;
    let n = get_u16(b, i + 5).ok()?;
    if n == 0 || end <= i || end > limit {
        return None;
    }
    let mut at = i + 7;
    let mut flags = Vec::with_capacity(usize::from(n));
    for _ in 0..n {
        if at + 5 > end {
            return None;
        }
        let hash = get_u32(b, at).ok()?;
        let kind = get_u8(b, at + 4).ok()?;
        if kind == 0xFF {
            if at + 9 > end {
                return None;
            }
            flags.push(Flag {
                map: index,
                hash,
                offset: at + 5,
                wide: true,
                value: get_i32(b, at + 5).ok()?,
            });
            at += 9;
        } else {
            flags.push(Flag {
                map: index,
                hash,
                offset: at + 4,
                wide: false,
                value: i32::from(kind),
            });
            at += 5;
        }
    }
    (end >= at && end - at <= 4).then_some((flags, at))
}

/// Every flag map in `GameUserData`, found by scanning byte by byte.
pub fn maps(p: &Payload) -> Vec<FlagMap> {
    let Some(blk) = p.block("GameUserData") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut i = blk.start;
    while i + 7 <= blk.end {
        match read_map(&p.bytes, i, blk.end, out.len()) {
            Some((flags, next)) => {
                out.push(FlagMap {
                    index: out.len(),
                    start: i,
                    flags,
                });
                i = next;
            }
            None => i += 1,
        }
    }
    out
}

/// Sets one existing flag in map number `map` to `value` (0 to 0x7FFFFFFF); returns the new
/// payload bytes. A compact value of 255 or more is promoted to the wide form.
pub fn set(p: &Payload, map: usize, hash: u32, value: i32) -> Result<Vec<u8>> {
    if value < 0 {
        return Err(rejected("flag value must be from 0 to 2147483647"));
    }
    let all = maps(p);
    let fm = all.get(map).ok_or_else(|| rejected("no such flag map"))?;
    let mut hits = fm.flags.iter().filter(|f| f.hash == hash);
    let (Some(fl), None) = (hits.next(), hits.next()) else {
        return Err(rejected("no unique flag in the selected list"));
    };
    let mut out = p.bytes.clone();
    if fl.value == value {
        return Ok(out);
    }
    if fl.wide {
        put_i32(&mut out, fl.offset, value)?;
    } else if value < 255 {
        put_u8(&mut out, fl.offset, value as u8)?;
    } else {
        let end = usize::try_from(ptr_of(get_u32(&p.bytes, fm.start)?))
            .map_err(|_| rejected("bad map"))?;
        let mut body = p
            .bytes
            .get(fm.start + 4..end)
            .ok_or_else(|| rejected("bad map"))?
            .to_vec();
        let at = fl.offset - fm.start - 4;
        body.splice(at..=at, [0xFF].into_iter().chain(value.to_le_bytes()));
        return Tree::read(&p.bytes)?.replace_content(fm.start, &body);
    }
    Ok(out)
}
