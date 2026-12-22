//! The resolved name tables, keyed by `id_hash(key)`.
use crate::raw::{Kind, RawData, RawRow};
pub use crate::supports::SupportNames;
use fefw_save::hash::id_hash;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub key: Option<String>,
    pub known: bool,
    pub inferred: bool,
}

impl Label {
    pub fn unknown(id: u32) -> Label {
        Label {
            text: format!("unknown 0x{id:08X}"),
            key: None,
            known: false,
            inferred: false,
        }
    }

    pub fn from_entry(id: u32, entry: Option<&Entry>) -> Label {
        match entry {
            None => Label::unknown(id),
            Some(e) => Label {
                text: e.name.clone().unwrap_or_else(|| e.key.clone()),
                key: Some(e.key.clone()),
                known: true,
                inferred: e.inferred,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub name: Option<String>,
    pub inferred: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemInfo {
    pub kind: u8,
    pub uses: u8,
    pub usage: u8,
    pub forge: u8,
    pub own_slot: bool,
    /// Always true: the rule comes from observed convoys, not from game data.
    pub own_slot_inferred: bool,
    /// Position of the item among the item rows (the base tables first, then mod rows); a
    /// stacking item's convoy slot is `row + constant`; the constant differs between game
    /// versions, so the app learns it from the stacks already in the convoy (inferred).
    #[serde(default)]
    pub row: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collision {
    pub id: u32,
    pub kept: String,
    pub dropped: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BuildReport {
    pub warnings: Vec<String>,
    pub collisions: Vec<Collision>,
    pub mod_files: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NameTables {
    pub units: HashMap<u32, Entry>,
    pub classes: HashMap<u32, Entry>,
    pub items: HashMap<u32, Entry>,
    pub skills: HashMap<u32, Entry>,
    pub flags: HashMap<u32, Entry>,
    pub item_info: HashMap<u32, ItemInfo>,
    pub supports: SupportNames,
    pub report: BuildReport,
}

/// `kind <= 7`, `uses >= 2`, or type 13 with usage 26-29 (shields and the like; 27 and 29 were
/// seen in several convoy slots of game-written saves) takes a convoy slot of its own.
pub fn own_slot(kind: u8, uses: u8, usage: u8) -> bool {
    uses >= 2 || kind <= 7 || (kind == 13 && (26..=29).contains(&usage))
}

/// Forge level from a trailing fullwidth plus and fullwidth digit 1-9, and the key without it.
fn split_forge(key: &str) -> (&str, u8) {
    let mut chars = key.chars().rev();
    if let (Some(d), Some('\u{FF0B}')) = (chars.next(), chars.next())
        && ('\u{FF11}'..='\u{FF19}').contains(&d)
    {
        let level = (d as u32 - 0xFF10) as u8;
        let cut = key.len() - '\u{FF0B}'.len_utf8() - d.len_utf8();
        return (&key[..cut], level);
    }
    (key, 0)
}

fn message<'a>(raw: &'a RawData, kind: Kind, row: &RawRow) -> Option<&'a str> {
    let label = row.label.as_deref()?;
    let text = raw.messages.get(&kind)?.get(label)?;
    (!text.is_empty()).then_some(text.as_str())
}

pub(crate) fn insert(
    map: &mut HashMap<u32, Entry>,
    report: &mut BuildReport,
    entry: Entry,
) -> Option<u32> {
    let id = id_hash(&entry.key);
    match map.get(&id) {
        Some(old) if old.key != entry.key => {
            report.collisions.push(Collision {
                id,
                kept: old.key.clone(),
                dropped: entry.key,
            });
            None
        }
        Some(_) => Some(id),
        None => {
            map.insert(id, entry);
            Some(id)
        }
    }
}

fn byte(v: Option<i64>) -> u8 {
    v.map_or(0, |n| n.clamp(0, 255) as u8)
}

pub fn resolve(raw: RawData) -> NameTables {
    let mut t = NameTables {
        report: raw.report.clone(),
        ..NameTables::default()
    };
    let empty: Vec<RawRow> = Vec::new();
    let rows = |k: Kind| raw.rows.get(&k).unwrap_or(&empty);

    for row in rows(Kind::Class) {
        let name = message(&raw, Kind::Class, row).map(str::to_string);
        let e = Entry {
            key: row.key.clone(),
            name,
            inferred: false,
        };
        insert(&mut t.classes, &mut t.report, e);
    }
    for row in rows(Kind::Skill) {
        let name = message(&raw, Kind::Skill, row).map(str::to_string);
        let e = Entry {
            key: row.key.clone(),
            name,
            inferred: false,
        };
        insert(&mut t.skills, &mut t.report, e);
    }
    for row in rows(Kind::Unit) {
        let mut e = Entry {
            key: row.key.clone(),
            name: message(&raw, Kind::Unit, row).map(str::to_string),
            inferred: false,
        };
        let generic =
            row.key.starts_with("PID_SC") || row.key.starts_with("DN_") || row.key.contains('兵');
        if e.name.is_none() && generic {
            e.inferred = true;
            let class = row
                .str("兵種")
                .and_then(|k| t.classes.get(&id_hash(k)))
                .and_then(|c| c.name.as_deref());
            e.name = class.map(|c| format!("{c} (generic)"));
        }
        insert(&mut t.units, &mut t.report, e);
    }
    for (row_index, row) in rows(Kind::Item).iter().enumerate() {
        let (base_key, forge) = split_forge(&row.key);
        let mut name = message(&raw, Kind::Item, row).map(str::to_string);
        if name.is_none()
            && forge > 0
            && let Some(base) = raw.row(Kind::Item, base_key)
        {
            name = message(&raw, Kind::Item, base).map(str::to_string);
        }
        if forge > 0 {
            name = name.map(|n| format!("{n} +{forge}"));
        }
        let e = Entry {
            key: row.key.clone(),
            name,
            inferred: false,
        };
        let Some(id) = insert(&mut t.items, &mut t.report, e) else {
            continue;
        };
        if ["種類", "耐久", "用途"]
            .iter()
            .any(|f| row.fields.contains_key(*f))
        {
            let (kind, uses, usage) = (
                byte(row.int("種類")),
                byte(row.int("耐久")),
                byte(row.int("用途")),
            );
            t.item_info.entry(id).or_insert(ItemInfo {
                kind,
                uses,
                usage,
                forge,
                own_slot: own_slot(kind, uses, usage),
                own_slot_inferred: true,
                row: u32::try_from(row_index).unwrap_or(u32::MAX),
            });
        }
    }
    t.supports = crate::supports::build(&raw, &t.units);
    t.flags = crate::flags::build(&raw, &t.units, &t.supports, &mut t.report);
    t
}
