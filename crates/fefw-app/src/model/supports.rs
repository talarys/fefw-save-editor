//! The Supports page model: support points per pair and the recorded conversations.
use std::collections::HashSet;

use fefw_data::{Label, Names, PointOrder};
use fefw_save::hash::id_hash;
use fefw_save::session::Session;
use fefw_save::supports::{LEVEL_POINTS, level_of, next_level_at, present_flags};

use super::state::AppState;

pub const NO_TABLE_TEXT: &str = "Support points could not be located in this save.";

/// Level letters by `level_of(points) - 1`.
pub const LETTERS: [&str; 5] = ["-", "C", "B", "A", "S"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Talk {
    pub rank: char,
    pub flag: u32,
    pub seen: bool,
    pub inferred: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SupportRow {
    pub pair: u32,
    pub a: String,
    pub b: String,
    pub points: u32,
    /// `level_of(points)`, 1 to 5.
    pub level: u8,
    pub next_at: Option<u32>,
    pub offset: usize,
    pub talks: Vec<Talk>,
    pub names_inferred: bool,
    pub search_text: String,
}

/// A pair with recorded conversations, shown when the point table is not found.
#[derive(Debug, Clone, PartialEq)]
pub struct Recorded {
    pub a: String,
    pub b: String,
    pub talks: Vec<Talk>,
    pub search_text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SupportView {
    pub rows: Vec<SupportRow>,
    /// Rows whose pair hash no known pair explains (shown as `unknown 0x...`).
    pub unnamed: Vec<SupportRow>,
    pub table_found: bool,
    pub recorded: Vec<Recorded>,
}

pub fn letter(level: u8) -> &'static str {
    LETTERS[usize::from(level.clamp(1, 5)) - 1]
}

fn person(n: &Names, key: &str, shown: &Option<String>) -> String {
    let l: Label = n.unit(id_hash(&format!("PID_{key}")));
    match (l.known, shown) {
        (true, _) => l.text,
        (false, Some(s)) => s.clone(),
        (false, None) => key.to_string(),
    }
}

fn talks_for(n: &Names, a: &str, b: &str, seen: &HashSet<u32>) -> (Vec<Talk>, bool) {
    let mut out: Vec<Talk> = Vec::new();
    let mut inferred = false;
    for p in n
        .supports()
        .pairs
        .iter()
        .filter(|p| (p.a == a && p.b == b) || (p.a == b && p.b == a))
    {
        inferred |= p.inferred;
        for &(rank, flag) in &p.flags {
            if !out.iter().any(|t| t.flag == flag) {
                out.push(Talk {
                    rank,
                    flag,
                    seen: seen.contains(&flag),
                    inferred: p.inferred,
                });
            }
        }
    }
    (out, inferred)
}

pub fn support_rows(s: &Session, slot: usize, n: &Names) -> SupportView {
    let none = SupportView {
        rows: Vec::new(),
        unnamed: Vec::new(),
        table_found: false,
        recorded: Vec::new(),
    };
    let Some(sl) = s.slots().get(slot) else {
        return none;
    };
    let seen = present_flags(&sl.payload);
    let sup = n.supports();
    let table = fefw_save::supports::find_table(&sl.payload, &sup.known_point_pairs());
    let (Some(table), PointOrder::Derived { pairs }) = (table, &sup.points) else {
        // no table: list the pairs whose conversations the save records
        let recorded = sup
            .pairs
            .iter()
            .filter_map(|p| {
                let (talks, _) = talks_for(n, &p.a, &p.b, &seen);
                talks.iter().any(|t| t.seen).then(|| Recorded {
                    a: person(n, &p.a, &p.a_name),
                    b: person(n, &p.b, &p.b_name),
                    search_text: format!("{} {} {} {}", p.a, p.b, person(n, &p.a, &p.a_name), person(n, &p.b, &p.b_name)),
                    talks,
                })
            })
            .collect();
        return SupportView { recorded, ..none };
    };
    let mut rows = Vec::new();
    let mut unnamed = Vec::new();
    for r in table {
        let level = level_of(r.points);
        let mut row = SupportRow {
            pair: r.pair,
            a: String::new(),
            b: String::new(),
            points: r.points,
            level,
            next_at: next_level_at(r.points),
            offset: r.offset,
            talks: Vec::new(),
            names_inferred: false,
            search_text: String::new(),
        };
        match pairs.get(&r.pair) {
            Some((ka, kb)) => {
                let name_of = |k: &str| {
                    let hint = sup.pairs.iter().find_map(|p| {
                        if p.a == k {
                            Some(p.a_name.clone())
                        } else if p.b == k {
                            Some(p.b_name.clone())
                        } else {
                            None
                        }
                    });
                    person(n, k, &hint.flatten())
                };
                row.a = name_of(ka);
                row.b = name_of(kb);
                let (talks, inferred) = talks_for(n, ka, kb, &seen);
                row.talks = talks;
                row.names_inferred = inferred;
                row.search_text = format!("{} {} {ka} {kb} {:08x}", row.a, row.b, r.pair);
                rows.push(row);
            }
            None => {
                row.a = format!("unknown 0x{:08X}", r.pair);
                row.search_text = format!("{} {:08x}", row.a, r.pair);
                unnamed.push(row);
            }
        }
    }
    SupportView {
        rows,
        unnamed,
        table_found: true,
        recorded: Vec::new(),
    }
}

/// Sets a pair's points from text (`0..=LEVEL_POINTS[4]`).
pub fn set_points(st: &mut AppState, slot: usize, pair: u32, text: &str) -> Result<(), String> {
    let max = LEVEL_POINTS[LEVEL_POINTS.len() - 1];
    let v: u32 = text
        .trim()
        .parse()
        .ok()
        .filter(|v| *v <= max)
        .ok_or_else(|| format!("Support points must be a whole number from 0 to {max}"))?;
    let view = support_rows(&st.session, slot, &st.names);
    let row = view
        .rows
        .iter()
        .chain(view.unnamed.iter())
        .find(|r| r.pair == pair)
        .ok_or("That support pair is not in this save")?;
    if row.points == v {
        return Ok(());
    }
    let known = st.names.supports().known_point_pairs();
    let r = st.session.edit_support(slot, row.offset, pair, &known, v);
    st.apply(r, "Changed support points")
}

/// Sets the points a level starts at; `level` is the letter index (0 `-`, 1 C, 2 B, 3 A, 4 S).
pub fn set_level(st: &mut AppState, slot: usize, pair: u32, level: u8) -> Result<(), String> {
    let p = LEVEL_POINTS
        .get(usize::from(level))
        .ok_or("Support level must be 0 to 4")?;
    set_points(st, slot, pair, &p.to_string())
}
