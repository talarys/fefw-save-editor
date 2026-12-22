//! Support pairs: which two characters, which conversation flags, and (if known) the point order.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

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
