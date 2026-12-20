//! Reading and editing units (the party in `UnitPool`, plus withdrawn ones).
//!
//! Layout of one unit record, from its start: end pointer (+0), format byte 36 (+4),
//! flags u16 (+8), person u32 (+10), class u32 (+14), seed u32 (+18), HP-gained and other
//! stat points as 9 x i16 (+37), level u8 (+59), running EXP total u32 (+60), max HP u32
//! (+64), pointer to the item section (+72), then mastery and class lists (+76).
use crate::blocks::Payload;
use crate::bytes::{get_i16, get_u8, get_u16, get_u32, ptr_of, put_i16, put_u8, put_u32};
use crate::error::{Result, SaveError};
use crate::tree::Tree;

const LEVEL_AT: usize = 59;
const EXP_AT: usize = 60;
const MAX_HP_AT: usize = 64;
const STATS_AT: usize = 37;
const CLASS_AT: usize = 14;
const LISTS_PTR_AT: usize = 72;
const MIN_LEN: usize = 84;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    /// The 8 bytes of a forged copy (tag `0x61`); `None` for a plain item (tag `0x41`).
    pub extra: Option<[u8; 8]>,
    /// Kept after the ordinary items.
    pub magic: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub start: usize,
    pub end: usize,
    pub flags: u16,
    pub person: u32,
    pub class: u32,
    pub level: u8,
    /// Running total: `(level - 1) * 100 + exp in level`.
    pub exp: u32,
    pub max_hp: u32,
    pub stats: [i16; 9],
    pub masteries: Vec<(u8, u16)>,
    pub classes: Vec<(u32, u8, u8)>,
    pub items: Vec<Item>,
    pub skill_lists: Vec<Vec<u32>>,
    pub growth_seed: Option<u32>,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitEdit {
    Level(u8),
    /// The raw running total (see [`raw_exp`]).
    Exp(u32),
    /// Points gained in stat `index` (0 = HP, which also moves `max_hp`).
    Stat(usize, i16),
    Class(u32),
    Classes(Vec<(u32, u8, u8)>),
    Items(Vec<Item>),
    /// Replace skill list `index` (0-based among `Unit::skill_lists`).
    SkillList(usize, Vec<u32>),
}

/// EXP into the current level (0-99), the way the reference shows it.
pub fn exp_in_level(u: &Unit) -> u32 {
    let into = i64::from(u.exp) - (i64::from(u.level) - 1) * 100;
    if (0..=99).contains(&into) {
        into as u32
    } else {
        u.exp % 100
    }
}

pub fn raw_exp(level: u8, in_level: u32) -> u32 {
    (u32::from(level.max(1)) - 1) * 100 + in_level
}

fn corrupt(msg: impl Into<String>) -> SaveError {
    SaveError::Corrupt(msg.into())
}

fn ptr(b: &[u8], at: usize) -> Result<usize> {
    usize::try_from(ptr_of(get_u32(b, at)?))
        .map_err(|_| corrupt(format!("bad pointer at 0x{at:X}")))
}

/// Start of each section of the unit's record (items first, then the skill lists).
fn sections(b: &[u8], start: usize, end: usize) -> Result<Vec<usize>> {
    let mut out = Vec::new();
    let mut cur = ptr(b, start + LISTS_PTR_AT)? + 8;
    while cur + 4 <= end && out.len() < 16 {
        let nxt = ptr(b, cur)?;
        if nxt <= cur || nxt > end {
            break;
        }
        out.push(cur);
        cur = nxt;
    }
    Ok(out)
}

fn read_items(b: &[u8], sec: usize) -> Result<Vec<Item>> {
    let end = ptr(b, sec)?;
    let nrm = usize::from(get_u8(b, sec + 5)?);
    let mgc = usize::from(get_u8(b, sec + 6)?);
    let mut i = sec + 7;
    let mut out = Vec::new();
    for k in 0..nrm + mgc {
        if i + 5 > end {
            break;
        }
        let tag = get_u8(b, i)?;
        let id = get_u32(b, i + 1)?;
        let extra = match tag {
            0x41 => None,
            0x61 => {
                let e = b
                    .get(i + 5..i + 13)
                    .ok_or_else(|| corrupt("cut-off item"))?;
                Some(<[u8; 8]>::try_from(e).map_err(|_| corrupt("cut-off item"))?)
            }
            _ => return Err(corrupt(format!("unknown item tag 0x{tag:02X} at 0x{i:X}"))),
        };
        i += if extra.is_some() { 13 } else { 5 };
        out.push(Item {
            id,
            extra,
            magic: k >= nrm,
        });
    }
    Ok(out)
}

