//! The Convoy page model: rows, health, and the pure rule functions that turn one convoy
//! into another (the session applies the result).
//!
//! Rules (observed in game-written saves, so every one is *inferred*; numbers only):
//! - The convoy is a fixed list of slots (the game fixes the count).
//! - A *per-copy* item (`ItemInfo::own_slot`: kind <= 7, 2 or more uses, or a shield) takes one
//!   slot per copy with quantity 1. The game fills the lowest free slots, all below
//!   [`GEAR_POOL_END`] in every save seen (highest used: 72).
//! - A *stacking* item has one home slot and holds a quantity there, at most [`STACK_MAX`]
//!   (highest seen: 127). The home slot is the item's row in the item table plus a constant that
//!   differs between game versions (23 in the reference, 19 or 15 in the saves here), so it is
//!   worked out from the stacks already in the convoy: neighbours by row must agree on the
//!   constant, otherwise the app refuses instead of guessing. A stack in another item's slot
//!   is ignored by the game.
//! - Known gap: a few consumables the `own_slot` rule calls stacking are kept one per slot in
//!   the pool by the game (3 in the dump); adding one of those lands in a slot the game ignores.
//! - Materials are the run of consecutive item rows with kind 14, 0 uses and usage 13, 20 or 22
//!   (two trial items inside the run, marked by their key, are left out).
use std::collections::HashSet;

use fefw_data::{Category, ItemInfo, Label, Names};
use fefw_save::convoy::{self, Convoy, Slot};
use fefw_save::session::Session;
use fefw_save::units::Item;

use super::search::Query;
use super::state::AppState;

/// Most copies in one stacking slot.
pub const STACK_MAX: u16 = 999;
/// Per-copy items go into free slots below this index.
pub const GEAR_POOL_END: usize = 150;
/// Stacks further than this many item rows away say nothing about an item's slot.
const NEIGHBOUR_ROWS: i64 = 64;
/// Item kind, uses and usage values of materials.
const MATERIAL_KIND: u8 = 14;
const MATERIAL_USAGES: [u8; 3] = [13, 20, 22];
/// Two characters in the key of the trial items inside the materials run.
const TRIAL_MARK: &str = "\u{8A66}\u{4F9B}";

pub const DAMAGED_TEXT: &str =
    "This convoy list looks damaged (from an older editor). Editing it is disabled in this version.";

#[derive(Debug, Clone, PartialEq)]
pub struct ConvoyRow {
    pub index: usize,
    pub id: u32,
    pub name: Label,
    pub qty: u16,
    pub forge: u8,
    /// `None` without name tables (the rule is unknown).
    pub own_slot: Option<bool>,
    pub inferred: bool,
    pub search_text: String,
    pub group: GroupKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    Ok,
    Damaged(String),
    /// Without name tables only the id-based check ran; edits that need item rules are refused.
    Unknown(String),
    Missing,
}

fn is_empty(s: &Slot) -> bool {
    s.qty == 0 || s.item.is_none()
}

fn empty() -> Slot {
    Slot { qty: 0, item: None }
}

/// `Missing` without a convoy; `Damaged` when the same plain stacking item is in more than one
/// slot and one of them holds more than 1 (the same stack twice). Per-copy items and forged
/// copies legitimately repeat; the per-copy rule is unreliable on real saves (items it calls
/// per-copy are found stacked), so only this clear case counts.
pub fn health(c: Option<&Convoy>, n: &Names) -> Health {
    let Some(c) = c else {
        return Health::Missing;
    };
    let mut seen: Vec<u32> = Vec::new();
    let mut dup: Vec<u32> = Vec::new();
    for s in c.slots.iter().filter(|s| !is_empty(s)) {
        let Some(it) = s.item.as_ref().filter(|i| i.extra.is_none()) else {
            continue;
        };
        let stacking = match n.tables {
            Some(_) => n.item_info(it.id).is_some_and(|i| !i.own_slot),
            None => true, // rules unknown: judge by ids alone
        };
        if stacking {
            if seen.contains(&it.id) {
                dup.push(it.id);
            }
            seen.push(it.id);
        }
    }
    let twice = c.slots.iter().any(|s| {
        s.qty > 1
            && s.item
                .as_ref()
                .is_some_and(|i| i.extra.is_none() && dup.contains(&i.id))
    });
    if twice {
        Health::Damaged(format!(
            "{DAMAGED_TEXT} (The same stack is in more than one slot; inferred rule.)"
        ))
    } else if n.tables.is_none() {
        Health::Unknown(
            "Health unknown without name tables (only the repeated-stack check ran).".into(),
        )
    } else {
        Health::Ok
    }
}

