mod common;
use std::path::Path;

use common::fixture_slots;
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::error::SaveError;
use fefw_save::player::{self, Wallet};
use fefw_save::session::{Check, Session, SlotKind};
use fefw_save::tree::Tree;
use fefw_save::units::{self, UnitEdit};
use fefw_save::{convoy, flags};
use tempfile::TempDir;

/// A temp folder holding copies of every fixture slot; `None` when there are no fixtures.
fn copy_fixtures() -> Option<TempDir> {
    let slots = fixture_slots();
    if slots.is_empty() {
        return None;
    }
    let dir = TempDir::new().unwrap();
    for (name, raw) in slots {
        std::fs::write(dir.path().join(name), raw).unwrap();
    }
    Some(dir)
}

fn index(s: &Session, name: &str) -> usize {
    s.slots().iter().position(|x| x.name == name).unwrap()
}

fn gold(s: &Session, slot: usize) -> u32 {
    player::wallet(&s.slots()[slot].payload).unwrap().gold
}

fn disk_gold(dir: &Path, name: &str) -> u32 {
    let raw = std::fs::read(dir.join(name)).unwrap();
    let p = Payload::parse(SlotFile::read(&raw).unwrap().payload).unwrap();
    player::wallet(&p).unwrap().gold
}

fn set_gold(s: &mut Session, slot: usize, g: u32) {
    let w = player::wallet(&s.slots()[slot].payload).unwrap();
    s.edit_wallet(slot, Wallet { gold: g, ..w }).unwrap();
}

#[test]
fn open_lists_slots() {
    let Some(dir) = copy_fixtures() else { return };
    std::fs::write(dir.path().join("Auto.bak"), b"x").unwrap();
    std::fs::write(dir.path().join("Global"), b"x").unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let s = Session::open(dir.path()).unwrap();
    assert_eq!(s.slots().len(), 15, "{:?}", s.errors);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    let kind = |n: &str| s.slots()[index(&s, n)].kind.clone();
    assert_eq!(
        kind("Chapter_Kai_1_9"),
        SlotKind::Chapter {
            lord: "Kai".into(),
            part: 1,
            chapter: 9
        }
    );
    assert_eq!(kind("Auto"), SlotKind::Auto);
    assert_eq!(kind("Route_Ism"), SlotKind::Route { lord: "Ism".into() });
    assert_eq!(kind("Manual2"), SlotKind::Manual(2));
    assert!(s.slots().iter().all(|x| !x.dirty));
}

#[test]
fn slot_kind_parsing() {
    assert_eq!(
        SlotKind::parse("Part_Kai_2"),
        SlotKind::Part {
            lord: "Kai".into(),
            part: 2
        }
    );
    assert_eq!(SlotKind::parse("Chapter_Kai_x_1"), SlotKind::Other);
    assert_eq!(SlotKind::parse("Something"), SlotKind::Other);
}

#[test]
fn edit_undo_redo() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let orig = s.slots()[a].payload.bytes.clone();
    let g = gold(&s, a);
    set_gold(&mut s, a, g + 1234);
    assert!(s.slots()[a].dirty);
    assert_eq!(gold(&s, a), g + 1234);

    assert!(s.undo().is_some());
    assert_eq!(s.slots()[a].payload.bytes, orig);
    assert!(!s.slots()[a].dirty);
    assert!(s.undo().is_none());

    assert!(s.redo().is_some());
    assert_eq!(gold(&s, a), g + 1234);
    assert!(s.slots()[a].dirty);
    assert!(s.redo().is_none());
}

#[test]
fn bad_edit_is_refused() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let orig = s.slots()[a].payload.bytes.clone();
    let r = s.edit(a, "cut", |p| {
        Ok((p.bytes[..p.bytes.len() / 2].to_vec(), vec![]))
    });
    assert!(r.is_err());
    assert_eq!(s.slots()[a].payload.bytes, orig);
    assert_eq!(s.undo_len(), 0);
    assert!(!s.slots()[a].dirty);
}

#[test]
fn expect_mismatch_is_refused() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let orig = s.slots()[a].payload.bytes.clone();
    let g = gold(&s, a);
    let r = s.edit(a, "gold", |p| {
        let mut q = p.clone();
        let w = player::wallet(p).unwrap();
        player::set_wallet(&mut q, Wallet { gold: g + 5, ..w })?;
        let check = Check::Value {
            what: "gold",
            read: Box::new(|p| player::wallet(p).map(|w| i64::from(w.gold))),
            want: i64::from(g) + 6,
        };
        Ok((q.bytes, vec![check]))
    });
    assert!(matches!(r, Err(SaveError::Rejected(_))), "{r:?}");
    assert_eq!(s.slots()[a].payload.bytes, orig);
    assert_eq!(s.undo_len(), 0);
}

