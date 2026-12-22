//! The save's object tree: what makes resizing edits safe.
//!
//! Every object starts with a 32-bit word. A word with a non-zero top byte is a
//! "struct" (count in the top byte, pointer to a member table); otherwise it is the
//! pointer to the object's end. Pointers are 24-bit: `target = (v & 0xFFFFFF) - 32`.
use std::collections::{HashMap, HashSet};

use crate::bytes::{get_u8, get_u16, get_u32, ptr_of};
use crate::container::MAGIC;
use crate::error::{Result, SaveError};
use crate::hash::fnv1_32;

const MAX_DEPTH: usize = 1000;
const WALK_STACK: usize = 64 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub start: usize,
    pub end: usize,
    pub is_struct: bool,
    pub parent: Option<usize>,
    pub leaf: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ref {
    pub at: usize,
    pub target: usize,
    pub is_end: bool,
    pub owner: usize,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub payload: Vec<u8>,
    pub nodes: Vec<Node>,
    pub refs: Vec<Ref>,
    unit_starts: Vec<usize>,
    unit_ends: Vec<usize>,
    /// (start, node index), sorted.
    by_start: Vec<(usize, usize)>,
}

fn corrupt(msg: String) -> SaveError {
    SaveError::Corrupt(msg)
}

fn rejected(msg: String) -> SaveError {
    SaveError::Rejected(msg)
}

impl Tree {
    /// Parses the payload. The walk is recursive (embedded saves nest hundreds deep),
    /// so it runs on its own thread with a large stack; callers need no special stack.
    pub fn read(payload: &[u8]) -> Result<Tree> {
        std::thread::scope(|sc| {
            std::thread::Builder::new()
                .stack_size(WALK_STACK)
                .spawn_scoped(sc, || Tree::read_inner(payload))
                .map_err(SaveError::from)?
                .join()
                .map_err(|_| SaveError::Corrupt("the object walk failed".into()))?
        })
    }