/// Health, the non-empty rows in slot order, and the number of empty slots.
pub fn view(s: &Session, slot: usize, n: &Names) -> (Health, Vec<ConvoyRow>, usize) {
    let c = s
        .slots()
        .get(slot)
        .and_then(|sl| convoy::read(&sl.payload).ok())
        .flatten();
    let h = health(c.as_ref(), n);
    let Some(c) = c else {
        return (h, Vec::new(), 0);
    };
    let free = c.slots.iter().filter(|s| is_empty(s)).count();
    let mats: HashSet<u32> = materials(n).into_iter().collect();
    let rows = c
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| !is_empty(s))
        .filter_map(|(index, s)| {
            let it = s.item.as_ref()?;
            let info = n.item_info(it.id);
            let name = n.item(it.id);
            let search_text = format!(
                "{} {} {:08x}",
                name.text,
                name.key.as_deref().unwrap_or(""),
                it.id
            );
            Some(ConvoyRow {
                index,
                id: it.id,
                name,
                qty: s.qty,
                forge: info.map_or(0, |i| i.forge),
                own_slot: info.map(|i| i.own_slot || it.extra.is_some()),
                inferred: info.is_some_and(|i| i.own_slot_inferred),
                search_text,
                group: group_of(n, &mats, it.id),
            })
        })
        .collect();
    (h, rows, free)
}

fn info_for(n: &Names, id: u32) -> Result<&ItemInfo, String> {
    n.item_info(id)
        .ok_or_else(|| "Needs the name tables to know how this item is stored".to_string())
}

/// The slot of the stack holding `id`, if any. Only slots from [`GEAR_POOL_END`] on count (the
/// pool below holds per-copy rows). When the home slot can be worked out, the stack must be in
/// it: a stack in another item's slot is ignored by the game, so it is refused (`Err`).
fn stack_slot(c: &Convoy, n: &Names, id: u32) -> Result<Option<usize>, String> {
    let Some(k) = (GEAR_POOL_END..c.slots.len())
        .find(|&k| !is_empty(&c.slots[k]) && c.slots[k].item.as_ref().is_some_and(|i| i.id == id))
    else {
        return Ok(None);
    };
    match home_slot(c, n, id) {
        Ok(h) if h != k => Err("This item's stack sits in a slot the game ignores (inferred rule)".into()),
        _ => Ok(Some(k)),
    }
}

/// The home slot of a stacking item: its row plus the constant shared by the stacks around it.
/// Refuses when fewer than two stacks are there to learn from or they disagree.
pub fn home_slot(c: &Convoy, n: &Names, id: u32) -> Result<usize, String> {
    let row = i64::from(info_for(n, id)?.row);
    let mut known: Vec<(i64, i64)> = Vec::new(); // (row, slot - row)
    for (k, s) in c.slots.iter().enumerate() {
        let Some(it) = s.item.as_ref().filter(|_| !is_empty(s)) else {
            continue;
        };
        if it.id == id {
            continue;
        }
        // stacks inside the per-copy pool are consumables the game keeps one per slot
        if k < GEAR_POOL_END {
            continue;
        }
        if let Some(i) = n.item_info(it.id).filter(|i| !i.own_slot) {
            known.push((i64::from(i.row), k as i64 - i64::from(i.row)));
        }
    }
    let mut below: Vec<_> = known.iter().filter(|(r, _)| *r < row).collect();
    let mut above: Vec<_> = known.iter().filter(|(r, _)| *r > row).collect();
    below.sort_by_key(|(r, _)| std::cmp::Reverse(*r));
    above.sort_by_key(|(r, _)| *r);
    let near: Vec<i64> = below
        .iter()
        .take(3)
        .chain(above.iter().take(3))
        .map(|(_, d)| *d)
        .collect();
    let nearest = known.iter().map(|(r, _)| (r - row).abs()).min().unwrap_or(i64::MAX);
    let unsure = "Cannot tell which slot this item belongs in (inferred rule)";
    let Some(&d) = near.first().filter(|_| near.len() >= 2) else {
        return Err(format!("{unsure}: too few stacks in this convoy to learn from"));
    };
    if nearest > NEIGHBOUR_ROWS {
        return Err(format!("{unsure}: no stack nearby in the item table to learn from"));
    }
    if near.iter().any(|x| *x != d) {
        return Err(format!("{unsure}: the stacks around it disagree"));
    }
    usize::try_from(row + d)
        .ok()
        .filter(|k| (GEAR_POOL_END..c.slots.len()).contains(k))
        .ok_or_else(|| format!("{unsure}: it falls outside the convoy"))
}