#[test]
fn edit_unit_range_checks() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let u = units::list(&s.slots()[a].payload).unwrap()[0].clone();
    let base = (u32::from(u.level) - 1) * 100;
    for edit in [
        UnitEdit::Level(0),
        UnitEdit::Level(100),
        UnitEdit::Exp(base + 100),
        UnitEdit::Stat(1, -1),
        UnitEdit::Stat(1, 256),
        UnitEdit::Stat(9, 1),
    ] {
        let r = s.edit_unit(a, u.start, edit.clone());
        assert!(matches!(r, Err(SaveError::Rejected(_))), "{edit:?}: {r:?}");
    }
    if base > 0 {
        let r = s.edit_unit(a, u.start, UnitEdit::Exp(base - 1));
        assert!(matches!(r, Err(SaveError::Rejected(_))), "{r:?}");
    }
    assert_eq!(s.undo_len(), 0);

    s.edit_unit(a, u.start, UnitEdit::Level(99)).unwrap();
    s.edit_unit(a, u.start, UnitEdit::Exp(98 * 100 + 99))
        .unwrap();
    s.edit_unit(a, u.start, UnitEdit::Stat(1, 255)).unwrap();
    let v = units::list(&s.slots()[a].payload).unwrap()[0].clone();
    assert_eq!((v.level, v.exp, v.stats[1]), (99, 9899, 255));
    assert_eq!(s.undo_len(), 3);
}

#[test]
fn helpers_round_trip() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let p = s.slots()[a].payload.clone();

    let fm = flags::maps(&p);
    let (map, hash) = fm
        .iter()
        .find_map(|m| m.flags.iter().find(|f| !f.wide).map(|f| (m.index, f.hash)))
        .unwrap();
    s.edit_flag(a, map, hash, 300).unwrap();
    let after = flags::maps(&s.slots()[a].payload);
    let f = after[map].flags.iter().find(|f| f.hash == hash).unwrap();
    assert_eq!((f.wide, f.value), (true, 300));

    let mut c = convoy::read(&s.slots()[a].payload).unwrap().unwrap();
    let k = c.slots.iter().position(|x| x.item.is_some()).unwrap();
    c.slots[k].qty = c.slots[k].qty.wrapping_add(1).max(1);
    let want = c.slots[k].qty;
    s.edit_convoy(a, &c).unwrap();
    let c2 = convoy::read(&s.slots()[a].payload).unwrap().unwrap();
    assert_eq!(c2.slots[k].qty, want);
    assert_eq!(s.undo_len(), 2);
}

#[test]
fn save_writes_and_backs_up() {
    let Some(dir) = copy_fixtures() else { return };
    let original = std::fs::read(dir.path().join("Auto")).unwrap();
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let g = gold(&s, a);

    set_gold(&mut s, a, g + 10);
    let rep = s.save(false).unwrap();
    assert_eq!(
        rep.saved,
        vec![("Auto".to_string(), Some("Auto.bak".to_string()))]
    );
    assert_eq!(
        std::fs::read(dir.path().join("Auto.bak")).unwrap(),
        original
    );
    assert!(!s.slots()[a].dirty);
    assert_eq!(disk_gold(dir.path(), "Auto"), g + 10);

    set_gold(&mut s, a, g + 20);
    let rep = s.save(false).unwrap();
    assert_eq!(rep.saved[0].1.as_deref(), Some("Auto.bak1"));

    let s2 = Session::open(dir.path()).unwrap();
    assert_eq!(gold(&s2, index(&s2, "Auto")), g + 20);
    // nothing else was written
    assert_eq!(s.save(false).unwrap().saved, vec![]);
}

#[test]
fn backup_rotation() {
    let Some(dir) = copy_fixtures() else { return };
    let d = dir.path();
    std::fs::write(d.join("Auto.bak"), b"first").unwrap();
    for n in 1..=9 {
        std::fs::write(d.join(format!("Auto.bak{n}")), format!("{n}")).unwrap();
    }
    let mut s = Session::open(d).unwrap();
    let a = index(&s, "Auto");
    let g = gold(&s, a);
    set_gold(&mut s, a, g + 1);
    let rep = s.save(false).unwrap();
    assert_eq!(rep.saved[0].1.as_deref(), Some("Auto.bak10"));
    assert!(d.join("Auto.bak10").exists());
    assert!(!d.join("Auto.bak1").exists());
    assert!((2..=9).all(|n| d.join(format!("Auto.bak{n}")).exists()));
    assert_eq!(std::fs::read(d.join("Auto.bak")).unwrap(), b"first");
}

