mod common;
use common::{int_cell, tiny_table};
use fefw_data::raw::RawData;
use fefw_data::supports::{self, PointOrder, SupportNames};
use fefw_data::tables::Entry;
use fefw_data::{base, tables};
use fefw_save::hash::{fnv1_32, id_hash};
use std::collections::HashMap;

#[test]
fn pairs_from_flag_strings() {
    let mut raw = RawData::default();
    raw.strings.insert("支援会話_甲_乙_C".into());
    raw.strings.insert("支援会話_甲_乙_B".into());
    raw.strings.insert("支援会話_甲_乙_X".into()); // not a rank
    let mut units = HashMap::new();
    units.insert(
        id_hash("PID_甲"),
        Entry {
            key: "PID_甲".into(),
            name: Some("Ko".into()),
            inferred: false,
        },
    );
    let s = supports::build(&raw, &units);
    let p = s
        .pairs
        .iter()
        .find(|p| p.a == "甲" && p.b == "乙")
        .expect("pair");
    assert_eq!(p.a_name.as_deref(), Some("Ko"));
    assert_eq!(p.b_name, None);
    assert!(!p.inferred);
    assert_eq!(
        p.flags,
        vec![
            ('C', id_hash("支援会話_甲_乙_C")),
            ('B', id_hash("支援会話_甲_乙_B"))
        ]
    );
}

#[test]
fn underscore_in_names_uses_known_characters() {
    let mut raw = RawData::default();
    raw.reliance = vec!["A_x".into(), "B".into()];
    raw.strings.insert("支援会話_A_x_B_C".into());
    let s = supports::build(&raw, &HashMap::new());
    assert!(s.pairs.iter().any(|p| p.a == "A_x" && p.b == "B"));
}

#[test]
fn fallback_is_inferred() {
    let mut raw = RawData::default();
    raw.reliance = vec!["P".into(), "Q".into(), "R".into()];
    let s = supports::build(&raw, &HashMap::new());
    assert_eq!(s.pairs.len(), 6);
    assert!(s.pairs.iter().all(|p| p.inferred && p.flags.len() == 4));
}

#[test]
fn reliance_read_from_table() {
    let dir = tempfile::tempdir().unwrap();
    let gd = dir.path().join("GameData");
    std::fs::create_dir_all(&gd).unwrap();
    let rows = [("RID_P", int_cell(0, 1)), ("RID_Q", int_cell(0, 1))];
    std::fs::write(
        gd.join("Reliance.bin"),
        tiny_table(&[("x", "u8", 1)], &rows),
    )
    .unwrap();
    let raw = base::read_base(dir.path());
    assert_eq!(raw.reliance, vec!["P", "Q"]);
    let t = tables::resolve(raw);
    assert_eq!(t.supports.pairs.len(), 2);
}

#[test]
fn points_hash_is_derived_from_matrix_characters() {
    let mut raw = RawData::default();
    raw.reliance = vec!["P".into(), "Q".into()];
    let s = supports::build(&raw, &HashMap::new());
    let known = s.known_point_pairs();
    assert!(known.contains(&fnv1_32(b"RID_P_RID_Q")));
    assert!(known.contains(&fnv1_32(b"RID_Q_RID_P")));
    assert_eq!(known.len(), 2);
}

#[test]
fn unknown_points_give_empty_known_set() {
    let s = SupportNames {
        pairs: Vec::new(),
        points: PointOrder::Unknown,
    };
    assert!(s.known_point_pairs().is_empty());
    assert!(SupportNames::default().known_point_pairs().is_empty());
    // fewer than two characters: nothing to derive
    let mut raw = RawData::default();
    raw.reliance = vec!["P".into()];
    assert_eq!(
        supports::build(&raw, &HashMap::new()).points,
        PointOrder::Unknown
    );
}

#[test]
fn supports_from_dump() {
    let Some(src) = common::dump() else { return };
    let t = tables::resolve(base::read_base(&src.romfs));
    println!("pairs: {}", t.supports.pairs.len());
    assert!((150..=400).contains(&t.supports.pairs.len()));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Ok(raw) = std::fs::read(root.join("fixtures/slots/Auto")) else {
        println!("skip: no fixture slot");
        return;
    };
    let file = fefw_save::container::SlotFile::read(&raw).unwrap();
    let payload = fefw_save::blocks::Payload::parse(file.payload).unwrap();
    // None of the fixture saves holds a conversation flag by these names (unconfirmed why:
    // no flag of the 505 harvested names is in any save), so only report the count.
    let present = fefw_save::supports::present_flags(&payload);
    let any = t
        .supports
        .pairs
        .iter()
        .flat_map(|p| p.flags.iter())
        .filter(|(_, id)| present.contains(id))
        .count();
    println!("support flags present in the save: {any}");
    if matches!(t.supports.points, PointOrder::Derived { .. }) {
        let rows = fefw_save::supports::find_table(&payload, &t.supports.known_point_pairs())
            .expect("point table");
        println!("point rows: {}", rows.len());
        assert!(rows.len() > 100);
    }
}