fn plain(id: u32) -> Item {
    Item {
        id,
        extra: None,
        magic: false,
    }
}

/// Adds `qty` of an item. Per-copy item: `qty` copies, one per free slot. Stacking item: onto
/// its stack, or into its home slot when empty.
pub fn add(c: &Convoy, n: &Names, id: u32, qty: u16) -> Result<Convoy, String> {
    let info = info_for(n, id)?;
    if qty == 0 {
        return Err("Quantity must be at least 1".into());
    }
    let mut out = c.clone();
    if info.own_slot {
        let free: Vec<usize> = (0..c.slots.len().min(GEAR_POOL_END))
            .filter(|&k| is_empty(&c.slots[k]))
            .collect();
        if free.len() < usize::from(qty) {
            return Err(format!(
                "The convoy has no free slot for {qty} more cop{}",
                if qty == 1 { "y" } else { "ies" }
            ));
        }
        for &k in free.iter().take(usize::from(qty)) {
            out.slots[k] = Slot {
                qty: 1,
                item: Some(plain(id)),
            };
        }
        return Ok(out);
    }
    if let Some(k) = stack_slot(c, n, id)? {
        let total = u32::from(c.slots[k].qty) + u32::from(qty);
        if total > u32::from(STACK_MAX) {
            return Err(format!("A stack holds at most {STACK_MAX}"));
        }
        out.slots[k].qty = total as u16;
        return Ok(out);
    }
    if qty > STACK_MAX {
        return Err(format!("A stack holds at most {STACK_MAX}"));
    }
    let k = home_slot(c, n, id)?;
    if !is_empty(&c.slots[k]) {
        return Err("This item's slot holds another item".into());
    }
    out.slots[k] = Slot {
        qty,
        item: Some(plain(id)),
    };
    Ok(out)
}

pub fn remove(c: &Convoy, index: usize) -> Result<Convoy, String> {
    if index >= c.slots.len() {
        return Err("No such convoy slot".into());
    }
    let mut out = c.clone();
    out.slots[index] = empty();
    Ok(out)
}

/// Sets a quantity; 0 removes. A forged copy only holds 1; anything else up to [`STACK_MAX`].
pub fn set_qty(c: &Convoy, n: &Names, index: usize, qty: u16) -> Result<Convoy, String> {
    let s = c.slots.get(index).ok_or("No such convoy slot")?;
    let Some(it) = s.item.as_ref().filter(|_| !is_empty(s)) else {
        return Err("That convoy slot is empty".into());
    };
    if qty == 0 {
        return remove(c, index);
    }
    if qty > STACK_MAX {
        return Err(format!("A stack holds at most {STACK_MAX}"));
    }
    // Only forged copies are certainly unique; the per-copy rule is not reliable enough to
    // refuse (items it calls per-copy are found stacked in real saves).
    let _ = n;
    if it.extra.is_some() && qty != 1 {
        return Err("A forged copy is unique; its quantity is 1".into());
    }
    let mut out = c.clone();
    out.slots[index].qty = qty;
    Ok(out)
}

/// Ids of every material, in item-table order (see the module notes for the rule).
pub fn materials(n: &Names) -> Vec<u32> {
    let mut items: Vec<(u32, u32)> = n
        .all(Category::Item)
        .into_iter()
        .filter_map(|(id, _)| {
            let i = n.item_info(id)?;
            (i.kind == MATERIAL_KIND && i.uses == 0 && MATERIAL_USAGES.contains(&i.usage))
                .then_some((i.row, id))
        })
        .collect();
    items.sort_unstable();
    let mut best: &[(u32, u32)] = &[];
    let mut start = 0;
    for i in 1..=items.len() {
        if i == items.len() || items[i].0 != items[i - 1].0 + 1 {
            if i - start > best.len() {
                best = &items[start..i];
            }
            start = i;
        }
    }
    best.iter()
        .map(|&(_, id)| id)
        .filter(|&id| {
            !n.item(id)
                .key
                .as_deref()
                .is_some_and(|k| k.contains(TRIAL_MARK))
        })
        .collect()
}