#[test]
fn refuses_newer_disk_file() {
    let Some(dir) = copy_fixtures() else { return };
    let d = dir.path();
    let mut s = Session::open(d).unwrap();
    let a = index(&s, "Auto");
    let g = gold(&s, a);
    set_gold(&mut s, a, g + 7);

    // the game writes the slot after we loaded it
    let newer = std::fs::read(d.join("Chapter_Kai_1_9")).unwrap();
    std::fs::write(d.join("Auto"), &newer).unwrap();
    assert_eq!(s.changed_on_disk(), vec![a]);

    let r = s.save(false);
    assert!(
        matches!(&r, Err(SaveError::Rejected(m)) if m.contains("Auto")),
        "{r:?}"
    );
    assert_eq!(std::fs::read(d.join("Auto")).unwrap(), newer);
    assert!(s.slots()[a].dirty);

    s.save(true).unwrap();
    assert_eq!(disk_gold(d, "Auto"), g + 7);
    assert_eq!(std::fs::read(d.join("Auto.bak")).unwrap(), newer);
    assert!(s.changed_on_disk().is_empty());
}

#[test]
fn reload_unedited_slots() {
    let Some(dir) = copy_fixtures() else { return };
    let d = dir.path();
    let mut s = Session::open(d).unwrap();
    let a = index(&s, "Auto");
    let m = index(&s, "Manual2");
    let g = gold(&s, a);
    set_gold(&mut s, a, g + 1);
    let newer = std::fs::read(d.join("Chapter_Kai_1_9")).unwrap();
    std::fs::write(d.join("Auto"), &newer).unwrap();
    std::fs::write(d.join("Manual2"), &newer).unwrap();
    let mut changed = s.changed_on_disk();
    changed.sort_unstable();
    let mut want = vec![a, m];
    want.sort_unstable();
    assert_eq!(changed, want);
    // the edited slot keeps its edit; the other one is reloaded
    assert_eq!(s.reload_unedited().unwrap(), vec![m]);
    assert_eq!(
        s.slots()[m].file.payload,
        SlotFile::read(&newer).unwrap().payload
    );
    assert!(s.slots()[a].dirty);
    assert_eq!(s.changed_on_disk(), vec![a]);
}

#[test]
fn reload_slot_keeps_other_slots_and_history() {
    let Some(dir) = copy_fixtures() else { return };
    let d = dir.path();
    let mut s = Session::open(d).unwrap();
    let a = index(&s, "Auto");
    let m = index(&s, "Manual2");
    let (ga, gm) = (gold(&s, a), gold(&s, m));
    set_gold(&mut s, a, ga + 1);
    set_gold(&mut s, m, gm + 2);
    let newer = std::fs::read(d.join("Chapter_Kai_1_9")).unwrap();
    std::fs::write(d.join("Auto"), &newer).unwrap();
    s.reload_slot(a).unwrap();
    assert!(!s.slots()[a].dirty);
    assert_eq!(
        s.slots()[a].file.payload,
        SlotFile::read(&newer).unwrap().payload
    );
    assert!(s.slots()[m].dirty);
    assert_eq!(gold(&s, m), gm + 2);
    assert_eq!(s.undo_len(), 1);
    assert!(s.changed_on_disk().is_empty());
    s.undo();
    assert_eq!(gold(&s, m), gm);
}

#[test]
fn no_tmp_left_behind() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let g = gold(&s, a);
    set_gold(&mut s, a, g + 3);
    s.save(false).unwrap();
    let tmps: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(tmps.is_empty());
}

#[test]
fn damaged_slots_are_listed_not_fatal() {
    let Some(dir) = copy_fixtures() else { return };
    let d = dir.path();
    let auto = std::fs::read(d.join("Auto")).unwrap();
    std::fs::write(d.join("Manual8"), &auto[..auto.len() / 2]).unwrap();
    let mut flipped = auto.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 0x10;
    std::fs::write(d.join("Manual9"), &flipped).unwrap();
    std::fs::write(d.join("Manual7"), b"").unwrap();
    let s = Session::open(d).unwrap();
    assert_eq!(s.slots().len(), 15);
    let mut bad: Vec<&str> = s.errors.iter().map(|(n, _)| n.as_str()).collect();
    bad.sort_unstable();
    assert_eq!(bad, ["Manual7", "Manual8", "Manual9"]);
}

/// A damaged payload that still decompresses (bit flips, cut-offs) gives errors or
/// odd values from every reader, never a panic.
#[test]
fn damaged_payload_never_panics() {
    let slots = fixture_slots();
    let Some((_, raw)) = slots.iter().find(|(n, _)| n == "Auto") else {
        return;
    };
    let good = SlotFile::read(raw).unwrap().payload;
    let run = |bytes: Vec<u8>| {
        let Ok(p) = Payload::parse(bytes) else { return };
        let _ = Tree::read(&p.bytes);
        let _ = units::list(&p);
        let _ = convoy::read(&p);
        let _ = flags::maps(&p);
        let _ = player::wallet(&p);
        let _ = player::settings_offsets(&p);
    };
    let step = (good.len() / 64).max(1);
    for at in (0..good.len()).step_by(step) {
        let mut b = good.clone();
        b[at] ^= 0x80;
        run(b);
        run(good[..at].to_vec());
    }
}

