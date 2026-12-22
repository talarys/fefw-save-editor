mod common;
use common::{colliding_keys, int_cell, str_cell, tiny_table};
use fefw_data::base::read_base;
use fefw_data::mods::{apply_all, apply_file, find_patch_files};
use fefw_data::raw::{Kind, RawData};
use fefw_data::tables::{Collision, resolve};
use fefw_save::hash::id_hash;
use std::path::Path;

fn item_table(rows: &[(&str, &str, u8)]) -> Vec<u8> {
    let rows: Vec<(&str, Vec<u8>)> = rows
        .iter()
        .map(|(k, label, kind)| {
            let mut c = str_cell(label);
            c.extend(int_cell(u64::from(*kind), 1));
            (*k, c)
        })
        .collect();
    tiny_table(&[("名前", "string", 8), ("種類", "u8", 1)], &rows)
}

fn base_with(rows: &[(&str, &str, u8)]) -> (tempfile::TempDir, RawData) {
    let dir = tempfile::tempdir().unwrap();
    let gd = dir.path().join("GameData");
    std::fs::create_dir_all(&gd).unwrap();
    std::fs::write(gd.join("Item.bin"), item_table(rows)).unwrap();
    let raw = read_base(dir.path());
    (dir, raw)
}

fn write_mod(root: &Path, name: &str, file: &str, json: &str) {
    let d = root.join(name).join("romfs/GameData/Classes");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(file), json).unwrap();
}

fn apply_json(raw: &mut RawData, json: &str) -> std::path::PathBuf {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p.json");
    std::fs::write(&p, json).unwrap();
    let r = apply_file(raw, &p);
    assert!(r.is_ok(), "{r:?}");
    let keep = d.keep();
    keep.join("p.json")
}

#[test]
fn upsert_adds_item_with_inline_text() {
    let (_d, mut raw) = base_with(&[("IID_BASE", "MIID_BASE", 1)]);
    apply_json(
        &mut raw,
        r#"{"table_patches":{"/GameData/Item.bin":[
            {"op":"UPSERT_KEYED_ROW","sheet":0,"key":"IID_TEST_A","columns":{"0":"MIID_TEST_A","1":3}}]},
          "msbt_patches":{"Item":{"labels":{"MIID_TEST_A":{"text":{"USen":"Us","EUen":"Test Blade"}}}}}}"#,
    );
    let t = resolve(raw);
    assert_eq!(
        t.items[&id_hash("IID_TEST_A")].name.as_deref(),
        Some("Test Blade")
    );
    assert_eq!(t.item_info[&id_hash("IID_TEST_A")].kind, 3);
}

#[test]
fn clone_from_and_patch() {
    let (_d, mut raw) = base_with(&[("IID_BASE", "MIID_BASE", 5)]);
    let before = raw.report.warnings.len();
    let p = apply_json(
        &mut raw,
        r#"{"table_patches":{"/GameData/Item.bin":[
            {"op":"UPSERT_KEYED_ROW","key":"IID_COPY","clone_from":"IID_BASE"},
            {"op":"PATCH_EXISTING_ROW","target_key":"IID_BASE","columns":{"1":6}},
            {"op":"PATCH_EXISTING_ROW","key":"IID_ABSENT","columns":{"1":6}}]}}"#,
    );
    let copy = raw.row(Kind::Item, "IID_COPY").unwrap();
    assert_eq!(copy.label.as_deref(), Some("MIID_BASE"));
    assert_eq!(copy.int("種類"), Some(5));
    assert_eq!(
        raw.row(Kind::Item, "IID_BASE").unwrap().int("種類"),
        Some(6)
    );
    assert!(raw.row(Kind::Item, "IID_ABSENT").is_none());
    assert_eq!(raw.report.warnings.len(), before + 1);
    assert!(raw.report.warnings[before].starts_with(&p.display().to_string()));
}

#[test]
fn group_rows_with_keys_are_upserted() {
    let (_d, mut raw) = base_with(&[("IID_BASE", "MIID_BASE", 5)]);
    let before = raw.report.warnings.len();
    apply_json(
        &mut raw,
        r#"{"table_patches":{"/GameData/Item.bin":[
            {"op":"APPEND_GROUP_ROWS","group":"g","rows":[{"_row_key":"IID_G1","1":2},{"1":9}]},
            {"op":"SET_GROUP_ROWS","sheet":1,"rows":[{"key":"IID_OTHER_SHEET"}]}]}}"#,
    );
    assert_eq!(raw.row(Kind::Item, "IID_G1").unwrap().int("種類"), Some(2));
    assert!(raw.row(Kind::Item, "IID_OTHER_SHEET").is_none());
    assert_eq!(raw.report.warnings.len(), before);
}

#[test]
fn custom_skill_and_class() {
    let mut raw = RawData::default();
    apply_json(
        &mut raw,
        r#"{"custom_skills":[{"key":"SID_TEST","name_id":"MSID_TEST","localization":{"EUen":{"name":"Test Art"}}}],
            "classes":[{"key":"JID_TEST","name_id":"MJID_TEST"}],
            "msbt_patches":{"Job":{"labels":{"MJID_TEST":{"text":{"USen":"Test Class"}}}},"Other":{"labels":{}}}}"#,
    );
    let t = resolve(raw);
    assert_eq!(
        t.skills[&id_hash("SID_TEST")].name.as_deref(),
        Some("Test Art")
    );
    assert_eq!(
        t.classes[&id_hash("JID_TEST")].name.as_deref(),
        Some("Test Class")
    );
}

