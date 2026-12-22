mod common;
use common::{int_cell, str_cell, tiny_msbt, tiny_table};
use fefw_data::cache;
use fefw_data::{Category, Names, Origin, Sources};
use fefw_save::hash::id_hash;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn make_romfs(root: &Path) {
    let gd = root.join("GameData");
    std::fs::create_dir_all(&gd).unwrap();
    let rows = vec![("IID_BASE", {
        let mut c = str_cell("MIID_BASE");
        c.extend(int_cell(1, 1));
        c
    })];
    std::fs::write(
        gd.join("Item.bin"),
        tiny_table(&[("名前", "string", 8), ("種類", "u8", 1)], &rows),
    )
    .unwrap();
    let msg = root.join("Msg").join("EUen");
    std::fs::create_dir_all(&msg).unwrap();
    let z = zstd::encode_all(&tiny_msbt(&[("MIID_BASE", "Base Item")])[..], 1).unwrap();
    std::fs::write(msg.join("Item.msbt.zst"), z).unwrap();
}

fn write_patch(mods: &Path, file: &str, keys: &[&str]) {
    let d = mods.join("m1/romfs/GameData/Classes");
    std::fs::create_dir_all(&d).unwrap();
    let rows: Vec<String> = keys
        .iter()
        .map(|k| {
            format!(r#"{{"op":"UPSERT_KEYED_ROW","sheet":0,"key":"{k}","columns":{{"1":2}}}}"#)
        })
        .collect();
    let json = format!(
        r#"{{"table_patches":{{"/GameData/Item.bin":[{}]}}}}"#,
        rows.join(",")
    );
    std::fs::write(d.join(file), json).unwrap();
}

fn later(path: &Path, secs: u64) {
    let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() + Duration::from_secs(secs))
        .unwrap();
}

fn names_files(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("names-"))
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn ids_only_never_fails() {
    let n = Names::load_or_build(None, None);
    assert!(matches!(n.origin, Origin::IdsOnly(_)));
    let l = n.unit(0x00C0FFEE);
    assert_eq!(l.text, "unknown 0x00C0FFEE");
    assert!(!l.known && l.key.is_none());
    assert_eq!(n.count(), 0);
    assert!(n.all(Category::Item).is_empty());
    assert!(n.item_info(1).is_none());
    assert!(n.supports().pairs.is_empty());
    assert!(n.report().is_none());
    for c in [Category::Class, Category::Skill, Category::Flag] {
        assert!(!n.label(c, 7).known);
    }
}

#[test]
fn romfs_without_gamedata_is_ids_only() {
    let d = tempfile::tempdir().unwrap();
    let src = Sources {
        romfs: d.path().to_path_buf(),
        mods: None,
    };
    let n = Names::load_or_build(Some(&src), None);
    assert!(matches!(n.origin, Origin::IdsOnly(_)));
}

#[test]
fn store_load_round_trip() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    let t = Names::build(&src);
    let cdir = d.path().join("cache");
    cache::store(&cdir, 7, &t).unwrap();
    assert_eq!(cache::load(&cdir, 7), Some(t.clone()));
    assert_eq!(cache::load(&cdir, 8), None);
    assert_eq!(
        cache::path(&cdir, 7).file_name().unwrap().to_string_lossy(),
        "names-0000000000000007.bin"
    );
    assert!(!cdir.join("names-0000000000000007.bin.tmp").exists());
    // a temp file left by a crashed run is cleaned up by the next store
    let stale = cdir.join("names-0000000000000007.4242.tmp");
    std::fs::write(&stale, b"half").unwrap();
    cache::store(&cdir, 7, &t).unwrap();
    assert!(!stale.exists());
    assert_eq!(names_files(&cdir), 1);
    // storing another key removes the first file
    cache::store(&cdir, 9, &t).unwrap();
    assert_eq!(names_files(&cdir), 1);
    assert_eq!(cache::load(&cdir, 7), None);
}

#[test]
fn corrupt_cache_is_rebuilt() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    let cdir = d.path().join("cache");
    let key = cache::input_key(&src).unwrap();
    std::fs::create_dir_all(&cdir).unwrap();
    std::fs::write(cache::path(&cdir, key), b"garbage").unwrap();
    assert_eq!(cache::load(&cdir, key), None);
    let n = Names::load_or_build(Some(&src), Some(&cdir));
    assert_eq!(n.origin, Origin::Built);
    assert!(cache::load(&cdir, key).is_some());
    // valid zstd and JSON, wrong format number
    let bad = br#"{"format":999,"key":0,"tables":{}}"#;
    std::fs::write(
        cache::path(&cdir, key),
        zstd::encode_all(&bad[..], 1).unwrap(),
    )
    .unwrap();
    assert_eq!(cache::load(&cdir, key), None);
    // valid zstd, JSON that is not a cache
    std::fs::write(
        cache::path(&cdir, key),
        zstd::encode_all(&b"[1]"[..], 1).unwrap(),
    )
    .unwrap();
    assert_eq!(cache::load(&cdir, key), None);
    assert_eq!(
        Names::load_or_build(Some(&src), Some(&cdir)).origin,
        Origin::Built
    );
    assert_eq!(
        Names::load_or_build(Some(&src), Some(&cdir)).origin,
        Origin::Cache
    );
}