fn support_fixture() -> Option<(TempDir, std::collections::HashSet<u32>, String)> {
    let dir = copy_fixtures()?;
    for (name, _) in fixture_slots() {
        let o = common::oracle(&name);
        if o["support_table"].is_null() {
            continue;
        }
        let known = o["support_known_hashes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as u32)
            .collect();
        return Some((dir, known, name));
    }
    None
}

#[test]
fn support_edit_lands_on_the_right_row() {
    let Some((dir, known, name)) = support_fixture() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, &name);
    let rows = fefw_save::supports::find_table(&s.slots()[a].payload, &known).unwrap();
    let r = rows[0].clone();
    let pts = if r.points == 400 { 401 } else { 400 };
    s.edit_support(a, r.offset, r.pair, &known, pts).unwrap();
    let after = fefw_save::supports::find_table(&s.slots()[a].payload, &known).unwrap();
    assert_eq!(after[0].points, pts);
    assert_eq!(after[1..], rows[1..]);
    // wrong offset for the pair is refused
    assert!(s.edit_support(a, r.offset + 12, r.pair, &known, 0).is_err());
    assert!(s.edit_support(a, r.offset, 0xDEAD_BEEF, &known, 0).is_err());
}

#[test]
fn support_edit_with_stale_offset_is_refused() {
    let Some((dir, known, name)) = support_fixture() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, &name);
    let rows = fefw_save::supports::find_table(&s.slots()[a].payload, &known).unwrap();
    let r = rows[0].clone();
    // grow a flag map: everything after it moves
    let fm = flags::maps(&s.slots()[a].payload);
    let (map, hash) = fm
        .iter()
        .find_map(|m| m.flags.iter().find(|f| !f.wide).map(|f| (m.index, f.hash)))
        .unwrap();
    s.edit_flag(a, map, hash, 300).unwrap();
    let moved = fefw_save::supports::find_table(&s.slots()[a].payload, &known).unwrap();
    let before = s.slots()[a].payload.bytes.clone();
    if moved[0].offset == r.offset {
        eprintln!("STALE-NOT-MOVED"); return;
    }
    assert!(s.edit_support(a, r.offset, r.pair, &known, 100).is_err());
    assert_eq!(s.slots()[a].payload.bytes, before);
    s.edit_support(a, moved[0].offset, r.pair, &known, 100).unwrap();
}

#[test]
fn text_check_mismatch_is_refused() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let orig = s.slots()[a].payload.bytes.clone();
    let g = gold(&s, a);
    let r = s.edit(a, "gold", |p| {
        let mut q = p.clone();
        let w = player::wallet(p).unwrap();
        player::set_wallet(&mut q, Wallet { gold: g + 5, ..w })?;
        let check = Check::Text {
            what: "wallet",
            read: Box::new(|p| player::wallet(p).map(|w| format!("{w:?}"))),
            want: "something else".to_string(),
        };
        Ok((q.bytes, vec![check]))
    });
    assert!(matches!(r, Err(SaveError::Rejected(_))), "{r:?}");
    assert_eq!(s.slots()[a].payload.bytes, orig);
}

#[test]
fn list_edits_are_compared_in_full() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let a = index(&s, "Auto");
    let u = units::list(&s.slots()[a].payload).unwrap()[0].clone();
    let mut items = u.items.clone();
    items.reverse();
    s.edit_unit(a, u.start, UnitEdit::Items(items.clone())).unwrap();
    let v = units::list(&s.slots()[a].payload).unwrap();
    let v = v.iter().find(|x| x.start == u.start).unwrap();
    assert_eq!(v.items, items);
}

#[test]
fn partial_save_reports_written_slots() {
    let Some(dir) = copy_fixtures() else { return };
    let mut s = Session::open(dir.path()).unwrap();
    let (a, b) = (index(&s, "Auto"), index(&s, "Manual1"));
    assert!(a < b);
    set_gold(&mut s, a, 111);
    set_gold(&mut s, b, 222);
    // a directory where the second slot's temp file goes makes that write fail
    std::fs::create_dir(dir.path().join("Manual1.tmp")).unwrap();
    let r = s.save(false);
    match r {
        Err(SaveError::Partial { written, .. }) => assert_eq!(written, vec!["Auto".to_string()]),
        other => panic!("{other:?}"),
    }
    assert!(!s.slots()[a].dirty);
    assert!(s.slots()[b].dirty);
    assert_eq!(disk_gold(dir.path(), "Auto"), 111);
    assert!(!s.changed_on_disk().contains(&a));
}
