//! The Units page model: rows, the detail of one unit, and the edit commands.
//!
//! Every command carries its slot and person and finds the unit again inside the call: units are
//! addressed in the payload by offset, and an item edit on one unit moves every later unit, so a
//! remembered offset (or "the current slot") would hit the wrong target.
use fefw_data::{Label, Names};
use fefw_save::blocks::Payload;
use fefw_save::error::SaveError;
use fefw_save::session::{Check, HP_MAX, LEVEL_MAX};
use fefw_save::units::{self, Item, Unit, UnitEdit, exp_in_level, raw_exp};

use super::state::AppState;
use super::stats::{can_set, points};

/// Order of the nine stat gains (index 0 is HP, as in `UnitEdit::Stat`); same order as the
/// reference's unit page.
pub const STAT_NAMES: [&str; 9] = [
    "HP", "Str", "Mag", "Dex", "Spd", "Lck", "Def", "Res", "Cha",
];

pub const READ_ONLY: &str = "Withdrawn units are read-only in this version";

pub const DUPLICATE: &str =
    "Two units in this slot share the same person id, so edits could hit the wrong one. This unit is read-only.";

/// The one unit with this person id. Refuses when the id appears more than once.
pub fn find_unit(units: &[Unit], person: u32) -> Result<&Unit, String> {
    let mut it = units.iter().filter(|u| u.person == person);
    let first = it
        .next()
        .ok_or_else(|| "That unit is no longer in this slot".to_string())?;
    if it.next().is_some() {
        return Err(DUPLICATE.into());
    }
    Ok(first)
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitRow {
    pub person: u32,
    pub start: usize,
    pub name: Label,
    pub level: u8,
    pub withdrawn: bool,
    pub search_text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ItemRow {
    pub id: u32,
    pub name: Label,
    pub forge: u8,
    pub magic: bool,
    pub kind: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnitDetail {
    pub person: u32,
    pub start: usize,
    pub name: Label,
    pub class: Label,
    pub class_id: u32,
    pub level: u8,
    pub exp_in_level: u32,
    pub exp_mismatch: bool,
    pub max_hp: u32,
    pub stats: [i16; 9],
    /// Sum of the nine stat gains.
    pub points: i32,
    /// The nine stats as of the last load or save of this slot (for Reset to loaded).
    pub baseline: Option<[i16; 9]>,
    /// The point limit for this unit's level; `None` when the budget is off.
    pub budget: Option<u32>,
    pub classes: Vec<(Label, u32, u8, u8)>,
    pub items: Vec<ItemRow>,
    pub skill_lists: Vec<Vec<(u32, Label)>>,
    pub growth_seed: Option<u32>,
    pub read_only: bool,
    /// Another unit in the slot has the same person id (edits are refused).
    pub duplicate: bool,
}

fn units_of(st: &AppState, slot: usize) -> Vec<Unit> {
    st.session
        .slots()
        .get(slot)
        .and_then(|s| units::list(&s.payload).ok())
        .unwrap_or_default()
}

/// Party order, withdrawn units last. Search text holds the label, key and hex id.
pub fn unit_rows(st: &AppState, slot: usize) -> Vec<UnitRow> {
    let n = &st.names;
    let mut rows: Vec<UnitRow> = units_of(st, slot)
        .iter()
        .map(|u| {
            let name = n.unit(u.person);
            let search_text = format!(
                "{} {} {:08x}",
                name.text,
                name.key.as_deref().unwrap_or(""),
                u.person
            );
            UnitRow {
                person: u.person,
                start: u.start,
                name,
                level: u.level,
                withdrawn: u.withdrawn,
                search_text,
            }
        })
        .collect();
    rows.sort_by_key(|r| r.withdrawn); // stable: keeps party order inside each group
    rows
}

/// True when the raw EXP total no longer fits the unit's level.
pub fn exp_mismatch(u: &Unit) -> bool {
    !(raw_exp(u.level, 0)..=raw_exp(u.level, 99)).contains(&u.exp)
}

/// The unit found by **person** (never by a remembered offset).
pub fn unit_detail(st: &AppState, slot: usize, person: u32) -> Option<UnitDetail> {
    let n: &Names = &st.names;
    let all = units_of(st, slot);
    let duplicate = matches!(find_unit(&all, person), Err(m) if m == DUPLICATE);
    let u = all.into_iter().find(|u| u.person == person)?;
    let items = u
        .items
        .iter()
        .map(|i| ItemRow {
            id: i.id,
            name: n.item(i.id),
            forge: n.item_info(i.id).map_or(0, |x| x.forge),
            magic: i.magic,
            kind: n.item_info(i.id).map(|x| x.kind),
        })
        .collect();
    Some(UnitDetail {
        person,
        start: u.start,
        name: n.unit(person),
        class: n.class(u.class),
        class_id: u.class,
        level: u.level,
        exp_in_level: exp_in_level(&u),
        exp_mismatch: exp_mismatch(&u),
        max_hp: u.max_hp,
        stats: u.stats,
        points: points(&u.stats),
        baseline: st.baseline_stats(slot, person),
        budget: st.budget.limit(u.level),
        classes: u
            .classes
            .iter()
            .map(|&(c, a, b)| (n.class(c), c, a, b))
            .collect(),
        items,
        skill_lists: u
            .skill_lists
            .iter()
            .map(|l| l.iter().map(|&s| (s, n.skill(s))).collect())
            .collect(),
        growth_seed: u.growth_seed,
        read_only: u.withdrawn || duplicate,
        duplicate,
    })
}

fn parse_in(text: &str, lo: u32, hi: u32, what: &str) -> Result<u32, String> {
    let t = text.trim();
    t.parse::<u32>()
        .ok()
        .filter(|v| (lo..=hi).contains(v))
        .ok_or_else(|| format!("{what} must be a whole number from {lo} to {hi}"))
}

/// Finds the unit, refuses withdrawn ones, builds the edit from it and applies it.
fn run(
    st: &mut AppState,
    slot: usize,
    person: u32,
    what: &str,
    build: impl FnOnce(&Unit) -> Result<UnitEdit, String>,
) -> Result<(), String> {
    let all = units_of(st, slot);
    let u = find_unit(&all, person)?.clone();
    if u.withdrawn {
        return Err(READ_ONLY.into());
    }
    let edit = build(&u)?;
    let r = st.session.edit_unit(slot, u.start, edit);
    st.apply(r, what)
}

/// Sets the level and moves the stored EXP total with it, as one undo step: the EXP into the
/// level is kept and the running total becomes `(level - 1) * 100 + EXP in level`. Both bytes
/// are read back before the step is kept. The same level again changes nothing.
pub fn set_level(st: &mut AppState, slot: usize, person: u32, text: &str) -> Result<(), String> {
    let level = parse_in(text, 1, u32::from(LEVEL_MAX), "Level")? as u8;
    let all = units_of(st, slot);
    let u = find_unit(&all, person)?.clone();
    if u.withdrawn {
        return Err(READ_ONLY.into());
    }
    if u.level == level {
        return Ok(());
    }
    let start = u.start;
    let exp = raw_exp(level, exp_in_level(&u));
    let r = st.session.edit(slot, "Changed level", |p| {
        let bytes = units::apply(p, start, UnitEdit::Level(level))?;
        let mid = Payload::parse(bytes)?;
        let bytes = units::apply(&mid, start, UnitEdit::Exp(exp))?;
        let field = |what: &'static str, want: i64, f: fn(&Unit) -> i64| Check::Value {
            what,
            read: Box::new(move |p| {
                units::list(p).ok()?.iter().find(|x| x.start == start).map(f)
            }),
            want,
        };
        let checks = vec![
            field("level", i64::from(level), |x| i64::from(x.level)),
            field("EXP", i64::from(exp), |x| i64::from(x.exp)),
        ];
        Ok((bytes, checks))
    });
    st.apply(r, "Changed level")
}

/// EXP into the level, 0-99; stored as the raw running total for the unit's current level.
pub fn set_exp_in_level(
    st: &mut AppState,
    slot: usize,
    person: u32,
    text: &str,
) -> Result<(), String> {
    let v = parse_in(text, 0, 99, "EXP in level")?;
    run(st, slot, person, "Changed EXP", |u| {
        Ok(UnitEdit::Exp(raw_exp(u.level, v)))
    })
}

/// Parses a typed stat value (range is checked by `set_stat`).
pub fn parse_stat(text: &str) -> Result<i32, String> {
    text.trim()
        .parse::<i32>()
        .map_err(|_| "Stats must be whole numbers".to_string())
}

/// Sets one stat gain, checked against the unit's level and the stat budget (see
/// `stats::can_set`). The same value again changes nothing.
pub fn set_stat(
    st: &mut AppState,
    slot: usize,
    person: u32,
    index: usize,
    value: i32,
) -> Result<(), String> {
    let budget = st.budget;
    run(st, slot, person, "Changed stat", |u| {
        can_set(&u.stats, index, value, u.level, budget.limit(u.level))?;
        if index == 0 {
            let hp = i64::from(u.max_hp) + i64::from(value) - i64::from(u.stats[0]);
            if !(1..=i64::from(HP_MAX)).contains(&hp) {
                return Err(format!("Max HP must stay from 1 to {HP_MAX}"));
            }
        }
        Ok(UnitEdit::Stat(index, value as i16))
    })
}

/// Puts the nine stats back to the values of the last load or save of this slot, as one undo
/// step; touches nothing else. Not checked against level or budget: it restores values that
/// were in the file.
pub fn reset_stats(st: &mut AppState, slot: usize, person: u32) -> Result<(), String> {
    let all = units_of(st, slot);
    let u = find_unit(&all, person)?.clone();
    if u.withdrawn {
        return Err(READ_ONLY.into());
    }
    let b = st
        .baseline_stats(slot, person)
        .ok_or("No loaded values for this unit")?;
    if u.stats == b {
        return Ok(());
    }
    let start = u.start;
    let r = st.session.edit(slot, "Reset stats", |p| {
        let mut cur = p.clone();
        for (i, &v) in b.iter().enumerate() {
            if cur_stats(&cur, start)?[i] != v {
                let bytes = units::apply(&cur, start, UnitEdit::Stat(i, v))?;
                cur = Payload::parse(bytes)?;
            }
        }
        let hp = units::list(&cur)?
            .iter()
            .find(|x| x.start == start)
            .map(|x| x.max_hp);
        if !hp.is_some_and(|h| (1..=HP_MAX).contains(&h)) {
            return Err(SaveError::Rejected(format!(
                "Max HP must stay from 1 to {HP_MAX}"
            )));
        }
        let check = Check::Text {
            what: "stats",
            read: Box::new(move |p| Some(format!("{:?}", cur_stats(p, start).ok()?))),
            want: format!("{b:?}"),
        };
        Ok((cur.bytes, vec![check]))
    });
    st.apply(r, "Reset stats to loaded")
}

fn cur_stats(p: &Payload, start: usize) -> fefw_save::error::Result<[i16; 9]> {
    units::list(p)?
        .iter()
        .find(|x| x.start == start)
        .map(|x| x.stats)
        .ok_or_else(|| SaveError::Rejected("no unit at that position".into()))
}

pub fn set_class(st: &mut AppState, slot: usize, person: u32, class: u32) -> Result<(), String> {
    run(st, slot, person, "Changed class", |_| {
        Ok(UnitEdit::Class(class))
    })
}

pub fn set_classes(
    st: &mut AppState,
    slot: usize,
    person: u32,
    list: Vec<(u32, u8, u8)>,
) -> Result<(), String> {
    run(st, slot, person, "Changed class list", |_| {
        Ok(UnitEdit::Classes(list))
    })
}

fn with_items(
    st: &mut AppState,
    slot: usize,
    person: u32,
    what: &str,
    f: impl FnOnce(&mut Vec<Item>) -> Result<(), String>,
) -> Result<(), String> {
    run(st, slot, person, what, |u| {
        let mut items = u.items.clone();
        f(&mut items)?;
        Ok(UnitEdit::Items(items))
    })
}

/// Replaces the item in `index` with a plain copy of `id` (a forged copy's extra bytes are
/// dropped with it).
pub fn set_item(
    st: &mut AppState,
    slot: usize,
    person: u32,
    index: usize,
    id: u32,
) -> Result<(), String> {
    with_items(st, slot, person, "Changed item", |items| {
        let it = items.get_mut(index).ok_or("No such item slot")?;
        if it.id != id {
            it.id = id;
            it.extra = None;
        }
        Ok(())
    })
}

pub fn remove_item(
    st: &mut AppState,
    slot: usize,
    person: u32,
    index: usize,
) -> Result<(), String> {
    with_items(st, slot, person, "Removed item", |items| {
        if index >= items.len() {
            return Err("No such item slot".into());
        }
        items.remove(index);
        Ok(())
    })
}

pub fn add_item(st: &mut AppState, slot: usize, person: u32, id: u32) -> Result<(), String> {
    with_items(st, slot, person, "Added item", |items| {
        items.push(Item {
            id,
            extra: None,
            magic: false,
        });
        Ok(())
    })
}

pub fn set_skill_list(
    st: &mut AppState,
    slot: usize,
    person: u32,
    list_index: usize,
    ids: Vec<u32>,
) -> Result<(), String> {
    run(st, slot, person, "Changed skills", |u| {
        if list_index >= u.skill_lists.len() {
            return Err("No such skill list".into());
        }
        Ok(UnitEdit::SkillList(list_index, ids))
    })
}
