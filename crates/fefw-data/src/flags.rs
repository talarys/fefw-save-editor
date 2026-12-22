//! Flag names: identifier-like strings harvested from the tables, plus derived names.
use crate::raw::{Kind, RawData};
use crate::supports::SupportNames;
use crate::tables::{BuildReport, Entry, insert};
use fefw_save::hash::id_hash;
use std::collections::{BTreeSet, HashMap};

fn is_ascii_ident(s: &str) -> bool {
    let b = s.as_bytes();
    b.first()
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

fn qualifies(run: &[u8]) -> Option<&str> {
    if !(3..=80).contains(&run.len()) {
        return None;
    }
    let s = std::str::from_utf8(run).ok()?;
    if s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let ok = is_ascii_ident(s) || (s.contains('_') && !s.starts_with(|c: char| c.is_ascii_digit()));
    ok.then_some(s)
}

/// Adds every identifier-like NUL-separated string in `bytes` to `out`.
pub fn harvest(bytes: &[u8], out: &mut BTreeSet<String>) {
    for run in bytes.split(|&b| b == 0) {
        if let Some(s) = qualifies(run) {
            out.insert(s.to_string());
        }
    }
}

/// The flag-name table. Specific names (recruited, met, support conversations) go in first so
/// they win over the plain harvested strings. Collisions are reported, the first entry stays.
pub fn build(
    raw: &RawData,
    units: &HashMap<u32, Entry>,
    supports: &SupportNames,
    report: &mut BuildReport,
) -> HashMap<u32, Entry> {
    let mut out: HashMap<u32, Entry> = HashMap::new();
    let mut local = BuildReport::default();
    let mut add =
        |out: &mut HashMap<u32, Entry>, key: String, name: Option<String>, inferred: bool| {
            insert(
                out,
                &mut local,
                Entry {
                    key,
                    name,
                    inferred,
                },
            );
        };
    if let Some(rows) = raw.rows.get(&Kind::Unit) {
        for row in rows {
            let Some(x) = row.key.strip_prefix("PID_") else {
                continue;
            };
            let who = units
                .get(&id_hash(&row.key))
                .and_then(|u| u.name.clone())
                .unwrap_or_else(|| x.to_string());
            add(
                &mut out,
                format!("加入_{x}"),
                Some(format!("Recruited: {who}")),
                false,
            );
            add(
                &mut out,
                format!("面識_{x}"),
                Some(format!("Met: {who}")),
                false,
            );
        }
    }
    for pair in &supports.pairs {
        let a = pair.a_name.as_deref().unwrap_or(&pair.a);
        let b = pair.b_name.as_deref().unwrap_or(&pair.b);
        for &(rank, _) in &pair.flags {
            let key = format!("支援会話_{}_{}_{rank}", pair.a, pair.b);
            add(
                &mut out,
                key,
                Some(format!("Support {a} \u{2013} {b} ({rank})")),
                // the hash of this pattern is not verified against any real save
                true,
            );
        }
    }
    for s in &raw.strings {
        add(&mut out, s.clone(), None, false);
    }
    for kind in Kind::ALL {
        for row in raw.rows.get(&kind).into_iter().flatten() {
            add(&mut out, row.key.clone(), None, false);
        }
    }
    // a collision between two keys of the same category is already in the report (from the
    // category pass), whichever of the two was kept there; list each pair once
    for c in local.collisions {
        let seen = report.collisions.iter().any(|r| {
            r.id == c.id
                && ((r.kept == c.kept && r.dropped == c.dropped)
                    || (r.kept == c.dropped && r.dropped == c.kept))
        });
        if !seen {
            report.collisions.push(c);
        }
    }
    out
}