    fn read_inner(payload: &[u8]) -> Result<Tree> {
        let mut t = Tree {
            payload: payload.to_vec(),
            nodes: Vec::new(),
            refs: Vec::new(),
            unit_starts: Vec::new(),
            unit_ends: Vec::new(),
            by_start: Vec::new(),
        };
        let n = payload.len();
        if n >= 84 {
            let mut i = 0;
            while i + 84 <= n {
                let v = t.u32(i)?;
                if v >> 24 == 0 {
                    let p = ptr_of(v);
                    if p <= n as i64 && p & 3 == 0 && t.is_unit(i, p)? {
                        t.unit_starts.push(i);
                        t.unit_ends.push(p as usize);
                    }
                }
                i += 4;
            }
        }
        let end = t.walk(0, n, None, false, 0)?;
        if end != n {
            return Err(corrupt(format!(
                "the save's objects end at 0x{end:X}, not at the payload's end (0x{n:X})"
            )));
        }
        let mut by_start: Vec<(usize, usize)> = t
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.start, i))
            .collect();
        by_start.sort_unstable();
        t.by_start = by_start;
        Ok(t)
    }

    fn u32(&self, at: usize) -> Result<u32> {
        get_u32(&self.payload, at)
    }

    fn is_unit(&self, at: usize, end: i64) -> Result<bool> {
        if end - (at as i64) < 84 || get_u16(&self.payload, at + 4)? != 36 {
            return Ok(false);
        }
        let v = self.u32(at + 72)?;
        let q = ptr_of(v);
        if !(v >> 24 == 0 && q > at as i64 + 76 && q + 8 <= end && q & 3 == 0) {
            return Ok(false);
        }
        Ok(self.u32(q as usize)? == 0xFFFF_FFFF)
    }

    fn walk_unit(&mut self, at: usize, end: usize, index: usize) -> Result<()> {
        let q = ptr_of(self.u32(at + 72)?) as usize;
        self.nodes.push(Node {
            start: at + 72,
            end: q,
            is_struct: false,
            parent: Some(index),
            leaf: true,
        });
        self.refs.push(Ref {
            at: at + 72,
            target: q,
            is_end: true,
            owner: self.nodes.len() - 1,
        });
        let mut cur = q + 8;
        while cur + 4 <= end {
            let v = self.u32(cur)?;
            let t = ptr_of(v);
            if v >> 24 == 0 && cur as i64 + 4 <= t && t <= end as i64 && t & 3 == 0 {
                let t = t as usize;
                self.nodes.push(Node {
                    start: cur,
                    end: t,
                    is_struct: false,
                    parent: Some(index),
                    leaf: true,
                });
                self.refs.push(Ref {
                    at: cur,
                    target: t,
                    is_end: true,
                    owner: self.nodes.len() - 1,
                });
                cur = t;
                continue;
            }
            break;
        }
        Ok(())
    }

    pub fn is_convoy(&self, at: usize, end: usize) -> Result<bool> {
        let p = &self.payload;
        if end < at + 8 || get_u8(p, at + 4)? != 1 {
            return Ok(false);
        }
        let n = get_u16(p, at + 5)?;
        let mut i = at + 7;
        for _ in 0..n {
            if i + 2 > end {
                return Ok(false);
            }
            let q = get_u16(p, i)?;
            i += 2;
            if q != 0 {
                if i >= end {
                    return Ok(false);
                }
                let b = get_u8(p, i)?;
                i += match b {
                    65 => 5,
                    97 => 13,
                    _ => end - i,
                };
                if i > end {
                    return Ok(false);
                }
            }
        }
        Ok(end - i < 4)
    }

    fn crosses_unit(&self, start: usize, end: usize) -> bool {
        let starts = &self.unit_starts;
        let mut i = starts.partition_point(|&s| s < start + 1);
        while i < starts.len() && starts[i] < end {
            if self.unit_ends[i] > end {
                return true;
            }
            i += 1;
        }
        let i = starts.partition_point(|&s| s < start);
        let lowest = i.saturating_sub(64);
        for k in (lowest..i).rev() {
            if starts[k] < start && start < self.unit_ends[k] && self.unit_ends[k] < end {
                return true;
            }
        }
        false
    }

    fn is_struct(&self, at: usize, limit: usize) -> Result<bool> {
        let v = self.u32(at)?;
        let cnt = (v >> 24) as i64;
        let base = ptr_of(v);
        if !(1..64).contains(&cnt)
            || base <= at as i64
            || base & 3 != 0
            || base + 8 * cnt > limit as i64
        {
            return Ok(false);
        }
        for i in 0..cnt {
            let m = self.u32((base + 8 * i + 4) as usize)?;
            let t = ptr_of(m);
            if m >> 24 != 0 || t <= at as i64 || t >= base || t & 3 != 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn is_embedded(&self, at: usize, end: usize) -> Result<bool> {
        if at + 12 <= end {
            if self.u32(at + 4)? != MAGIC {
                return Ok(self.u32(at + 8)? == MAGIC);
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn is_map(&self, at: usize, end: usize) -> Result<bool> {
        let p = &self.payload;
        if end < at + 12 || get_u8(p, at + 4)? != 0 {
            return Ok(false);
        }
        let n = get_u16(p, at + 5)?;
        let mut i = at + 7;
        for _ in 0..n {
            i += 4;
            if i >= end {
                return Ok(false);
            }
            i += if get_u8(p, i)? == 0xFF { 5 } else { 1 };
        }
        if n > 5 {
            return Ok(i <= end && end - i <= 4);
        }
        Ok(false)
    }

    fn scan(
        &mut self,
        mut at: usize,
        end: usize,
        parent: usize,
        members: Option<&HashMap<usize, u32>>,
        depth: usize,
    ) -> Result<usize> {
        while at + 4 <= end {
            let v = self.u32(at)?;
            let t = ptr_of(v);
            if let Some(m) = members
                && let Some(&h) = m.get(&at)
            {
                let leaf =
                    parent == 0 && (h == fnv1_32(b"Header") || h == fnv1_32(b"SubquestData"));
                at = self.walk(at, end, Some(parent), leaf, depth + 1)?;
                continue;
            }
            let bad = v >> 24 != 0
                || t < at as i64 + 4
                || t > end as i64
                || t & 3 != 0
                || self.crosses_unit(at, t as usize);
            if bad && (v >> 24 == 0 || !self.is_struct(at, end)?) {
                at += 4;
            } else {
                at = self.walk(at, end, Some(parent), false, depth + 1)?;
            }
        }
        Ok(at)
    }

    fn walk(
        &mut self,
        at: usize,
        limit: usize,
        parent: Option<usize>,
        leaf_block: bool,
        depth: usize,
    ) -> Result<usize> {
        if depth > MAX_DEPTH {
            return Err(corrupt(format!("objects nested too deeply at 0x{at:X}")));
        }
        if at & 3 != 0 {
            return Err(corrupt(format!("unaligned object at 0x{at:X}")));
        }
        let v = self.u32(at)?;
        let count = self.nodes.len();
        if v >> 24 != 0 {
            let cnt = (v >> 24) as usize;
            let base = ptr_of(v);
            if base + 8 * cnt as i64 > limit as i64 || base < at as i64 + 4 {
                return Err(corrupt(format!("bad struct at 0x{at:X}")));
            }
            let base = base as usize;
            let table_end = base + 8 * cnt;
            self.nodes.push(Node {
                start: at,
                end: table_end,
                is_struct: true,
                parent,
                leaf: false,
            });
            self.refs.push(Ref {
                at,
                target: base,
                is_end: false,
                owner: count,
            });
            let mut members: HashMap<usize, u32> = HashMap::new();
            for i in 0..cnt {
                let m = ptr_of(self.u32(base + 8 * i + 4)?);
                if m < 0 {
                    return Err(corrupt(format!(
                        "bad member pointer at 0x{:X}",
                        base + 8 * i + 4
                    )));
                }
                self.refs.push(Ref {
                    at: base + 8 * i + 4,
                    target: m as usize,
                    is_end: false,
                    owner: count,
                });
                let h = self.u32(base + 8 * i)?;
                members.entry(m as usize).or_insert(h);
            }
            if self.scan(at + 4, base, count, Some(&members), depth)? != base {
                return Err(corrupt(format!(
                    "the struct at 0x{at:X} runs over its member table"
                )));
            }
            return Ok(table_end);
        }
        let q = ptr_of(v);
        if q < at as i64 + 4 || q > limit as i64 {
            return Err(corrupt(format!("bad end pointer at 0x{at:X}")));
        }
        let q = q as usize;
        let unit = self.is_unit(at, q as i64)?;
        let leaf = unit
            || leaf_block
            || self.is_embedded(at, q)?
            || self.is_map(at, q)?
            || self.is_convoy(at, q)?;
        self.nodes.push(Node {
            start: at,
            end: q,
            is_struct: false,
            parent,
            leaf: leaf && !unit,
        });
        self.refs.push(Ref {
            at,
            target: q,
            is_end: true,
            owner: count,
        });
        if unit {
            self.walk_unit(at, q, count)?;
        } else if !leaf {
            self.scan(at + 4, q, count, None, depth)?;
        }
        Ok(q)
    }

    // -- queries -----------------------------------------------------------

    /// Index of the first node (in tree order) starting at `start`.
    pub fn node_at(&self, start: usize) -> Option<usize> {
        let i = self.by_start.partition_point(|&(s, _)| s < start);
        self.by_start
            .get(i)
            .filter(|&&(s, _)| s == start)
            .map(|&(_, idx)| idx)
    }

    /// The node starting before `frm` and reaching `to` whose start is closest to `frm`
    /// (the later node wins a tie).
    pub fn innermost(&self, frm: usize, to: usize) -> Option<usize> {
        let i = self.by_start.partition_point(|&(s, _)| s < frm);
        self.by_start[..i]
            .iter()
            .rev()
            .find(|&&(_, idx)| to <= self.nodes[idx].end)
            .map(|&(_, idx)| idx)
    }

    fn ancestor_or_self(&self, node: usize, of: usize) -> bool {
        let mut cur = Some(of);
        let mut steps = 0;
        while let Some(i) = cur {
            if i == node {
                return true;
            }
            steps += 1;
            if steps > self.nodes.len() {
                return false;
            }
            cur = self.nodes.get(i).and_then(|n| n.parent);
        }
        false
    }

    // -- editing -----------------------------------------------------------

    /// Replace `len` bytes at `at` (inside node `owner`) with `insert`, rewriting every
    /// pointer, then check the result re-reads with the same objects.
    pub fn splice(&self, owner: usize, at: usize, len: usize, insert: &[u8]) -> Result<Vec<u8>> {
        let node = self
            .nodes
            .get(owner)
            .ok_or_else(|| rejected(format!("no object number {owner}")))?;
        let delta = insert.len() as i64 - len as i64;
        let stop = at
            .checked_add(len)
            .ok_or_else(|| rejected("the range is too large".into()))?;
        if delta & 3 != 0 {
            return Err(rejected("the size change must be a multiple of 4".into()));
        }
        let limit = if node.is_struct {
            ptr_of(self.u32(node.start)?)
        } else {
            node.end as i64
        };
        if at < node.start + 4 || stop as i64 > limit {
            return Err(rejected("the range is outside the object's content".into()));
        }
        for n in &self.nodes {
            if (n.start < at && at < n.end && n.end < stop)
                || (at < n.start && n.start < stop && stop < n.end)
            {
                return Err(rejected(format!(
                    "the range cuts through the object at 0x{:X}",
                    n.start
                )));
            }
        }
        let old = &self.payload;
        let mut new = Vec::with_capacity((old.len() as i64 + delta).max(0) as usize);
        new.extend_from_slice(
            old.get(..at)
                .ok_or_else(|| rejected("range outside payload".into()))?,
        );
        new.extend_from_slice(insert);
        new.extend_from_slice(
            old.get(stop..)
                .ok_or_else(|| rejected("range outside payload".into()))?,
        );
        for r in &self.refs {
            if at <= r.at && r.at < stop {
                continue;
            }
            let pos = if r.at >= stop {
                (r.at as i64 + delta) as usize
            } else {
                r.at
            };
            let mut target = r.target as i64;
            if (at as i64) < target && target < stop as i64 {
                return Err(rejected(format!(
                    "the pointer at 0x{:X} points into the replaced range",
                    r.at
                )));
            }
            if target > stop as i64
                || (target == stop as i64 && (!r.is_end || self.ancestor_or_self(r.owner, owner)))
            {
                target += delta;
            }
            let v = get_u32(&new, pos)?;
            crate::bytes::put_u32(
                &mut new,
                pos,
                (v & 0xFF00_0000) | (((target + 32) & 0xFF_FFFF) as u32),
            )?;
        }
        // read back: the same objects must exist
        let check = Tree::read(&new).map_err(|e| {
            rejected(format!(
                "the edited save didn't read back ({e}); nothing was changed"
            ))
        })?;
        let mapped = |x: usize| if x < stop { x as i64 } else { x as i64 + delta };
        let mut want: HashSet<(i64, i64)> = HashSet::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if n.start < at || n.start >= stop {
                let end = if n.end > stop || (n.end == stop && self.ancestor_or_self(i, owner)) {
                    n.end as i64 + delta
                } else {
                    n.end as i64
                };
                want.insert((mapped(n.start), end));
            }
        }
        let have: HashSet<(i64, i64)> = check
            .nodes
            .iter()
            .map(|n| (n.start as i64, n.end as i64))
            .collect();
        let mut lost: Vec<_> = want.difference(&have).copied().collect();
        let mut gained: Vec<_> = have
            .difference(&want)
            .copied()
            .filter(|&(s, e)| s < at as i64 || e > (at + insert.len()) as i64)
            .collect();
        if !lost.is_empty() || !gained.is_empty() {
            lost.sort_unstable();
            gained.sort_unstable();
            let mut parts: Vec<String> = lost
                .iter()
                .take(3)
                .map(|(s, e)| format!("-0x{s:X}..0x{e:X}"))
                .collect();
            parts.extend(
                gained
                    .iter()
                    .take(3)
                    .map(|(s, e)| format!("+0x{s:X}..0x{e:X}")),
            );
            return Err(rejected(format!(
                "the edited save didn't read back with the same objects; nothing was changed ({})",
                parts.join(" ")
            )));
        }
        Ok(new)
    }

    /// Replace the content of the object at `obj_start` (everything after its first word)
    /// with `body`, padded with zeros to a multiple of 4. Refuses objects holding others.
    /// Uses the tree's own payload.
    pub fn replace_content(&self, obj_start: usize, body: &[u8]) -> Result<Vec<u8>> {
        let node = self
            .node_at(obj_start)
            .ok_or_else(|| rejected(format!("no object at 0x{obj_start:X}")))?;
        if self.nodes.iter().any(|x| x.parent == Some(node)) {
            return Err(rejected("the object holds other objects".into()));
        }
        let n = &self.nodes[node];
        let mut b = body.to_vec();
        while b.len() & 3 != 0 {
            b.push(0);
        }
        self.splice(node, n.start + 4, n.end - n.start - 4, &b)
    }
}
