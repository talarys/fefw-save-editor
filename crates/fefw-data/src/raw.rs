//! The raw model: table rows by key and messages by label, before names are resolved.
use crate::tables::BuildReport;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Kind {
    Unit,
    Class,
    Item,
    Skill,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Unit, Kind::Class, Kind::Item, Kind::Skill];

    /// File stem of the table (`<stem>.bin`).
    pub fn table_stem(self) -> &'static str {
        match self {
            Kind::Unit => "Person",
            Kind::Class => "Job",
            Kind::Item => "Item",
            Kind::Skill => "Skill",
        }
    }

    /// File stem of the message file (`<stem>.msbt.zst`).
    pub fn msg_stem(self) -> &'static str {
        self.table_stem()
    }

    /// Columns kept besides the name label.
    pub fn whitelist(self) -> &'static [&'static str] {
        match self {
            Kind::Unit => &["兵種"],
            Kind::Item => &["種類", "耐久", "用途"],
            Kind::Class | Kind::Skill => &[],
        }
    }

    pub fn from_stem(stem: &str) -> Option<Kind> {
        let base = stem
            .strip_suffix("_P0")
            .or_else(|| stem.strip_suffix("_P1"))
            .unwrap_or(stem);
        Kind::ALL.into_iter().find(|k| k.table_stem() == base)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Int(i64),
    Str(String),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RawRow {
    pub key: String,
    /// The `名前` column: a message label.
    pub label: Option<String>,
    pub fields: BTreeMap<String, Value>,
}

impl RawRow {
    pub fn int(&self, field: &str) -> Option<i64> {
        match self.fields.get(field)? {
            Value::Int(n) => Some(*n),
            Value::Str(_) => None,
        }
    }

    pub fn str(&self, field: &str) -> Option<&str> {
        match self.fields.get(field)? {
            Value::Str(s) => Some(s),
            Value::Int(_) => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct RawData {
    pub rows: BTreeMap<Kind, Vec<RawRow>>,
    /// Each base table's field list in order (mods address columns by index).
    pub field_names: BTreeMap<Kind, Vec<String>>,
    pub messages: BTreeMap<Kind, HashMap<String, String>>,
    /// Identifier-like strings found in the tables (flag name candidates).
    pub strings: BTreeSet<String>,
    /// Characters of the support matrix (`Reliance.bin` row keys without `RID_`), in table order.
    pub reliance: Vec<String>,
    pub report: BuildReport,
    index: BTreeMap<Kind, HashMap<String, usize>>,
}

impl RawData {
    pub fn row(&self, kind: Kind, key: &str) -> Option<&RawRow> {
        let i = *self.index.get(&kind)?.get(key)?;
        self.rows.get(&kind)?.get(i)
    }

    /// Adds a row, or merges into the row with the same key: fields the new row sets replace
    /// the old ones, the rest stay.
    pub fn upsert(&mut self, kind: Kind, row: RawRow) {
        let index = self.index.entry(kind).or_default();
        let rows = self.rows.entry(kind).or_default();
        match index.get(&row.key) {
            Some(&i) => {
                if let Some(old) = rows.get_mut(i) {
                    if row.label.is_some() {
                        old.label = row.label;
                    }
                    old.fields.extend(row.fields);
                }
            }
            None => {
                index.insert(row.key.clone(), rows.len());
                rows.push(row);
            }
        }
    }
}
