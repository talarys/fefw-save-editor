mod common;
use common::{colliding_keys, int_cell, str_cell, tiny_table};
use fefw_data::base::read_base;
use fefw_data::raw::{Kind, RawData, RawRow, Value};
use fefw_data::tables::{Label, resolve};
use fefw_save::hash::id_hash;

fn row(key: &str, label: Option<&str>, fields: &[(&str, Value)]) -> RawRow {
    RawRow {
        key: key.to_string(),
        label: label.map(str::to_string),
        fields: fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect(),
    }
}

fn msgs(raw: &mut RawData, kind: Kind, entries: &[(&str, &str)]) {
    raw.messages.insert(
        kind,
        entries
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
    );
}

#[test]
fn resolve_names_and_fallbacks() {
    let mut raw = RawData::default();
    raw.upsert(Kind::Item, row("IID_A", Some("MIID_A"), &[]));
    raw.upsert(Kind::Item, row("IID_B", Some("MIID_B"), &[]));
    raw.upsert(Kind::Item, row("IID_X", Some("MIID_X"), &[]));
    raw.upsert(Kind::Item, row("IID_X＋３", None, &[]));
    msgs(
        &mut raw,
        Kind::Item,
        &[("MIID_A", "Alpha"), ("MIID_X", "Ex")],
    );
    let t = resolve(raw);
    let a = &t.items[&id_hash("IID_A")];
    assert_eq!(a.name.as_deref(), Some("Alpha"));
    let b = Label::from_entry(id_hash("IID_B"), t.items.get(&id_hash("IID_B")));
    assert_eq!(b.text, "IID_B");
    assert!(b.known);
    let id = id_hash("IID_X＋３");
    assert_eq!(t.items[&id].name.as_deref(), Some("Ex +3"));
    let (name, key) = ("Ex +3", "IID_X＋３");
    let l = Label::from_entry(id, t.items.get(&id));
    assert_eq!((l.text.as_str(), l.key.as_deref()), (name, Some(key)));
    assert_eq!(Label::unknown(0xC0FFEE).text, "unknown 0x00C0FFEE");
}

#[test]
fn forge_level_is_recorded() {
    let mut raw = RawData::default();
    raw.upsert(
        Kind::Item,
        row("IID_X＋３", None, &[("種類", Value::Int(1))]),
    );
    let t = resolve(raw);
    assert_eq!(t.item_info[&id_hash("IID_X＋３")].forge, 3);
}

#[test]
fn generic_unit_gets_class_label() {
    let mut raw = RawData::default();
    raw.upsert(Kind::Class, row("JID_Y", Some("MJID_Y"), &[]));
    raw.upsert(
        Kind::Unit,
        row(
            "PID_SC01_02_x",
            None,
            &[("兵種", Value::Str("JID_Y".into()))],
        ),
    );
    raw.upsert(
        Kind::Unit,
        row(
            "PID_SC01_03_x",
            None,
            &[("兵種", Value::Str("JID_Z".into()))],
        ),
    );
    msgs(&mut raw, Kind::Class, &[("MJID_Y", "Lancer")]);
    let t = resolve(raw);
    let u = &t.units[&id_hash("PID_SC01_02_x")];
    assert_eq!(u.name.as_deref(), Some("Lancer (generic)"));
    assert!(u.inferred);
    assert_eq!(t.units[&id_hash("PID_SC01_03_x")].name, None);
}

#[test]
fn collision_inside_category() {
    let (a, b) = colliding_keys("IID_C");
    let mut raw = RawData::default();
    raw.upsert(Kind::Item, row(&a, None, &[]));
    raw.upsert(Kind::Item, row(&b, None, &[]));
    let t = resolve(raw);
    assert_eq!(t.items.len(), 1);
    assert_eq!(t.items[&id_hash(&a)].key, a);
    assert_eq!(t.report.collisions.len(), 1);
    assert_eq!(t.report.collisions[0].kept, a);
    assert_eq!(t.report.collisions[0].dropped, b);
}

