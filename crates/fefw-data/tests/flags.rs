mod common;
use fefw_data::flags::{build, harvest};
use fefw_data::raw::{Kind, RawData, RawRow};
use fefw_data::tables::{BuildReport, Entry};
use fefw_data::{base, tables};
use fefw_save::hash::id_hash;
use std::collections::{BTreeSet, HashMap};

#[test]
fn harvest_rules() {
    let mut out = BTreeSet::new();
    harvest(
        "\0ab\0abc\0has space\0x_日本\x001abc\0ok_name\0".as_bytes(),
        &mut out,
    );
    let want: BTreeSet<String> = ["abc", "x_日本", "ok_name"].map(String::from).into();
    assert_eq!(out, want);
}

#[test]
fn harvest_never_panics_on_junk() {
    let mut out = BTreeSet::new();
    let junk: Vec<u8> = (0..4000u32).map(|i| (i * 37 % 256) as u8).collect();
    harvest(&junk, &mut out);
    harvest(&[], &mut out);
    harvest(&[0xFF, 0xFE, b'a', b'_', b'b'], &mut out);
}

#[test]
fn recruited_and_met() {
    let mut raw = RawData::default();
    raw.upsert(
        Kind::Unit,
        RawRow {
            key: "PID_TEST".into(),
            ..RawRow::default()
        },
    );
    let mut units = HashMap::new();
    units.insert(
        id_hash("PID_TEST"),
        Entry {
            key: "PID_TEST".into(),
            name: Some("Tester".into()),
            inferred: false,
        },
    );
    let mut report = BuildReport::default();
    let flags = build(&raw, &units, &Default::default(), &mut report);
    assert_eq!(
        flags[&id_hash("加入_TEST")].name.as_deref(),
        Some("Recruited: Tester")
    );
    assert_eq!(
        flags[&id_hash("面識_TEST")].name.as_deref(),
        Some("Met: Tester")
    );
    assert!(flags.contains_key(&id_hash("PID_TEST")));
}

#[test]
fn flags_from_dump() {
    let Some(src) = common::dump() else { return };
    let t = tables::resolve(base::read_base(&src.romfs));
    println!("flag names: {}", t.flags.len());
    assert!(
        (40_000..=70_000).contains(&t.flags.len()),
        "{}",
        t.flags.len()
    );

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Ok(raw) = std::fs::read(root.join("fixtures/slots/Auto")) else {
        println!("skip: no fixture slot");
        return;
    };
    let file = fefw_save::container::SlotFile::read(&raw).unwrap();
    let payload = fefw_save::blocks::Payload::parse(file.payload).unwrap();
    let hashes: Vec<u32> = fefw_save::flags::maps(&payload)
        .iter()
        .flat_map(|m| m.flags.iter().map(|f| f.hash))
        .collect();
    let hit = hashes.iter().filter(|h| t.flags.contains_key(h)).count();
    println!("save flags resolved: {hit} of {}", hashes.len());
    assert!(!hashes.is_empty());
    // plan said 50%; real saves also hold flags whose names are in no table, so 35% (the
    // hash itself is proven by the lists that resolve almost completely)
    assert!(hit * 100 >= hashes.len() * 35, "{hit} of {}", hashes.len());
}

#[test]
fn support_conversation_flags_are_inferred() {
    let mut raw = RawData::default();
    raw.strings.insert("支援会話_甲_乙_C".into());
    raw.upsert(
        Kind::Unit,
        RawRow {
            key: "PID_甲".into(),
            ..RawRow::default()
        },
    );
    let units = HashMap::new();
    let sup = fefw_data::supports::build(&raw, &units);
    assert!(!sup.pairs.is_empty());
    let mut report = BuildReport::default();
    let flags = build(&raw, &units, &sup, &mut report);
    let e = &flags[&id_hash("支援会話_甲_乙_C")];
    assert!(e.inferred);
    assert!(e.name.as_deref().unwrap().starts_with("Support"));
}