#[test]
fn unwritable_cache_dir_is_a_warning() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    // a file where the cache folder should be
    let blocked = d.path().join("blocked");
    std::fs::write(&blocked, b"x").unwrap();
    let n = Names::load_or_build(Some(&src), Some(&blocked.join("sub")));
    assert_eq!(n.origin, Origin::Built);
    assert!(
        n.report()
            .unwrap()
            .warnings
            .iter()
            .any(|w| w.contains("cache"))
    );
    assert!(n.item(id_hash("IID_BASE")).known);
}

#[test]
fn mod_change_invalidates() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let mods = d.path().join("mods");
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: Some(mods.clone()),
    };
    let cdir = d.path().join("cache");
    write_patch(&mods, "a.json", &["IID_M1"]);
    let k1 = cache::input_key(&src).unwrap();
    let n = Names::load_or_build(Some(&src), Some(&cdir));
    assert_eq!(n.origin, Origin::Built);
    assert!(n.item(id_hash("IID_M1")).known);
    assert_eq!(
        Names::load_or_build(Some(&src), Some(&cdir)).origin,
        Origin::Cache
    );

    write_patch(&mods, "a.json", &["IID_M1", "IID_M2"]);
    let k2 = cache::input_key(&src).unwrap();
    assert_ne!(k1, k2);
    let n = Names::load_or_build(Some(&src), Some(&cdir));
    assert_eq!(n.origin, Origin::Built);
    assert!(n.item(id_hash("IID_M2")).known);
    assert_eq!(names_files(&cdir), 1);
    assert!(!cache::path(&cdir, k1).exists());

    // same size, later modification time
    later(&mods.join("m1/romfs/GameData/Classes/a.json"), 3600);
    let k3 = cache::input_key(&src).unwrap();
    assert!(k3 != k1 && k3 != k2);
    assert_eq!(
        Names::load_or_build(Some(&src), Some(&cdir)).origin,
        Origin::Built
    );

    // a second patch file
    write_patch(&mods, "b.json", &["IID_M3"]);
    let k4 = cache::input_key(&src).unwrap();
    assert!(![k1, k2, k3].contains(&k4));
    let n = Names::load_or_build(Some(&src), Some(&cdir));
    assert_eq!(n.origin, Origin::Built);
    assert!(n.item(id_hash("IID_M3")).known);
    assert_eq!(names_files(&cdir), 1);

    // `rebuild` ignores a valid cache
    assert_eq!(Names::rebuild(&src, Some(&cdir)).origin, Origin::Built);
}

#[test]
fn dump_change_invalidates() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    let k1 = cache::input_key(&src).unwrap();
    assert_eq!(k1, cache::input_key(&src).unwrap());
    later(&d.path().join("romfs/GameData/Item.bin"), 3600);
    assert_ne!(k1, cache::input_key(&src).unwrap());
    let k2 = cache::input_key(&src).unwrap();
    later(&d.path().join("romfs/Msg/EUen/Item.msbt.zst"), 3600);
    assert_ne!(k2, cache::input_key(&src).unwrap());
}

#[test]
fn all_is_sorted_and_labels_resolve() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    let n = Names::load_or_build(Some(&src), None);
    let l = n.item(id_hash("IID_BASE"));
    assert_eq!(l.text, "Base Item");
    let all = n.all(Category::Item);
    assert_eq!(all.len(), 1);
    assert!(n.count() >= 1);
    assert!(n.item_info(id_hash("IID_BASE")).is_some());
}

#[test]
fn second_load_hits_cache() {
    let Some(src) = common::dump() else { return };
    let d = tempfile::tempdir().unwrap();
    let first = Names::load_or_build(Some(&src), Some(d.path()));
    assert_eq!(first.origin, Origin::Built);
    let t = std::time::Instant::now();
    let second = Names::load_or_build(Some(&src), Some(d.path()));
    println!("cache load: {:?}", t.elapsed());
    assert_eq!(second.origin, Origin::Cache);
    assert_eq!(first.count(), second.count());
    assert_eq!(first.tables, second.tables);
}

#[test]
fn logic_revision_is_part_of_the_key() {
    let d = tempfile::tempdir().unwrap();
    make_romfs(&d.path().join("romfs"));
    let src = Sources {
        romfs: d.path().join("romfs"),
        mods: None,
    };
    let k = cache::input_key(&src).unwrap();
    assert_eq!(k, cache::input_key_with(&src, cache::LOGIC).unwrap());
    assert_ne!(k, cache::input_key_with(&src, cache::LOGIC + 1).unwrap());
}
