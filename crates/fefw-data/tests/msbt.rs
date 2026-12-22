mod common;
use common::{tiny_msbt, tiny_msbt_utf16};
use fefw_data::DataError;
use fefw_data::msbt;

/// Tag with a 4-byte parameter, then a closer, around the word.
const TAGGED: &str = "\u{e}\u{1}\0\u{2}\0\u{4}\0abcdWord\u{f}\u{1}\0\u{2}\0 end";
const TAGGED16: &str = "\u{e}\u{1}\u{2}\u{4}abWord\u{f}\u{1}\u{2} end";

#[test]
fn tiny_msbt_round_trip() {
    let bytes = tiny_msbt(&[("LBL_A", "Plain"), ("LBL_B", TAGGED), ("LBL_C", "x")]);
    let m = msbt::read(&bytes).unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(m["LBL_A"], "Plain");
    assert_eq!(m["LBL_B"], "Word end");
    assert_eq!(m["LBL_C"], "x");
}

#[test]
fn utf16_round_trip() {
    let bytes = tiny_msbt_utf16(&[("LBL_A", "Plain 日本"), ("LBL_B", TAGGED16)]);
    let m = msbt::read(&bytes).unwrap();
    assert_eq!(m["LBL_A"], "Plain 日本");
    assert_eq!(m["LBL_B"], "Word end");
}

#[test]
fn text_is_cut_at_first_nul() {
    let bytes = tiny_msbt(&[("L", "one\0two")]);
    assert_eq!(msbt::read(&bytes).unwrap()["L"], "one");
    assert_eq!(msbt::strip_tags(&[0x61, 0, 0x62]), "a");
}

#[test]
fn truncation_never_panics() {
    let bytes = tiny_msbt(&[("LBL_A", "Plain"), ("LBL_B", TAGGED), ("LBL_C", "x")]);
    let full = msbt::read(&bytes).unwrap().len();
    for n in 0..=bytes.len() {
        if let Ok(m) = msbt::read(&bytes[..n]) {
            assert!(m.len() <= full);
        }
    }
    let bytes = tiny_msbt_utf16(&[("LBL_A", "Plain"), ("LBL_B", TAGGED16)]);
    for n in 0..=bytes.len() {
        let _ = msbt::read(&bytes[..n]);
    }
}

fn find(bytes: &[u8], needle: &[u8]) -> usize {
    bytes
        .windows(needle.len())
        .position(|w| w == needle)
        .unwrap()
}

#[test]
fn bad_offsets() {
    let good = tiny_msbt(&[("LBL_A", "A"), ("LBL_B", "B"), ("LBL_C", "C")]);
    let lbl = find(&good, b"LBL1") + 16;
    let txt = find(&good, b"TXT2") + 16;

    // a bucket offset past the body
    let mut b = good.clone();
    b[lbl + 8..lbl + 12].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
    let m = msbt::read(&b).unwrap();
    assert!(m.len() < 3);

    // a text offset past the body: the texts on both sides of it are dropped
    let mut b = good.clone();
    b[txt + 8..txt + 12].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
    let m = msbt::read(&b).unwrap();
    assert!(!m.contains_key("LBL_A") && !m.contains_key("LBL_B"));
    assert!(m.contains_key("LBL_C"));

    // a label index past the count
    let mut b = good.clone();
    let name = find(&b, b"LBL_C") + 5;
    b[name..name + 4].copy_from_slice(&99u32.to_le_bytes());
    let m = msbt::read(&b).unwrap();
    assert!(!m.contains_key("LBL_C"));
    assert_eq!(m.len(), 2);

    // huge counts
    let mut b = good.clone();
    b[lbl..lbl + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    b[txt..txt + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    let _ = msbt::read(&b);
}

#[test]
fn not_msbt() {
    assert!(matches!(
        msbt::read(b"hello"),
        Err(DataError::Malformed { .. })
    ));
    assert!(matches!(msbt::read(b""), Err(DataError::Malformed { .. })));
}

#[test]
fn read_file_handles_zst_and_plain() {
    let d = tempfile::tempdir().unwrap();
    let bytes = tiny_msbt(&[("L", "text")]);
    let plain = d.path().join("A.msbt");
    std::fs::write(&plain, &bytes).unwrap();
    let z = d.path().join("B.msbt.zst");
    std::fs::write(&z, zstd::encode_all(bytes.as_slice(), 3).unwrap()).unwrap();
    assert_eq!(msbt::read_file(&plain).unwrap()["L"], "text");
    assert_eq!(msbt::read_file(&z).unwrap()["L"], "text");
    assert!(msbt::read_file(&d.path().join("missing.zst")).is_err());
}

#[test]
fn english_dir_prefers_eu() {
    let d = tempfile::tempdir().unwrap();
    assert!(msbt::english_dir(d.path()).is_none());
    std::fs::create_dir(d.path().join("USen")).unwrap();
    assert_eq!(msbt::english_dir(d.path()), Some(d.path().join("USen")));
    std::fs::create_dir(d.path().join("EUen")).unwrap();
    assert_eq!(msbt::english_dir(d.path()), Some(d.path().join("EUen")));
}

#[test]
fn reads_dump_messages() {
    let Some(src) = common::dump() else { return };
    let msg = src.romfs.join("Msg");
    let Some(dir) = msbt::english_dir(&msg) else {
        println!("skip: no English Msg folder");
        return;
    };
    for (stem, lo, hi) in [
        ("Item", 1900, 2200),
        ("Job", 200, 270),
        ("Skill", 2000, 2400),
        ("Person", 500, 700),
    ] {
        let m = msbt::read_file(&dir.join(format!("{stem}.msbt.zst"))).unwrap();
        println!("{stem}: {} labels", m.len());
        assert!((lo..=hi).contains(&m.len()), "{stem}: {}", m.len());
        let non_empty = m.values().filter(|t| !t.is_empty()).count();
        assert!(
            non_empty * 100 >= m.len() * 70,
            "{stem}: {non_empty} non-empty"
        );
    }
}

#[test]
fn overlapping_buckets_are_capped() {
    let good = tiny_msbt(&[("LBL_A", "A")]);
    let txt = find(&good, b"TXT2");
    let txt_body = good[txt + 16..txt + 16 + 12].to_vec();
    // 200 buckets that all start at the same run of 2000 empty labels and claim u32::MAX each
    let buckets = 200usize;
    let first = 4 + buckets * 8;
    let mut lbl = (buckets as u32).to_le_bytes().to_vec();
    for _ in 0..buckets {
        lbl.extend(u32::MAX.to_le_bytes());
        lbl.extend((first as u32).to_le_bytes());
    }
    lbl.extend(vec![0u8; 2000]);
    let mut b = good[..0x20].to_vec();
    b.extend(common::msbt_section(b"LBL1", &lbl));
    b.extend(common::msbt_section(b"TXT2", &txt_body));
    assert!(msbt::read(&b).is_err());
    // the honest file still reads
    assert_eq!(msbt::read(&good).unwrap().len(), 1);
}