fn read_skill_list(b: &[u8], sec: usize) -> Result<Vec<u32>> {
    let end = ptr(b, sec)?;
    let n = usize::from(get_u16(b, sec + 5)?);
    let mut out = Vec::new();
    for i in 0..n {
        let at = sec + 7 + i * 5;
        if at + 5 > end {
            break;
        }
        out.push(get_u32(b, at + 1)?);
    }
    Ok(out)
}

fn read_unit(b: &[u8], at: usize) -> Result<Unit> {
    let end = ptr(b, at)?;
    if end < at + MIN_LEN || end > b.len() {
        return Err(corrupt(format!("bad unit record at 0x{at:X}")));
    }
    let mut stats = [0i16; 9];
    for (i, s) in stats.iter_mut().enumerate() {
        *s = get_i16(b, at + STATS_AT + i * 2)?;
    }
    let sec = ptr(b, at + LISTS_PTR_AT)?;
    if sec < at + 77 || sec > end {
        return Err(corrupt(format!("bad unit section pointer at 0x{at:X}")));
    }
    let mut i = at + 76;
    let nm = usize::from(get_u8(b, i)?);
    i += 1;
    let mut masteries = Vec::new();
    for _ in 0..nm {
        masteries.push((get_u8(b, i)?, get_u16(b, i + 1)?));
        i += 3;
    }
    let nc = usize::from(get_u8(b, i)?);
    i += 1;
    let nc = nc.min(sec.saturating_sub(i) / 6);
    let mut classes = Vec::new();
    for _ in 0..nc {
        classes.push((get_u32(b, i)?, get_u8(b, i + 4)?, get_u8(b, i + 5)?));
        i += 6;
    }
    let secs = sections(b, at, end)?;
    let items = match secs.first() {
        Some(&s) => read_items(b, s)?,
        None => Vec::new(),
    };
    let skill_lists = secs
        .iter()
        .skip(1)
        .map(|&s| read_skill_list(b, s))
        .collect::<Result<Vec<_>>>()?;
    let growth_seed = if get_u8(b, at + 4)? == 36 {
        Some(get_u32(b, at + 0x12)?)
    } else {
        None
    };
    Ok(Unit {
        start: at,
        end,
        flags: get_u16(b, at + 8)?,
        person: get_u32(b, at + 10)?,
        class: get_u32(b, at + CLASS_AT)?,
        level: get_u8(b, at + LEVEL_AT)?,
        exp: get_u32(b, at + EXP_AT)?,
        max_hp: get_u32(b, at + MAX_HP_AT)?,
        stats,
        masteries,
        classes,
        items,
        skill_lists,
        growth_seed,
        withdrawn: false,
    })
}

/// Starts of the units in the pool's withdrawn group (kind 5). Like the reference, a pool
/// that doesn't decode cleanly yields none.
fn withdrawn_starts(p: &Payload) -> Vec<usize> {
    let try_walk = || -> Option<Vec<usize>> {
        let pool = p.block("UnitPool")?;
        let b = &p.bytes;
        if *b.get(pool.start + 4)? != 0 {
            return None;
        }
        let mut at = pool.start + 5;
        let mut seen = Vec::new();
        let mut out = Vec::new();
        while at < pool.end {
            let kind = *b.get(at)?;
            if kind == 255 {
                return Some(out);
            }
            if ![0, 1, 3, 4, 5, 6, 7].contains(&kind) || seen.contains(&kind) || at + 3 > pool.end {
                return None;
            }
            seen.push(kind);
            let count = get_u16(b, at + 1).ok()?;
            let mut cur = (at + 6) & !3;
            for _ in 0..count {
                if cur + 84 > pool.end {
                    return None;
                }
                let end = ptr(b, cur).ok()?;
                if !(cur + 84 <= end && end <= pool.end)
                    || end % 4 != 0
                    || get_u8(b, cur + 4).ok()? != 36
                    || !matches!(get_u8(b, cur + 5).ok()?, 0 | 1)
                {
                    return None;
                }
                if kind == 5 {
                    out.push(cur);
                }
                cur = end;
            }
            at = cur;
        }
        None
    };
    try_walk().unwrap_or_default()
}