#[test]
fn own_slot_rule() {
    let mut raw = RawData::default();
    let cases = [
        ("IID_U1", 9, 1, 0, false),
        ("IID_U2", 9, 2, 0, true),
        ("IID_K7", 7, 1, 0, true),
        ("IID_K8", 8, 1, 0, false),
        ("IID_SH", 13, 1, 26, true),
        ("IID_S7", 13, 1, 27, true),
        ("IID_S9", 13, 1, 29, true),
        ("IID_SX", 13, 1, 25, false),
        ("IID_SY", 13, 1, 30, false),
    ];
    for (k, kind, uses, usage, _) in cases {
        raw.upsert(
            Kind::Item,
            row(
                k,
                None,
                &[
                    ("種類", Value::Int(kind)),
                    ("耐久", Value::Int(uses)),
                    ("用途", Value::Int(usage)),
                ],
            ),
        );
    }
    let t = resolve(raw);
    for (k, _, _, _, want) in cases {
        let i = &t.item_info[&id_hash(k)];
        assert_eq!(i.own_slot, want, "{k}");
        assert!(i.own_slot_inferred);
    }
}

#[test]
fn missing_parts_still_build() {
    let dir = tempfile::tempdir().unwrap();
    let gd = dir.path().join("GameData");
    std::fs::create_dir_all(&gd).unwrap();
    let mut cells = str_cell("MIID_A");
    cells.extend(int_cell(1, 1));
    let bin = tiny_table(
        &[("名前", "string", 8), ("種類", "u8", 1)],
        &[("IID_A", cells)],
    );
    std::fs::write(gd.join("Item.bin"), bin).unwrap();
    let raw = read_base(dir.path());
    let t = resolve(raw);
    assert!(t.items.contains_key(&id_hash("IID_A")));
    assert_eq!(t.item_info[&id_hash("IID_A")].kind, 1);
    let w = t.report.warnings.join("\n");
    assert!(w.contains("Msg"), "{w}");
    assert!(
        w.contains("Person.bin") && w.contains("Job.bin") && w.contains("Skill.bin"),
        "{w}"
    );
}

#[test]
fn upsert_merges_fields() {
    let mut raw = RawData::default();
    raw.upsert(
        Kind::Item,
        row(
            "IID_A",
            Some("L1"),
            &[("種類", Value::Int(1)), ("耐久", Value::Int(5))],
        ),
    );
    raw.upsert(Kind::Item, row("IID_A", None, &[("耐久", Value::Int(9))]));
    let r = raw.row(Kind::Item, "IID_A").unwrap();
    assert_eq!(r.label.as_deref(), Some("L1"));
    assert_eq!((r.int("種類"), r.int("耐久")), (Some(1), Some(9)));
    assert_eq!(raw.rows[&Kind::Item].len(), 1);
}

#[test]
fn base_build_from_dump() {
    let Some(src) = common::dump() else { return };
    let start = std::time::Instant::now();
    let raw = read_base(&src.romfs);
    let reliance = raw.reliance.clone();
    let t = resolve(raw);
    println!("built in {:?}", start.elapsed());
    assert!(
        (1300..=1500).contains(&t.items.len()),
        "items {}",
        t.items.len()
    );
    assert!(
        (2800..=3100).contains(&t.units.len()),
        "units {}",
        t.units.len()
    );
    assert!(
        (120..=160).contains(&t.classes.len()),
        "classes {}",
        t.classes.len()
    );
    assert!(
        (2800..=2950).contains(&t.skills.len()),
        "skills {}",
        t.skills.len()
    );
    let named = |m: &std::collections::HashMap<u32, fefw_data::tables::Entry>| {
        m.values().filter(|e| e.name.is_some()).count() * 100 / m.len()
    };
    assert!(
        named(&t.classes) >= 80,
        "classes named {}%",
        named(&t.classes)
    );
    assert!(named(&t.skills) >= 60, "skills named {}%", named(&t.skills));
    let forged = t.item_info.values().filter(|i| i.forge > 0).count();
    assert!(forged >= 400, "forged {forged}");
    // structural pick: a Reliance character that has a unit row with an English name
    let named_reliance = reliance
        .iter()
        .filter_map(|x| t.units.get(&id_hash(&format!("PID_{x}"))))
        .find_map(|u| u.name.as_deref());
    let name = named_reliance.expect("a named Reliance character");
    assert!(!name.is_empty() && name.is_ascii());
}
