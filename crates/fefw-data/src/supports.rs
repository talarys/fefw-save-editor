//! Support pairs: which two characters, which conversation flags, and (if known) the point order.
use crate::raw::{Kind, RawData};
use crate::tables::Entry;
use fefw_save::hash::{fnv1_32, id_hash};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One support pair with its conversation flags (rank letter, flag id).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SupportPair {
    pub a: String,
    pub b: String,
    pub a_name: Option<String>,
    pub b_name: Option<String>,
    pub flags: Vec<(char, u32)>,
    pub inferred: bool,
}

/// How support-point table rows map to character pairs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum PointOrder {
    /// Point-table pair hash to the two characters.
    Derived {
        pairs: HashMap<u32, (String, String)>,
    },
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SupportNames {
    pub pairs: Vec<SupportPair>,
    pub points: PointOrder,
}

impl SupportNames {
    /// The pair hashes of the point table; empty when the order is unknown. This is the
    /// `known_pairs` argument of `fefw_save::supports::find_table`.
    pub fn known_point_pairs(&self) -> HashSet<u32> {
        match &self.points {
            PointOrder::Derived { pairs } => pairs.keys().copied().collect(),
            PointOrder::Unknown => HashSet::new(),
        }
    }
}

const RANKS: [char; 4] = ['C', 'B', 'A', 'S'];
const PREFIX: &str = "支援会話_";

fn flag_key(a: &str, b: &str, rank: char) -> String {
    format!("{PREFIX}{a}_{b}_{rank}")
}

/// Splits `<A>_<B>` where both halves are known characters; with no such split, a single `_`
/// is taken as the separator, anything else is ambiguous.
fn split_pair(rest: &str, known: &HashSet<&str>) -> Option<(String, String)> {
    let cuts: Vec<usize> = rest.match_indices('_').map(|(i, _)| i).collect();
    for &i in &cuts {
        let (a, b) = (&rest[..i], &rest[i + 1..]);
        if known.contains(a) && known.contains(b) {
            return Some((a.to_string(), b.to_string()));
        }
    }
    match cuts.as_slice() {
        [i] if *i > 0 && *i + 1 < rest.len() => {
            Some((rest[..*i].to_string(), rest[i + 1..].to_string()))
        }
        _ => None,
    }
}

fn unit_name(units: &HashMap<u32, Entry>, who: &str) -> Option<String> {
    units
        .get(&id_hash(&format!("PID_{who}")))
        .and_then(|e| e.name.clone())
}

/// Support-point table order: the row's pair hash is the 32-bit FNV-1 of
/// `RID_<A>_RID_<B>`, over the characters of the support matrix. Both orders are listed
/// because the matrix order says nothing about which one the table stores.
fn derive_points(chars: &[String]) -> PointOrder {
    if chars.len() < 2 {
        return PointOrder::Unknown;
    }
    let mut pairs = HashMap::new();
    for a in chars {
        for b in chars {
            if a != b {
                let h = fnv1_32(format!("RID_{a}_RID_{b}").as_bytes());
                pairs.entry(h).or_insert_with(|| (a.clone(), b.clone()));
            }
        }
    }
    PointOrder::Derived { pairs }
}

pub fn build(raw: &RawData, units: &HashMap<u32, Entry>) -> SupportNames {
    let mut known: HashSet<&str> = raw.reliance.iter().map(String::as_str).collect();
    for row in raw.rows.get(&Kind::Unit).into_iter().flatten() {
        if let Some(x) = row.key.strip_prefix("PID_") {
            known.insert(x);
        }
    }
    let mut grouped: BTreeMap<(String, String), Vec<char>> = BTreeMap::new();
    for s in &raw.strings {
        let Some(rest) = s.strip_prefix(PREFIX) else {
            continue;
        };
        let Some((pair, rank)) = rest.rsplit_once('_') else {
            continue;
        };
        let mut rc = rank.chars();
        let (Some(rank), None) = (rc.next(), rc.next()) else {
            continue;
        };
        if !RANKS.contains(&rank) {
            continue;
        }
        if let Some(p) = split_pair(pair, &known) {
            let ranks = grouped.entry(p).or_default();
            if !ranks.contains(&rank) {
                ranks.push(rank);
            }
        }
    }
    let make = |a: &str, b: &str, ranks: &[char], inferred: bool| {
        let mut ranks = ranks.to_vec();
        ranks.sort_by_key(|r| RANKS.iter().position(|x| x == r));
        SupportPair {
            a: a.to_string(),
            b: b.to_string(),
            a_name: unit_name(units, a),
            b_name: unit_name(units, b),
            flags: ranks
                .iter()
                .map(|&r| (r, id_hash(&flag_key(a, b, r))))
                .collect(),
            inferred,
        }
    };
    let mut pairs: Vec<SupportPair> = grouped
        .iter()
        .map(|((a, b), ranks)| make(a, b, ranks, false))
        .collect();
    if pairs.len() < 50 && raw.reliance.len() >= 2 {
        pairs.clear();
        for (i, a) in raw.reliance.iter().enumerate() {
            for b in &raw.reliance[..i] {
                pairs.push(make(a, b, &RANKS, true));
                pairs.push(make(b, a, &RANKS, true));
            }
        }
    }
    SupportNames {
        pairs,
        points: derive_points(&raw.reliance),
    }
}
