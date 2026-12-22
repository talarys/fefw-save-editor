//! The convoy: one slot per item the game knows, each holding a quantity and an item.
//!
//! The convoy object (inside `Transporter`) is: end pointer, byte 1, slot count u16, then
//! per slot a u16 quantity and, when it is non-zero, an item (tag `0x41` + id, or tag
//! `0x61` + id + 8 bytes for a forged copy).
use crate::blocks::Payload;
use crate::bytes::{get_u8, get_u16, get_u32};
use crate::error::{Result, SaveError};
use crate::tree::Tree;
use crate::units::Item;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub qty: u16,
    pub item: Option<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Convoy {
    /// Start of the convoy object in the payload.
    pub at: usize,
    pub slots: Vec<Slot>,
}

fn corrupt(msg: impl Into<String>) -> SaveError {
    SaveError::Corrupt(msg.into())
}

fn rejected(msg: impl Into<String>) -> SaveError {
    SaveError::Rejected(msg.into())
}

/// Start of the first object inside `Transporter` that looks like a convoy.
fn find(p: &Payload, tree: &Tree) -> Option<usize> {
    let blk = p.block("Transporter")?;
    tree.nodes
        .iter()
        .find(|n| {
            blk.start <= n.start
                && n.end <= blk.end
                && tree.is_convoy(n.start, n.end).unwrap_or(false)
        })
        .map(|n| n.start)
}

fn read_at(bytes: &[u8], at: usize) -> Result<Vec<Slot>> {
    let n = get_u16(bytes, at + 5)?;
    let mut i = at + 7;
    let mut out = Vec::with_capacity(usize::from(n));
    for _ in 0..n {
        let qty = get_u16(bytes, i)?;
        i += 2;
        if qty == 0 {
            out.push(Slot { qty: 0, item: None });
            continue;
        }
        let tag = get_u8(bytes, i)?;
        let id = get_u32(bytes, i + 1)?;
        let extra = match tag {
            0x41 => None,
            0x61 => {
                let raw = bytes
                    .get(i + 5..i + 13)
                    .ok_or_else(|| corrupt("convoy item cut off"))?;
                let mut e = [0u8; 8];
                e.copy_from_slice(raw);
                Some(e)
            }
            t => {
                return Err(corrupt(format!(
                    "unknown convoy item tag 0x{t:02X} at 0x{i:X}"
                )));
            }
        };
        i += if extra.is_some() { 13 } else { 5 };
        out.push(Slot {
            qty,
            item: Some(Item {
                id,
                extra,
                magic: false,
            }),
        });
    }
    Ok(out)
}

/// The convoy, or `None` when the save has none.
pub fn read(p: &Payload) -> Result<Option<Convoy>> {
    let tree = Tree::read(&p.bytes)?;
    let Some(at) = find(p, &tree) else {
        return Ok(None);
    };
    Ok(Some(Convoy {
        at,
        slots: read_at(&p.bytes, at)?,
    }))
}

/// Writes the slot list back; returns the new payload bytes. The list must have the same
/// length as the convoy as read: the game fixes the slot count.
pub fn write(p: &Payload, c: &Convoy) -> Result<Vec<u8>> {
    let tree = Tree::read(&p.bytes)?;
    let at = find(p, &tree).ok_or_else(|| rejected("this save has no convoy"))?;
    let have = usize::from(get_u16(&p.bytes, at + 5)?);
    if c.slots.len() != have {
        return Err(rejected(format!(
            "the convoy has {have} slots; a list of {} can't replace it",
            c.slots.len()
        )));
    }
    let mut b = vec![1u8];
    b.extend_from_slice(&(have as u16).to_le_bytes());
    for s in &c.slots {
        match &s.item {
            Some(it) if s.qty != 0 => {
                b.extend_from_slice(&s.qty.to_le_bytes());
                b.push(if it.extra.is_some() { 0x61 } else { 0x41 });
                b.extend_from_slice(&it.id.to_le_bytes());
                if let Some(e) = &it.extra {
                    b.extend_from_slice(e);
                }
            }
            _ => b.extend_from_slice(&0u16.to_le_bytes()),
        }
    }
    tree.replace_content(at, &b)
}
