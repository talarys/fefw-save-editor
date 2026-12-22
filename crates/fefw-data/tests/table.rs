mod common;
use common::{int_cell, str_cell, tiny_table};
use fefw_data::table::Table;

fn sample() -> Vec<u8> {
    let fields = [("名前", "string", 8), ("耐久", "u8", 1), ("値", "s16", 2)];
    let row = |name: &str, uses: u64, v: i16| {
        let mut c = str_cell(name);
        c.extend(int_cell(uses, 1));
        c.extend(v.to_le_bytes());
        c
    };
    tiny_table(
        &fields,
        &[
            ("IID_A", row("MIID_A", 7, -3)),
            ("IID_B", row("MIID_B", 9, 300)),
            ("IID_C", row("MIID_C", 1, 0)),
        ],
    )
}

#[test]
fn tiny_table_round_trip() {
    let bytes = sample();
    let t = Table::read(&bytes).unwrap();
    assert_eq!(t.fields.len(), 3);
    assert_eq!(t.fields[0].name, "名前");
    assert_eq!(t.fields[1].ty, "u8");
    assert_eq!(t.rows.len(), 3);
    assert_eq!(t.rows[0].key, "IID_A");
    assert_eq!(t.field_index("耐久"), Some(1));
    assert_eq!(t.field_index("nope"), None);
    let r = &t.rows[0];
    assert_eq!(t.str_field(&bytes, r, "名前").as_deref(), Some("MIID_A"));
    assert_eq!(t.int_field(&bytes, r, "耐久"), Some(7));
    assert_eq!(t.int_field(&bytes, r, "値"), Some(-3));
    assert_eq!(t.int_field(&bytes, &t.rows[1], "値"), Some(300));
    assert_eq!(
        t.str_field(&bytes, &t.rows[2], "名前").as_deref(),
        Some("MIID_C")
    );
    // wrong kind of access
    assert_eq!(t.str_field(&bytes, r, "耐久"), None);
    assert_eq!(t.int_field(&bytes, r, "nope"), None);
}

#[test]
fn truncation_never_panics() {
    let bytes = sample();
    let full = Table::read(&bytes).unwrap().rows.len();
    for n in 0..=bytes.len() {
        let cut = &bytes[..n];
        if let Ok(t) = Table::read(cut) {
            assert!(t.rows.len() <= full);
            for r in &t.rows {
                let _ = t.str_field(cut, r, "名前");
                let _ = t.int_field(cut, r, "値");
            }
        }
    }
}

#[test]
fn bad_pointer_is_rejected() {
    let mut bytes = sample();
    let t = Table::read(&bytes).unwrap();
    // point the second row's key past the end of the file
    let at = t.rows[1].at + 8;
    bytes[at..at + 8].copy_from_slice(&(1u64 << 40).to_le_bytes());
    let t2 = Table::read(&bytes).unwrap();
    assert_eq!(t2.rows.len(), 1);
    // a string field pointing past the end
    let mut bytes = sample();
    let off = t.fields[0].offset;
    let at = t.rows[0].at + off;
    bytes[at..at + 8].copy_from_slice(&(1u64 << 40).to_le_bytes());
    let t3 = Table::read(&bytes).unwrap();
    assert_eq!(t3.str_field(&bytes, &t3.rows[0], "名前"), None);
    // a string without a NUL before the end of the file
    let mut bytes = sample();
    let last = bytes.len() - 1;
    bytes[last] = b'x';
    let t4 = Table::read(&bytes).unwrap();
    // the last pool entry is row 2's name: it no longer terminates
    assert_eq!(t4.rows.len(), 3);
    assert_eq!(t4.str_field(&bytes, &t4.rows[2], "名前"), None);
}

#[test]
fn not_a_table() {
    assert!(Table::read(b"").is_err());
    assert!(Table::read(&[0u8; 100]).is_err());
}

/// Keys of a table stem and its `_P0`/`_P1` patch files, plus the main table.
fn dump_table(
    src: &fefw_data::Sources,
    stem: &str,
) -> Option<(Vec<u8>, Table, std::collections::BTreeSet<String>)> {
    let dir = src.romfs.join("GameData");
    let bytes = std::fs::read(dir.join(format!("{stem}.bin"))).ok()?;
    let t = Table::read(&bytes).unwrap();
    let mut keys: std::collections::BTreeSet<String> =
        t.rows.iter().map(|r| r.key.clone()).collect();
    for p in ["_P0", "_P1"] {
        if let Ok(b) = std::fs::read(dir.join(format!("{stem}{p}.bin")))
            && let Ok(pt) = Table::read(&b)
        {
            keys.extend(pt.rows.iter().map(|r| r.key.clone()));
        }
    }
    Some((bytes, t, keys))
}

#[test]
fn reads_dump_tables() {
    let Some(src) = common::dump() else { return };
    type Case<'a> = (
        &'a str,
        std::ops::RangeInclusive<usize>,
        &'a [&'a str],
        &'a [&'a str],
    );
    let cases: [Case; 5] = [
        (
            "Item",
            1300..=1500,
            &["IID_"],
            &["名前", "種類", "耐久", "用途"],
        ),
        ("Person", 2800..=3100, &["PID_", "DN_"], &["名前"]),
        ("Job", 120..=160, &["JID_"], &["名前"]),
        ("Skill", 2800..=2950, &["SID_"], &["名前"]),
        ("Reliance", 60..=90, &["RID_"], &[]),
    ];
    for (stem, range, prefixes, fields) in cases {
        let Some((_, t, keys)) = dump_table(&src, stem) else {
            println!("skip: {stem}.bin missing");
            continue;
        };
        println!(
            "{stem}: {} rows, {} keys with patches",
            t.rows.len(),
            keys.len()
        );
        assert!(range.contains(&keys.len()), "{stem}: {} keys", keys.len());
        for f in fields {
            assert!(t.field_index(f).is_some(), "{stem}: field {f}");
        }
        assert!(keys.iter().all(|k| !k.is_empty()));
        let good = keys
            .iter()
            .filter(|k| prefixes.iter().any(|p| k.starts_with(p)))
            .count();
        assert!(
            good * 100 >= keys.len() * 95,
            "{stem}: {good} of {} prefixed",
            keys.len()
        );
    }
}

#[test]
fn dump_truncation_never_panics() {
    let Some(src) = common::dump() else { return };
    let Ok(bytes) = std::fs::read(src.romfs.join("GameData").join("Item.bin")) else {
        return;
    };
    for n in [64, 1000, bytes.len() / 2, bytes.len() - 1] {
        let cut = &bytes[..n];
        if let Ok(t) = Table::read(cut) {
            for r in &t.rows {
                let _ = t.str_field(cut, r, "名前");
                let _ = t.int_field(cut, r, "耐久");
            }
        }
    }
}