fn check_group_qty(n: &Names, qty: u16) -> Result<(), String> {
    if qty == 0 || qty > STACK_MAX {
        return Err(format!("Quantity must be from 1 to {STACK_MAX}"));
    }
    if n.tables.is_none() {
        return Err("Needs the name tables to know how this item is stored".into());
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GroupSetReport {
    pub set: usize,
    /// Per-copy items and forged copies, left alone.
    pub skipped: usize,
}

/// Sets every stacking item of a group that is already in the convoy to `qty`.
pub fn set_group_qty(
    c: &Convoy,
    n: &Names,
    key: GroupKey,
    qty: u16,
) -> Result<(Convoy, GroupSetReport), String> {
    check_group_qty(n, qty)?;
    let mats: HashSet<u32> = materials(n).into_iter().collect();
    let mut out = c.clone();
    let mut r = GroupSetReport::default();
    for (k, s) in c.slots.iter().enumerate() {
        let Some(it) = s.item.as_ref().filter(|_| !is_empty(s)) else {
            continue;
        };
        if group_of(n, &mats, it.id) != key {
            continue;
        }
        if it.extra.is_some() || n.item_info(it.id).is_none_or(|i| i.own_slot) {
            r.skipped += 1;
        } else {
            out.slots[k].qty = qty;
            r.set += 1;
        }
    }
    Ok((out, r))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GiveReport {
    /// Existing stacks set to the quantity.
    pub set: usize,
    pub added_stacks: usize,
    pub added_copies: usize,
    /// Copies the per-copy items needed to reach the quantity.
    pub copies_needed: usize,
    /// Empty slots below [`GEAR_POOL_END`] before the run.
    pub pool_free: usize,
    /// Items left out because the pool had too few free slots (counted per item).
    pub no_room: usize,
    /// Stacking items whose slot could not be worked out.
    pub no_home: usize,
    /// Stacking items whose slot holds another item (or whose stack sits in the wrong slot).
    pub blocked: usize,
}

impl GiveReport {
    pub fn refused(&self) -> usize {
        self.no_room + self.no_home + self.blocked
    }
}

/// Sets each of `ids` to `qty`: stacks are set (added in their home slot when absent);
/// per-copy items are topped up to `qty` plain copies (never more, never removed), all copies
/// or none. Home slots are learned from `c`.
pub fn give_all(
    c: &Convoy,
    n: &Names,
    ids: &[u32],
    qty: u16,
) -> Result<(Convoy, GiveReport), String> {
    check_group_qty(n, qty)?;
    let pool_end = c.slots.len().min(GEAR_POOL_END);
    let free: Vec<usize> = (0..pool_end).filter(|&k| is_empty(&c.slots[k])).collect();
    let mut r = GiveReport {
        pool_free: free.len(),
        ..GiveReport::default()
    };
    let mut free_at = 0;
    let mut out = c.clone();
    for &id in ids {
        let Some(info) = n.item_info(id) else {
            r.blocked += 1;
            continue;
        };
        if info.own_slot {
            let have = c
                .slots
                .iter()
                .filter(|s| {
                    !is_empty(s) && s.item.as_ref().is_some_and(|i| i.id == id && i.extra.is_none())
                })
                .count();
            let need = usize::from(qty).saturating_sub(have);
            r.copies_needed += need;
            if need == 0 {
                continue;
            }
            if free.len() - free_at < need {
                r.no_room += 1;
                continue;
            }
            for &k in &free[free_at..free_at + need] {
                out.slots[k] = Slot {
                    qty: 1,
                    item: Some(plain(id)),
                };
            }
            free_at += need;
            r.added_copies += need;
            continue;
        }
        match stack_slot(c, n, id) {
            Ok(Some(k)) => {
                out.slots[k].qty = qty;
                r.set += 1;
            }
            Err(_) => r.blocked += 1,
            Ok(None) => match home_slot(c, n, id) {
                Err(_) => r.no_home += 1,
                Ok(k) if !is_empty(&c.slots[k]) => r.blocked += 1,
                Ok(k) => {
                    out.slots[k] = Slot {
                        qty,
                        item: Some(plain(id)),
                    };
                    r.added_stacks += 1;
                }
            },
        }
    }
    Ok((out, r))
}

/// An item-type group of the convoy page. The derived order is the display order: kinds
/// ascending, then materials, then items the tables do not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GroupKey {
    Kind(u8),
    Materials,
    Unknown,
}

/// Generic plural words for item kinds (written by us, not taken from the game).
pub const KIND_LABELS: &[(u8, &str)] = &[
    (0, "Swords"),
    (1, "Lances"),
    (2, "Axes"),
    (3, "Bows"),
    (4, "Gauntlets"),
    (6, "Spells"),
    (7, "Monster attacks"),
];

pub fn group_label(key: GroupKey) -> String {
    match key {
        GroupKey::Materials => "Materials".into(),
        GroupKey::Unknown => "Unknown type".into(),
        GroupKey::Kind(k) => KIND_LABELS
            .iter()
            .find(|(n, _)| *n == k)
            .map_or_else(|| format!("Type {k}"), |(_, l)| (*l).to_string()),
    }
}

pub fn group_of(n: &Names, mats: &HashSet<u32>, id: u32) -> GroupKey {
    if mats.contains(&id) {
        GroupKey::Materials
    } else {
        n.item_info(id).map_or(GroupKey::Unknown, |i| GroupKey::Kind(i.kind))
    }
}

/// Every group of every item in the names, sorted and without repeats.
pub fn all_groups(n: &Names) -> Vec<GroupKey> {
    let mats: HashSet<u32> = materials(n).into_iter().collect();
    let mut v: Vec<GroupKey> = n
        .all(Category::Item)
        .into_iter()
        .map(|(id, _)| group_of(n, &mats, id))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Every item id of a group, in item-table row order.
pub fn group_items(n: &Names, key: GroupKey) -> Vec<u32> {
    let mats: HashSet<u32> = materials(n).into_iter().collect();
    let mut v: Vec<(u32, u32)> = n
        .all(Category::Item)
        .into_iter()
        .filter(|(id, _)| group_of(n, &mats, *id) == key)
        .map(|(id, _)| (n.item_info(id).map_or(u32::MAX, |i| i.row), id))
        .collect();
    v.sort_unstable();
    v.into_iter().map(|(_, id)| id).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Header {
        key: GroupKey,
        label: String,
        count: usize,
        open: bool,
    },
    Row(ConvoyRow),
}

/// The page's lines: a header per group, rows under open groups. A search shows only groups
/// with a match, all open; clearing it brings back `collapsed`.
pub fn lines(
    groups: &[GroupKey],
    rows: &[ConvoyRow],
    q: &Query,
    collapsed: &HashSet<GroupKey>,
) -> Vec<Line> {
    let hit = |r: &ConvoyRow| {
        q.words.iter().all(|w| {
            r.search_text.to_lowercase().contains(w.as_str())
                || format!("{:08x}", r.id).contains(w.trim_start_matches("0x"))
        })
    };
    let searching = !q.words.is_empty();
    let mut keys: Vec<GroupKey> = groups.iter().copied().chain(rows.iter().map(|r| r.group)).collect();
    keys.sort();
    keys.dedup();
    let mut out = Vec::new();
    for key in keys {
        let mine: Vec<&ConvoyRow> = rows.iter().filter(|r| r.group == key && hit(r)).collect();
        if searching && mine.is_empty() {
            continue;
        }
        let open = searching || !collapsed.contains(&key);
        out.push(Line::Header {
            key,
            label: group_label(key),
            count: mine.len(),
            open,
        });
        if open {
            out.extend(mine.into_iter().cloned().map(Line::Row));
        }
    }
    out
}

/// The slot's convoy as stored now (for dry runs in dialogs).
pub fn read_convoy(st: &AppState, slot: usize) -> Option<Convoy> {
    st.session
        .slots()
        .get(slot)
        .and_then(|s| convoy::read(&s.payload).ok())
        .flatten()
}

/// Reads the slot's convoy, refuses unless it is healthy, applies `f` and records the edit.
pub fn apply_convoy(
    st: &mut AppState,
    slot: usize,
    f: impl FnOnce(&Convoy) -> Result<Convoy, String>,
) -> Result<(), String> {
    let c = st
        .session
        .slots()
        .get(slot)
        .and_then(|s| convoy::read(&s.payload).ok())
        .flatten();
    match health(c.as_ref(), &st.names) {
        Health::Ok | Health::Unknown(_) => {}
        Health::Missing => return Err("This save has no convoy".into()),
        Health::Damaged(m) => return Err(m),
    }
    let Some(c) = c else {
        return Err("This save has no convoy".into());
    };
    let new = f(&c)?;
    let r = st.session.edit_convoy(slot, &new);
    st.apply(r, "Changed convoy")
}
