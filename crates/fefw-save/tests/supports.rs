mod common;
use std::collections::HashSet;

use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::supports::{self, LEVEL_POINTS};
use serde_json::Value;

fn load(raw: &[u8]) -> Payload {
    Payload::parse(SlotFile::read(raw).unwrap().payload).unwrap()
}

fn known(o: &Value) -> HashSet<u32> {
    o["support_known_hashes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect()
}

#[test]
fn support_table_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let o = oracle(&name);
        let got = supports::find_table(&load(&raw), &known(&o));
        if o["support_table"].is_null() {
            assert!(got.is_none(), "{name}");
            continue;
        }
        let want = o["support_table"].as_object().unwrap();
        let rows = got.unwrap_or_else(|| panic!("{name}: no table"));
        assert_eq!(rows.len(), want.len(), "{name} rows");
        for r in rows {
            let w = &want[&r.pair.to_string()];
            assert_eq!(u64::from(r.points), w[0].as_u64().unwrap(), "{name}");
            assert_eq!(u64::from(r.extra), w[1].as_u64().unwrap(), "{name}");
            assert_eq!(r.offset as u64, w[2].as_u64().unwrap(), "{name}");
        }
    }
}

#[test]
fn present_flags_count_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let want = oracle(&name)["present_flags_count"].as_u64().unwrap();
        assert_eq!(
            supports::present_flags(&load(&raw)).len() as u64,
            want,
            "{name}"
        );
    }
}

#[test]
fn set_points_round_trip() {
    let Some((_, raw)) = fixture_slots().into_iter().find(|(n, _)| n == "Auto") else {
        return;
    };
    let k = known(&oracle("Auto"));
    let mut p = load(&raw);
    let before = supports::find_table(&p, &k).unwrap();
    supports::set_points(&mut p, before[0].offset, 150).unwrap();
    let after = supports::find_table(&p, &k).unwrap();
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0].points, 150);
    assert_eq!(after[0].pair, before[0].pair);
    assert_eq!(after[0].extra, before[0].extra);
    assert_eq!(&after[1..], &before[1..]);
    assert!(supports::set_points(&mut p, usize::MAX - 3, 1).is_err());
}

#[test]
fn levels() {
    assert_eq!(supports::level_of(0), 1);
    for (i, &need) in LEVEL_POINTS.iter().enumerate().skip(1) {
        assert_eq!(supports::level_of(need - 1), i as u8, "below {need}");
        assert_eq!(supports::level_of(need), i as u8 + 1, "at {need}");
        assert_eq!(supports::next_level_at(need - 1), Some(need));
    }
    assert_eq!(supports::next_level_at(3200), None);
}
