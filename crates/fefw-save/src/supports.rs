//! Support points (a table of 12-byte rows in `GameUserData`) and the conversation flags.
use std::collections::{HashMap, HashSet};

use crate::blocks::Payload;
use crate::bytes::{get_u32, put_u32};
use crate::error::{Result, SaveError};

const ENTRY_SIZE: usize = 12;
const MIN_HITS: usize = 64;

/// Cumulative points at which support level 1 to 5 starts (3200 is confirmed in the game;
/// the lower steps are the same for every pair).
pub const LEVEL_POINTS: [u32; 5] = [0, 400, 1400, 2400, 3200];

/// One row: `[u32 pair hash][u32 points][u32 extra]` at `offset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointRow {
    pub pair: u32,
    pub points: u32,
    pub extra: u32,
    pub offset: usize,
}

/// Finds the point table inside `GameUserData`. The table doesn't start at a fixed offset,
/// so the row phase (offset modulo 12) is the one most known pair hashes sit at. Needs at
/// least 64 hits of a known pair hash.
pub fn find_table(p: &Payload, known_pairs: &HashSet<u32>) -> Option<Vec<PointRow>> {
    let blk = p.block("GameUserData")?;
    if known_pairs.is_empty() {
        return None;
    }
    let start = blk.start;
    let stop = blk.end.min(p.bytes.len()).checked_sub(ENTRY_SIZE - 1)?;
    if stop <= start {
        return None;
    }
    let mut hits = Vec::new();
    // rows are not 4-byte aligned, so scan byte by byte
    for off in start..stop {
        if known_pairs.contains(&get_u32(&p.bytes, off).ok()?) {
            hits.push(off);
        }
    }
    if hits.len() < MIN_HITS {
        return None;
    }
    let mut phases: HashMap<usize, usize> = HashMap::new();
    for &off in &hits {
        *phases.entry((off - start) % ENTRY_SIZE).or_default() += 1;
    }
    // ties go to the smallest phase, so the choice is stable
    let (phase, count) = phases
        .into_iter()
        .max_by_key(|&(ph, n)| (n, std::cmp::Reverse(ph)))?;
    if count < MIN_HITS {
        return None;
    }
    let offs: Vec<usize> = hits
        .into_iter()
        .filter(|o| (o - start) % ENTRY_SIZE == phase)
        .collect();
    let (first, last) = (*offs.first()?, *offs.last()?);
    let mut rows: Vec<PointRow> = Vec::new();
    let mut off = first;
    while off <= last {
        let pair = get_u32(&p.bytes, off).ok()?;
        if known_pairs.contains(&pair) {
            let row = PointRow {
                pair,
                points: get_u32(&p.bytes, off + 4).ok()?,
                extra: get_u32(&p.bytes, off + 8).ok()?,
                offset: off,
            };
            // a repeated pair keeps its place but takes the later values
            match rows.iter_mut().find(|r| r.pair == pair) {
                Some(r) => *r = row,
                None => rows.push(row),
            }
        }
        off += ENTRY_SIZE;
    }
    (!rows.is_empty()).then_some(rows)
}

/// Sets the points of the row at `offset` (in place).
pub fn set_points(p: &mut Payload, offset: usize, points: u32) -> Result<()> {
    if offset
        .checked_add(ENTRY_SIZE)
        .is_none_or(|e| e > p.bytes.len())
    {
        return Err(SaveError::Rejected("no support row there".into()));
    }
    put_u32(&mut p.bytes, offset + 4, points)
}

/// Every u32 that follows a `0x01` byte: the flags the save records as set.
pub fn present_flags(p: &Payload) -> HashSet<u32> {
    let b = &p.bytes;
    let mut out = HashSet::new();
    for off in 1..b.len().saturating_sub(4) {
        if b[off - 1] == 1
            && let Ok(v) = get_u32(b, off)
        {
            out.insert(v);
        }
    }
    out
}

/// Support level (1 to 5) that `points` reaches.
pub fn level_of(points: u32) -> u8 {
    let n = LEVEL_POINTS.iter().filter(|&&need| points >= need).count();
    n.max(1) as u8
}

/// Points needed for the next level, or `None` at the top.
pub fn next_level_at(points: u32) -> Option<u32> {
    LEVEL_POINTS.iter().copied().find(|&need| points < need)
}