/// Party units in `UnitPool` order, then the withdrawn ones.
pub fn list(p: &Payload) -> Result<Vec<Unit>> {
    let mut out = Vec::new();
    let Some(pool) = p.block("UnitPool") else {
        return Ok(out);
    };
    let count = get_u16(&p.bytes, pool.start + 6)?;
    let mut at = pool.start + 8;
    for _ in 0..count {
        if at >= pool.end {
            break;
        }
        let u = read_unit(&p.bytes, at)?;
        let next = u.end;
        out.push(u);
        if next <= at {
            break;
        }
        at = next;
    }
    for s in withdrawn_starts(p) {
        if !out.iter().any(|u| u.start == s) {
            let mut u = read_unit(&p.bytes, s)?;
            u.withdrawn = true;
            out.push(u);
        }
    }
    Ok(out)
}

fn rejected(msg: &str) -> SaveError {
    SaveError::Rejected(msg.to_string())
}

fn lists_body(masteries: &[(u8, u16)], classes: &[(u32, u8, u8)]) -> Result<Vec<u8>> {
    if masteries.len() > 255 || classes.len() > 255 {
        return Err(rejected("too many entries"));
    }
    let mut b = vec![masteries.len() as u8];
    for &(i, e) in masteries {
        b.push(i);
        b.extend_from_slice(&e.to_le_bytes());
    }
    b.push(classes.len() as u8);
    for &(id, v, f) in classes {
        b.extend_from_slice(&id.to_le_bytes());
        b.push(v);
        b.push(f);
    }
    Ok(b)
}

fn items_body(items: &[Item]) -> Result<Vec<u8>> {
    let nrm: Vec<&Item> = items.iter().filter(|i| !i.magic).collect();
    let mgc: Vec<&Item> = items.iter().filter(|i| i.magic).collect();
    if nrm.len() > 255 || mgc.len() > 255 {
        return Err(rejected("too many items"));
    }
    let mut b = vec![0, nrm.len() as u8, mgc.len() as u8];
    for it in nrm.into_iter().chain(mgc) {
        match it.extra {
            Some(e) => {
                b.push(0x61);
                b.extend_from_slice(&it.id.to_le_bytes());
                b.extend_from_slice(&e);
            }
            None => {
                b.push(0x41);
                b.extend_from_slice(&it.id.to_le_bytes());
            }
        }
    }
    Ok(b)
}

/// Applies one edit to the unit starting at `unit_start`; returns the new payload bytes.
pub fn apply(p: &Payload, unit_start: usize, edit: UnitEdit) -> Result<Vec<u8>> {
    let units = list(p)?;
    let u = units
        .iter()
        .find(|u| u.start == unit_start)
        .ok_or_else(|| rejected("no unit at that position"))?;
    if u.withdrawn {
        return Err(rejected("withdrawn units are read-only"));
    }
    let at = u.start;
    let mut b = p.bytes.clone();
    match edit {
        UnitEdit::Level(v) => put_u8(&mut b, at + LEVEL_AT, v)?,
        UnitEdit::Exp(v) => put_u32(&mut b, at + EXP_AT, v)?,
        UnitEdit::Class(v) => put_u32(&mut b, at + CLASS_AT, v)?,
        UnitEdit::Stat(i, v) => {
            let old = *u.stats.get(i).ok_or_else(|| rejected("no such stat"))?;
            put_i16(&mut b, at + STATS_AT + i * 2, v)?;
            if i == 0 {
                let hp = i64::from(u.max_hp) + i64::from(v) - i64::from(old);
                let hp = u32::try_from(hp).map_err(|_| rejected("max HP would go out of range"))?;
                put_u32(&mut b, at + MAX_HP_AT, hp)?;
            }
        }
        UnitEdit::Classes(cl) => {
            let body = lists_body(&u.masteries, &cl)?;
            return Tree::read(&b)?.replace_content(at + LISTS_PTR_AT, &body);
        }
        UnitEdit::Items(items) => {
            let secs = sections(&b, at, u.end)?;
            let sec = *secs
                .first()
                .ok_or_else(|| rejected("the unit has no item section"))?;
            let body = items_body(&items)?;
            return Tree::read(&b)?.replace_content(sec, &body);
        }
        UnitEdit::SkillList(i, ids) => {
            let secs = sections(&b, at, u.end)?;
            let sec = *secs
                .get(i + 1)
                .ok_or_else(|| rejected("no such skill list"))?;
            let mut body = vec![0];
            body.extend_from_slice(
                &u16::try_from(ids.len())
                    .map_err(|_| rejected("too many skills"))?
                    .to_le_bytes(),
            );
            for id in ids {
                body.push(0x43);
                body.extend_from_slice(&id.to_le_bytes());
            }
            return Tree::read(&b)?.replace_content(sec, &body);
        }
    }
    Ok(b)
}
