//! The Flags page model: every flag of the slot with its name, value and "changed" state.
use std::collections::HashMap;

use fefw_data::{Label, Names};
use fefw_save::blocks::Payload;
use fefw_save::flags::maps;
use fefw_save::session::Session;

use super::search::Query;
use super::state::AppState;

#[derive(Debug, Clone, PartialEq)]
pub struct FlagRow {
    pub map: usize,
    pub hash: u32,
    pub label: Label,
    pub value: i32,
    /// The value in the slot's file as loaded or last saved; `None` for a flag that is new.
    pub saved: Option<i32>,
    /// Lowercase `text key hash` for searching.
    pub search_text: String,
}

impl FlagRow {
    pub fn changed(&self) -> bool {
        self.saved != Some(self.value)
    }
}

/// All flags of every map, sorted by label text (unknown ones last, by hash).
pub fn flag_rows(s: &Session, slot: usize, n: &Names) -> Vec<FlagRow> {
    let Some(sl) = s.slots().get(slot) else {
        return Vec::new();
    };
    let saved: Option<HashMap<(usize, u32), i32>> = Payload::parse(sl.file.payload.clone())
        .ok()
        .map(|p| {
            maps(&p)
                .into_iter()
                .flat_map(|m| m.flags.into_iter().map(|f| ((f.map, f.hash), f.value)))
                .collect()
        });
    let mut rows: Vec<FlagRow> = maps(&sl.payload)
        .into_iter()
        .flat_map(|m| m.flags)
        .map(|f| {
            let label = n.flag(f.hash);
            let search_text = format!(
                "{} {} {:08x}",
                label.text.to_lowercase(),
                label.key.as_deref().unwrap_or("").to_lowercase(),
                f.hash
            );
            FlagRow {
                map: f.map,
                hash: f.hash,
                saved: match &saved {
                    Some(m) => m.get(&(f.map, f.hash)).copied(),
                    None => Some(f.value), // cannot compare: show as unchanged
                },
                value: f.value,
                label,
                search_text,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        (!a.label.known, &a.label.text, a.hash, a.map).cmp(&(!b.label.known, &b.label.text, b.hash, b.map))
    });
    rows
}

/// Indices of the rows matching the query (and, with `changed_only`, differing from the file).
pub fn filter(rows: &[FlagRow], q: &Query, changed_only: bool) -> Vec<usize> {
    let words: Vec<&str> = q
        .words
        .iter()
        .map(|w| w.strip_prefix("0x").filter(|r| !r.is_empty()).unwrap_or(w))
        .collect();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            (!changed_only || r.changed()) && words.iter().all(|w| r.search_text.contains(w))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Parses a flag value: decimal or `0x` hex, optionally negative (the engine then refuses it).
pub fn parse_value(text: &str) -> Result<i32, String> {
    let t = text.trim();
    let (neg, body) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let n = match body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        Some(h) => i64::from_str_radix(h, 16),
        None => body.parse::<i64>(),
    }
    .map_err(|_| "A flag value is a whole number (decimal or 0x hex)".to_string())?;
    i32::try_from(if neg { -n } else { n })
        .map_err(|_| "A flag value must fit in 32 bits".to_string())
}

pub fn set_flag(
    st: &mut AppState,
    slot: usize,
    map: usize,
    hash: u32,
    text: &str,
) -> Result<(), String> {
    let v = parse_value(text)?;
    let cur = st
        .session
        .slots()
        .get(slot)
        .and_then(|s| maps(&s.payload).into_iter().nth(map))
        .and_then(|m| m.flags.into_iter().find(|f| f.hash == hash))
        .map(|f| f.value);
    if cur == Some(v) {
        return Ok(());
    }
    let r = st.session.edit_flag(slot, map, hash, v);
    st.apply(r, "Changed flag")
}
