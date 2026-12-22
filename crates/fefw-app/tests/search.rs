use fefw_app::model::search::*;
use fefw_data::tables::{Entry, NameTables};
use fefw_data::{Category, ItemInfo, Label, Names, Origin};

fn entry(key: &str, name: &str) -> Entry {
    Entry {
        key: key.into(),
        name: Some(name.into()),
        inferred: false,
    }
}

fn info(kind: u8) -> ItemInfo {
    ItemInfo {
        kind,
        uses: 30,
        usage: 0,
        forge: 0,
        own_slot: true,
        own_slot_inferred: true,
        row: 0,
    }
}

fn names() -> Names {
    let mut t = NameTables::default();
    t.items.insert(1, entry("IID_TEST_A", "Test Silver Bow"));
    t.items.insert(2, entry("IID_TEST_B", "Test Sword +3"));
    t.items.insert(3, entry("IID_TEST_C", "Test Axe"));
    t.item_info.insert(1, info(1));
    t.item_info.insert(2, info(1));
    t.item_info.insert(3, info(4));
    Names {
        tables: Some(t),
        origin: Origin::Built,
    }
}

fn label(text: &str, key: Option<&str>) -> Label {
    Label {
        text: text.into(),
        key: key.map(str::to_string),
        known: true,
        inferred: false,
    }
}

#[test]
fn every_word_must_match() {
    let l = label("Test Silver Bow", None);
    assert!(Query::parse("silver bow").matches(1, &l));
    assert!(!Query::parse("silver axe").matches(1, &l));
    assert!(Query::parse("").matches(1, &l));
    assert!(Query::parse("+3 sword").matches(2, &label("Test Sword +3", None)));
}

#[test]
fn matches_key_and_hex() {
    let l = label("Whatever", Some("IID_TEST_A"));
    assert!(Query::parse("iid_test_a").matches(0x1234ABCD, &l));
    assert!(Query::parse("1234abcd").matches(0x1234ABCD, &l));
    assert!(Query::parse("0x1234ABCD").matches(0x1234ABCD, &l));
    assert!(!Query::parse("0x1234ABCE").matches(0x1234ABCD, &l));
}

#[test]
fn unknown_label_matches_hex() {
    let l = Label::unknown(0x00C0FFEE);
    assert!(Query::parse("c0ffee").matches(0x00C0FFEE, &l));
}

#[test]
fn inferred_marker() {
    let mut l = label("Soldier", None);
    assert_eq!(shown(&l), "Soldier");
    l.inferred = true;
    assert_eq!(shown(&l), "Soldier (inferred)");
}

#[test]
fn picker_kind_filter() {
    let n = names();
    let q = Query::default();
    let mut p = Picker {
        cat: Category::Item,
        kind: Some(1),
        any_type: false,
    };
    assert_eq!(p.options(&n, &q).len(), 2);
    p.any_type = true;
    assert_eq!(p.options(&n, &q).len(), 3);
    p.any_type = false;
    assert_eq!(p.options(&n, &Query::parse("sword")).len(), 1);
    assert!(p.options(&Names::ids_only("x"), &q).is_empty());
}

#[test]
#[ignore = "timing; run in release"]
fn search_is_fast() {
    let labels: Vec<(u32, Label)> = (0..60_000u32)
        .map(|i| (i, label(&format!("Test Item Number {i}"), Some(&format!("IID_T{i}")))))
        .collect();
    let q = Query::parse("number 59");
    let t = std::time::Instant::now();
    let hits = labels.iter().filter(|(id, l)| q.matches(*id, l)).count();
    let dt = t.elapsed();
    assert!(hits > 0);
    assert!(dt.as_millis() < 30, "took {dt:?}");
}
