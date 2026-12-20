//! Route, run settings and wallet (gold, renown, karma shards).
use crate::blocks::Payload;
use crate::bytes::{get_u8, get_u32, put_u8, put_u32};
use crate::container::MAGIC;
use crate::error::{Result, SaveError};
use crate::tree::Tree;

const GOLD_AT: usize = 6;
const RENOWN_AT: usize = 10;
const KARMA_AT: usize = 15;
const MAX_EMBED_DEPTH: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub code: u8,
    pub part: u8,
    pub chapter: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub playthrough: u8,
    pub difficulty: u8,
    pub mode: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wallet {
    pub gold: u32,
    pub renown: u32,
    pub karma: u32,
}

/// Offset of the `GameUserData` body, when the block looks right.
fn user_data(p: &Payload) -> Option<usize> {
    let b = p.block("GameUserData")?;
    let body = b.start.checked_add(4)?;
    (body.checked_add(19)? <= p.bytes.len() && p.bytes.get(body) == Some(&23)).then_some(body)
}

pub fn route(p: &Payload) -> Option<Route> {
    let ud = user_data(p)?;
    Some(Route {
        code: get_u8(&p.bytes, ud + 3).ok()?,
        part: get_u8(&p.bytes, ud + 4).ok()?,
        chapter: get_u8(&p.bytes, ud + 5).ok()?,
    })
}

pub fn settings(p: &Payload) -> Option<Settings> {
    if p.bytes.len() <= 16 || p.bytes[12] != 15 {
        return None;
    }
    // The save keeps (mode, difficulty) in that order.
    Some(Settings {
        playthrough: p.bytes[13],
        mode: p.bytes[14],
        difficulty: p.bytes[15],
    })
}

pub fn wallet(p: &Payload) -> Option<Wallet> {
    let ud = user_data(p)?;
    Some(Wallet {
        gold: get_u32(&p.bytes, ud + GOLD_AT).ok()?,
        renown: get_u32(&p.bytes, ud + RENOWN_AT).ok()?,
        karma: get_u32(&p.bytes, ud + KARMA_AT).ok()?,
    })
}

pub fn set_wallet(p: &mut Payload, w: Wallet) -> Result<()> {
    let ud =
        user_data(p).ok_or_else(|| SaveError::Rejected("no player data in this save".into()))?;
    put_u32(&mut p.bytes, ud + GOLD_AT, w.gold)?;
    put_u32(&mut p.bytes, ud + RENOWN_AT, w.renown)?;
    put_u32(&mut p.bytes, ud + KARMA_AT, w.karma)
}

fn collect(bytes: &[u8], start: usize, depth: usize, out: &mut Vec<usize>) -> Result<()> {
    let sub = Payload::parse(bytes.to_vec())?;
    if let Some(h) = sub.block("Header")
        && h.start == 4
        && sub.bytes.get(12) == Some(&15)
    {
        out.push(start + 14);
    }
    if let Some(ud) = sub.block("GameUserData")
        && ud.start + 7 <= sub.bytes.len()
        && sub.bytes.get(ud.start + 4) == Some(&23)
    {
        out.push(start + ud.start + 5);
    }
    let tree = Tree::read(&sub.bytes)?;
    for node in tree.nodes.iter().filter(|n| n.leaf) {
        let mut body = None;
        for probe in [node.start + 4, node.start + 8] {
            if probe + 32 <= node.end && get_u32(&sub.bytes, probe).ok() == Some(MAGIC) {
                let size = get_u32(&sub.bytes, probe + 4)? as usize;
                if get_u32(&sub.bytes, probe + 12).ok() == Some(1)
                    && size > 0
                    && probe + 32 + size <= node.end
                {
                    body = Some((probe + 32, size));
                    break;
                }
            }
        }
        let Some((b0, size)) = body else { continue };
        if sub.bytes.get(b0 + 4) == Some(&15) {
            out.push(start + b0 + 6);
        } else if depth < MAX_EMBED_DEPTH
            && let Some(inner) = sub.bytes.get(b0..b0 + size)
        {
            // like the reference, an embedded copy that doesn't parse is skipped
            let mut inner_out = Vec::new();
            if collect(inner, start + b0, depth + 1, &mut inner_out).is_ok() {
                out.extend(inner_out);
            }
        }
    }
    Ok(())
}

/// Offsets of every (mode, difficulty) byte pair the save keeps: the top-level
/// Header, the `GameUserData` copy and the copy inside each embedded save.
pub fn settings_offsets(p: &Payload) -> Result<Vec<usize>> {
    // The tree walk is recursive and runs once per embedded save: give it room.
    let mut out = std::thread::scope(|sc| {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn_scoped(sc, || {
                let mut out = Vec::new();
                collect(&p.bytes, 0, 0, &mut out).map(|()| out)
            })
            .map_err(SaveError::from)?
            .join()
            .map_err(|_| SaveError::Corrupt("settings scan failed".into()))?
    })?;
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// Sets difficulty and mode in every place the save keeps them, as the reference's
/// settings writer does (mode byte first, then difficulty). The playthrough number is
/// not editable (the reference never writes it).
pub fn set_settings(p: &mut Payload, s: Settings) -> Result<()> {
    let cur =
        settings(p).ok_or_else(|| SaveError::Rejected("this save has no run settings".into()))?;
    if s.playthrough != cur.playthrough {
        return Err(SaveError::Rejected(
            "the playthrough number can't be changed".into(),
        ));
    }
    let offs = settings_offsets(p)?;
    if offs.is_empty() {
        return Err(SaveError::Rejected("this save has no run settings".into()));
    }
    for at in offs {
        put_u8(&mut p.bytes, at, s.mode)?;
        put_u8(&mut p.bytes, at + 1, s.difficulty)?;
    }
    Ok(())
}