#[test]
fn unknown_op_is_skipped() {
    let (_d, mut raw) = base_with(&[]);
    let before = raw.report.warnings.len();
    let p = apply_json(
        &mut raw,
        r#"{"table_patches":{"/GameData/Item.bin":[
            {"op":"EXPLODE","key":"IID_X"},
            {"sheet":0,"key":"IID_Y"},
            {"op":"UPSERT_KEYED_ROW","key":"IID_OK","columns":{"1":4}},
            {"op":"UPSERT_KEYED_ROW"}]},
          "table_patches_note":1}"#,
    );
    assert_eq!(raw.row(Kind::Item, "IID_OK").unwrap().int("種類"), Some(4));
    assert!(raw.row(Kind::Item, "IID_X").is_none());
    assert_eq!(raw.report.warnings.len(), before + 3);
    for w in &raw.report.warnings[before..] {
        assert!(w.starts_with(&p.display().to_string()), "{w}");
    }
}

#[test]
fn missing_sections_and_bad_json() {
    let (_d, mut raw) = base_with(&[("IID_BASE", "MIID_BASE", 5)]);
    let before = raw.report.warnings.len();
    apply_json(&mut raw, "{}");
    assert_eq!(raw.report.warnings.len(), before);

    let mods = tempfile::tempdir().unwrap();
    write_mod(mods.path(), "m1", "a.json", "[1,2]");
    write_mod(mods.path(), "m1", "b.json", "not json");
    write_mod(
        mods.path(),
        "m2",
        "c.json",
        "\u{FEFF}{\"classes\":[{\"key\":\"JID_BOM\"}]}",
    );
    apply_all(&mut raw, mods.path());
    assert_eq!(raw.report.mod_files, 3);
    assert_eq!(raw.report.warnings.len(), before + 2);
    assert!(raw.row(Kind::Class, "JID_BOM").is_some());
    let files = find_patch_files(mods.path());
    assert_eq!(files.len(), 3);
    assert!(files.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn base_mod_collision() {
    let (a, b) = colliding_keys("IID_C");
    let (_d, mut raw) = base_with(&[(a.as_str(), "MIID_A", 1)]);
    apply_json(
        &mut raw,
        &format!(
            r#"{{"table_patches":{{"/GameData/Item.bin":[{{"op":"UPSERT_KEYED_ROW","key":"{b}"}}]}}}}"#
        ),
    );
    let t = resolve(raw);
    assert_eq!(t.items.len(), 1);
    assert_eq!(t.items[&id_hash(&a)].key, a);
    assert_eq!(
        t.report.collisions,
        vec![Collision {
            id: id_hash(&a),
            kept: a,
            dropped: b
        }]
    );
}

#[test]
fn same_key_overrides() {
    let (_d, mut raw) = base_with(&[("IID_BASE", "MIID_BASE", 1)]);
    apply_json(
        &mut raw,
        r#"{"table_patches":{"/GameData/Item.bin":[{"op":"UPSERT_KEYED_ROW","key":"IID_BASE","columns":{"0":"MIID_NEW"}}]},
            "msbt_patches":{"Item":{"labels":{"MIID_NEW":{"text":{"EUen":"New"}}}}}}"#,
    );
    let t = resolve(raw);
    assert!(t.report.collisions.is_empty());
    assert_eq!(t.items[&id_hash("IID_BASE")].name.as_deref(), Some("New"));
}

#[test]
fn mods_from_dump() {
    let Some(src) = common::dump() else { return };
    let Some(mods) = src.mods.as_deref() else {
        println!("skip: no mods folder");
        return;
    };
    let files = find_patch_files(mods);
    assert!(!files.is_empty());
    let base = resolve(read_base(&src.romfs));
    let mut raw = read_base(&src.romfs);
    let before = raw.report.warnings.len();
    apply_all(&mut raw, mods);
    let new_warnings = raw.report.warnings[before..].to_vec();
    let prefixes: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
    for w in &new_warnings {
        assert!(
            prefixes.iter().any(|p| w.starts_with(p.as_str())),
            "warning without a file path"
        );
    }
    let t = resolve(raw);
    println!(
        "mod files {}, warnings {}, items {} -> {}, units {} -> {}, skills {} -> {}, classes {} -> {}",
        files.len(),
        new_warnings.len(),
        base.items.len(),
        t.items.len(),
        base.units.len(),
        t.units.len(),
        base.skills.len(),
        t.skills.len(),
        base.classes.len(),
        t.classes.len()
    );
    assert!(t.items.len() >= base.items.len());
    assert!(t.units.len() >= base.units.len());
    assert!(t.skills.len() >= base.skills.len());
    assert_eq!(t.report.mod_files, files.len());
    // column mapping sanity, structure only: mod-added items mostly have a name, and the numeric
    // columns stay inside the range the base game uses
    let added: Vec<_> = t
        .items
        .iter()
        .filter(|(id, _)| !base.items.contains_key(id))
        .collect();
    if !added.is_empty() {
        let named = added.iter().filter(|(_, e)| e.name.is_some()).count();
        let pct = named * 100 / added.len();
        println!("mod-added items {}, named {pct}%", added.len());
        assert!(pct >= 50, "mod-added items named {pct}%");
    }
    let max = |f: fn(&fefw_data::tables::ItemInfo) -> u8| {
        base.item_info.values().map(f).max().unwrap_or(0)
    };
    let (mk, mu, mg) = (max(|i| i.kind), max(|i| i.uses), max(|i| i.usage));
    for (id, i) in &t.item_info {
        assert!(i.kind <= mk, "kind {} > {mk} for {id}", i.kind);
        // mods may raise durability above the base maximum; only absurd values flag a bad column
        assert!(i.uses <= mu.max(99), "uses {} > {mu} for {id}", i.uses);
        assert!(i.usage <= mg, "usage {} > {mg} for {id}", i.usage);
    }
}
