mod common;
use common::*;
use fefw_app::model::convoy::*;
use fefw_app::model::search::Query;
use std::collections::HashSet;
use fefw_app::model::state::{AppState, Loaded};
use fefw_data::tables::{Entry, NameTables};
use fefw_data::{Category, ItemInfo, Names, Origin};
use fefw_save::convoy::{self as engine, Convoy, Slot};
use fefw_save::units::Item;

const GEAR: [u32; 3] = [100, 101, 102];
const STACKS: [u32; 10] = [200, 201, 202, 203, 204, 205, 206, 207, 208, 209];
const OFFSET: usize = 200;

fn entry(key: &str) -> Entry {
    Entry {
        key: key.into(),
        name: Some(key.into()),
        inferred: false,
    }
}

fn info(kind: u8, usage: u8, own_slot: bool, row: u32) -> ItemInfo {
    ItemInfo {
        kind,
        uses: if own_slot { 30 } else { 0 },
        usage,
        forge: 0,
        own_slot,
        own_slot_inferred: true,
        row,
    }
}

/// Three gear items (rows 0-2), two kind-4 per-copy items, one kind-9 stack and ten stacking materials (rows 10-19).
fn synth() -> Names {
    let mut t = NameTables::default();
    for (i, id) in GEAR.iter().enumerate() {
        t.items.insert(*id, entry(&format!("G{i}")));
        t.item_info.insert(*id, info(1, 1, true, i as u32));
    }
    for (i, id) in [110u32, 111].iter().enumerate() {
        t.items.insert(*id, entry(&format!("K{i}")));
        t.item_info.insert(*id, info(4, 1, true, 3 + i as u32));
    }
    t.items.insert(300, entry("X0"));
    t.item_info.insert(300, info(9, 1, false, 30));
    for (i, id) in STACKS.iter().enumerate() {
        t.items.insert(*id, entry(&format!("S{i}")));
        t.item_info.insert(*id, info(14, 13, false, 10 + i as u32));
    }
    Names {
        tables: Some(t),
        origin: Origin::Built,
    }
}

fn blank(n: usize) -> Convoy {
    Convoy {
        at: 0,
        slots: vec![Slot { qty: 0, item: None }; n],
    }
}

fn put(c: &mut Convoy, k: usize, id: u32, qty: u16) {
    c.slots[k] = Slot {
        qty,
        item: Some(Item {
            id,
            extra: None,
            magic: false,
        }),
    };
}

/// Stacks 200..=203 and 207..=209 sit at row + OFFSET; 204-206 are absent.
fn with_stacks() -> Convoy {
    let mut c = blank(300);
    for (i, id) in STACKS.iter().enumerate() {
        if !(4..=6).contains(&i) {
            put(&mut c, 10 + i + OFFSET, *id, 3);
        }
    }
    c
}

fn count(c: &Convoy) -> usize {
    c.slots.iter().filter(|s| s.qty > 0).count()
}

#[test]
fn add_stacking_goes_to_existing_slot() {
    let n = synth();
    let c = with_stacks();
    let d = add(&c, &n, 200, 4).unwrap();
    assert_eq!(d.slots[10 + OFFSET].qty, 7);
    assert_eq!(count(&d), count(&c));
}

#[test]
fn add_stacking_to_home_slot() {
    let n = synth();
    let c = with_stacks();
    let d = add(&c, &n, 205, 2).unwrap();
    let k = 10 + 5 + OFFSET;
    assert_eq!(d.slots[k].qty, 2);
    assert_eq!(d.slots[k].item.as_ref().unwrap().id, 205);
    assert_eq!(count(&d), count(&c) + 1);
}

#[test]
fn stacking_home_unknown_without_neighbours() {
    let n = synth();
    let mut c = blank(60);
    put(&mut c, 15, 200, 1);
    assert!(add(&c, &n, 205, 1).is_err()); // one neighbour is not enough
    // neighbours that disagree
    let mut c = with_stacks();
    c.slots[10 + 8 + OFFSET] = Slot { qty: 0, item: None };
    put(&mut c, 10 + 8 + OFFSET + 3, 208, 1);
    assert!(add(&c, &n, 205, 1).is_err());
}

#[test]
fn occupied_home_slot_is_refused() {
    let n = synth();
    let mut c = with_stacks();
    put(&mut c, 10 + 5 + OFFSET, 100, 1); // a gear item sits in 205's slot
    assert!(add(&c, &n, 205, 1).is_err());
}

#[test]
fn add_per_copy_one_slot_each() {
    let n = synth();
    let c = with_stacks();
    let d = add(&c, &n, 100, 3).unwrap();
    assert_eq!(count(&d), count(&c) + 3);
    let copies: Vec<usize> = (0..300)
        .filter(|&k| d.slots[k].item.as_ref().is_some_and(|i| i.id == 100))
        .collect();
    assert_eq!(copies.len(), 3);
    assert!(copies.iter().all(|&k| d.slots[k].qty == 1));
    assert_eq!(copies, vec![0, 1, 2]);
}

#[test]
fn full_convoy_refuses() {
    let n = synth();
    let mut c = blank(60);
    for k in 0..60 {
        put(&mut c, k, 101, 1);
    }
    let before = c.clone();
    let e = add(&c, &n, 100, 1).unwrap_err();
    assert!(e.contains("no free slot"));
    assert_eq!(c, before);
    // one free slot, two copies
    let mut c = before;
    c.slots[7] = Slot { qty: 0, item: None };
    assert!(add(&c, &n, 100, 2).is_err());
    assert_eq!(add(&c, &n, 100, 1).unwrap().slots[7].qty, 1);
}

#[test]
fn ids_only_refuses_add_allows_qty() {
    let n = Names::ids_only("test");
    let c = with_stacks();
    assert!(add(&c, &n, 200, 1).is_err());
    assert!(give_all(&c, &n, &[200], 5).is_err());
    assert!(set_group_qty(&c, &n, GroupKey::Materials, 5).is_err());
    let d = set_qty(&c, &n, 10 + OFFSET, 9).unwrap();
    assert_eq!(d.slots[10 + OFFSET].qty, 9);
    assert_eq!(remove(&c, 10 + OFFSET).unwrap().slots[10 + OFFSET].qty, 0);
}

#[test]
fn damaged_detected() {
    let n = synth();
    let mut c = with_stacks();
    assert_eq!(health(Some(&c), &n), Health::Ok);
    put(&mut c, 40, 200, 2);
    put(&mut c, 41, 200, 1);
    assert!(matches!(health(Some(&c), &n), Health::Damaged(m) if m.starts_with("This convoy list looks damaged")));
    assert_eq!(health(None, &n), Health::Missing);
}

#[test]
fn health_in_ids_only_mode_is_unknown_or_checks_ids() {
    let n = Names::ids_only("test");
    let mut c = with_stacks();
    assert!(matches!(health(Some(&c), &n), Health::Unknown(_)));
    // the same plain id stacked twice with one > 1 is damaged even without tables
    put(&mut c, 40, 200, 2);
    assert!(matches!(health(Some(&c), &n), Health::Damaged(_)));
}

#[test]
fn qty_bounds() {
    let n = synth();
    let c = with_stacks();
    let d = set_qty(&c, &n, 10 + OFFSET, 999).unwrap();
    assert_eq!(d.slots[10 + OFFSET].qty, 999);
    assert!(set_qty(&c, &n, 10 + OFFSET, 1000).is_err());
    assert!(add(&d, &n, 200, 1).is_err()); // overflow past 999
    assert!(set_qty(&c, &n, 10 + OFFSET, 65535).is_err());
    assert_eq!(set_qty(&c, &n, 10 + OFFSET, 0).unwrap().slots[10 + OFFSET].qty, 0);
    // a forged copy only holds 1
    let mut g = c.clone();
    g.slots[0] = Slot {
        qty: 1,
        item: Some(Item {
            id: 100,
            extra: Some([1; 8]),
            magic: false,
        }),
    };
    assert!(set_qty(&g, &n, 0, 2).is_err());
    assert!(set_qty(&g, &n, 0, 1).is_ok());
    assert!(set_qty(&c, &n, 0, 1).is_err()); // empty slot
}

#[test]
fn stack_in_pool_or_wrong_slot_is_not_counted() {
    let n = synth();
    // a copy of 205 in the pool (below 150): add must go to the home slot, not onto the pool copy
    let mut c = with_stacks();
    put(&mut c, 40, 205, 2);
    let d = add(&c, &n, 205, 1).unwrap();
    assert_eq!(d.slots[40].qty, 2);
    assert_eq!(d.slots[10 + 5 + OFFSET].qty, 1);
    // a stack of 200 sitting in another item's slot is refused, not extended
    let mut c = with_stacks();
    c.slots[10 + OFFSET] = Slot { qty: 0, item: None };
    put(&mut c, 10 + 1 + OFFSET + 50, 200, 3);
    assert!(add(&c, &n, 200, 1).is_err());
    // give_all counts it as blocked, and does not report it as set
    let (d, r) = give_all(&c, &n, &group_items(&n, GroupKey::Materials), 5).unwrap();
    assert_eq!(r.blocked, 1);
    assert_eq!(r.set, 6);
    assert_eq!(r.added_stacks, 3);
    assert_eq!(d.slots[10 + 1 + OFFSET + 50].qty, 3);
}

#[test]
fn give_all_materials_matches_old_counts() {
    let n = synth();
    assert_eq!(materials(&n).len(), 10);
    let c = with_stacks();
    let mats = group_items(&n, GroupKey::Materials);
    let (d, r) = give_all(&c, &n, &mats, 5).unwrap();
    assert_eq!((r.set, r.added_stacks, r.blocked), (7, 3, 0));
    for (i, id) in STACKS.iter().enumerate() {
        let k = 10 + i + OFFSET;
        assert_eq!(d.slots[k].qty, 5);
        assert_eq!(d.slots[k].item.as_ref().unwrap().id, *id);
    }
    assert!(give_all(&c, &n, &mats, 0).is_err());
    assert!(give_all(&c, &n, &mats, 1000).is_err());
}

fn state_with(names: Names) -> Option<(tempfile::TempDir, AppState)> {
    let (t, s) = fixture_session()?;
    Some((t, AppState::new(Loaded { session: s, names })))
}

fn dump_names() -> Option<Names> {
    let n = names();
    (n.count() > 0).then_some(n)
}

#[test]
fn round_trip_through_session() {
    let Some(n) = dump_names() else { return };
    let gear = n
        .all(Category::Item)
        .into_iter()
        .find(|(id, _)| n.item_info(*id).is_some_and(|i| i.own_slot && i.kind <= 5))
        .map(|(id, _)| id)
        .unwrap();
    let Some((_t, mut st)) = state_with(n.clone()) else { return };
    let slot = st.slot;
    let (h, rows0, free0) = view(&st.session, slot, &st.names);
    assert_eq!(h, Health::Ok);
    let total = engine::read(&st.session.slots()[slot].payload).unwrap().unwrap().slots.len();
    apply_convoy(&mut st, slot, |c| add(c, &n, gear, 1)).unwrap();
    let (_, rows1, free1) = view(&st.session, slot, &st.names);
    assert_eq!(rows1.len(), rows0.len() + 1);
    assert_eq!(free1 + 1, free0);
    assert!(rows1.iter().any(|r| r.id == gear && r.qty == 1));
    let now = engine::read(&st.session.slots()[slot].payload).unwrap().unwrap().slots.len();
    assert_eq!(now, total);
    st.undo();
    assert_eq!(view(&st.session, slot, &st.names).1.len(), rows0.len());
    assert!(!st.session.slots()[slot].dirty);
}

#[test]
fn materials_count_from_dump() {
    let Some(n) = dump_names() else {
        println!("skip: no dump");
        return;
    };
    let mats = materials(&n);
    println!("materials: {}", mats.len());
    assert_eq!(mats.len(), 128);
    let Some((_t, mut st)) = state_with(n.clone()) else { return };
    let slot = st.slot;
    apply_convoy(&mut st, slot, |c| {
        let (d, r) = give_all(c, &n, &mats, 5)?;
        println!("set {} added {} blocked {}", r.set, r.added_stacks, r.blocked);
        Ok(d)
    })
    .unwrap();
    let (_, rows, _) = view(&st.session, slot, &st.names);
    for id in &mats {
        let row = rows.iter().find(|r| r.id == *id);
        match row {
            Some(r) => assert_eq!(r.qty, 5),
            None => println!("material not shown (blocked)"),
        }
    }
}

#[test]
fn home_slot_leave_one_out_on_real_saves() {
    let Some(n) = dump_names() else { return };
    let Some((_t, st)) = state_with(n.clone()) else { return };
    let (mut ok, mut wrong, mut refused, mut in_pool) = (0, 0, 0, 0);
    for s in st.session.slots() {
        let Ok(Some(c)) = engine::read(&s.payload) else { continue };
        if health(Some(&c), &n) != Health::Ok {
            continue;
        }
        for k in 0..c.slots.len() {
            let Some(it) = c.slots[k].item.as_ref().filter(|_| c.slots[k].qty > 0) else {
                continue;
            };
            if !n.item_info(it.id).is_some_and(|i| !i.own_slot) {
                continue;
            }
            let mut d = c.clone();
            d.slots[k] = Slot { qty: 0, item: None };
            match home_slot(&d, &n, it.id) {
                Ok(h) if h == k => ok += 1,
                Ok(_) if k < GEAR_POOL_END => in_pool += 1, // known gap, see module notes
                Ok(_) => wrong += 1,
                Err(_) => refused += 1,
            }
        }
    }
    println!("home slot: right {ok}, wrong {wrong}, refused {refused}, kept in pool {in_pool}");
    assert!(ok > 0);
    assert_eq!(wrong, 0);
}

#[test]
fn game_written_saves_are_not_damaged() {
    let Some(n) = dump_names() else { return };
    let Some((_t, st)) = state_with(n.clone()) else { return };
    for i in 0..st.session.slots().len() {
        let (h, _, _) = view(&st.session, i, &n);
        assert!(!matches!(h, Health::Damaged(_)), "{}", st.session.slots()[i].name);
    }
}

#[test]
fn rows_carry_their_group() {
    let n = synth();
    let Some((_t, mut st)) = state_with(n.clone()) else { return };
    let slot = st.slot;
    apply_convoy(&mut st, slot, |c| {
        let mut d = c.clone();
        for s in d.slots.iter_mut() {
            *s = Slot { qty: 0, item: None };
        }
        put(&mut d, 0, 100, 1);
        put(&mut d, 1, 300, 4);
        put(&mut d, 2, 203, 2);
        Ok(d)
    })
    .unwrap();
    let (_, rows, _) = view(&st.session, slot, &n);
    let g: Vec<_> = rows.iter().map(|r| r.group).collect();
    assert_eq!(g, vec![GroupKey::Kind(1), GroupKey::Kind(9), GroupKey::Materials]);
    let (_, rows, _) = view(&st.session, slot, &Names::ids_only("test"));
    assert!(rows.iter().all(|r| r.group == GroupKey::Unknown));
}

#[test]
fn labels_generic_and_fallback() {
    assert_eq!(group_label(GroupKey::Kind(200)), "Type 200");
    assert_eq!(group_label(GroupKey::Materials), "Materials");
    assert_eq!(group_label(GroupKey::Unknown), "Unknown type");
    let mut kinds = HashSet::new();
    let mut labels = HashSet::new();
    for (k, l) in KIND_LABELS {
        assert!(l.is_ascii());
        assert!(kinds.insert(*k));
        assert!(labels.insert(*l));
    }
}

#[test]
fn group_items_in_row_order() {
    let n = synth();
    assert_eq!(group_items(&n, GroupKey::Materials), materials(&n));
    assert_eq!(group_items(&n, GroupKey::Kind(4)), vec![110, 111]);
    assert_eq!(
        all_groups(&n),
        vec![GroupKey::Kind(1), GroupKey::Kind(4), GroupKey::Kind(9), GroupKey::Materials]
    );
    assert!(all_groups(&Names::ids_only("test")).is_empty());
}

fn row(index: usize, id: u32, name: &str, group: GroupKey) -> ConvoyRow {
    ConvoyRow {
        index,
        id,
        name: fefw_data::Label {
            text: name.into(),
            key: None,
            known: true,
            inferred: false,
        },
        qty: 1,
        forge: 0,
        own_slot: Some(false),
        inferred: false,
        search_text: format!("{name} {id:08x}"),
        group,
    }
}

#[test]
fn lines_collapse_and_counts() {
    let n = synth();
    let rows = vec![
        row(0, 100, "G0", GroupKey::Kind(1)),
        row(1, 300, "X0", GroupKey::Kind(9)),
        row(2, 203, "S3", GroupKey::Materials),
        row(3, 204, "S4", GroupKey::Materials),
    ];
    let collapsed: HashSet<GroupKey> = [GroupKey::Materials].into();
    let l = lines(&all_groups(&n), &rows, &Query::default(), &collapsed);
    let headers: Vec<_> = l
        .iter()
        .filter_map(|x| match x {
            Line::Header { key, count, open, .. } => Some((*key, *count, *open)),
            Line::Row(_) => None,
        })
        .collect();
    assert_eq!(
        headers,
        vec![
            (GroupKey::Kind(1), 1, true),
            (GroupKey::Kind(4), 0, true),
            (GroupKey::Kind(9), 1, true),
            (GroupKey::Materials, 2, false),
        ]
    );
    assert_eq!(l.iter().filter(|x| matches!(x, Line::Row(_))).count(), 2);
}

#[test]
fn lines_search_opens_groups() {
    let n = synth();
    let rows = vec![
        row(0, 100, "G0", GroupKey::Kind(1)),
        row(2, 203, "S3", GroupKey::Materials),
        row(3, 204, "S4", GroupKey::Materials),
    ];
    let collapsed: HashSet<GroupKey> = [GroupKey::Materials].into();
    let l = lines(&all_groups(&n), &rows, &Query::parse("s3"), &collapsed);
    assert_eq!(l.len(), 2);
    assert!(matches!(&l[0], Line::Header { key: GroupKey::Materials, count: 1, open: true, .. }));
    assert!(matches!(&l[1], Line::Row(r) if r.id == 203));
    let l = lines(&all_groups(&n), &rows, &Query::default(), &collapsed);
    assert!(l.iter().any(|x| matches!(x, Line::Header { key: GroupKey::Materials, open: false, .. })));
    assert!(!l.iter().any(|x| matches!(x, Line::Row(r) if r.group == GroupKey::Materials)));
}

#[test]
fn lines_search_matches_hex_id() {
    let n = synth();
    let rows = vec![
        row(0, 100, "G0", GroupKey::Kind(1)),
        row(2, 203, "S3", GroupKey::Materials),
    ];
    let l = lines(&all_groups(&n), &rows, &Query::parse("0x000000cb"), &HashSet::new());
    assert_eq!(l.len(), 2);
    assert!(matches!(&l[1], Line::Row(r) if r.id == 203));
}

fn forged(id: u32) -> Slot {
    Slot {
        qty: 1,
        item: Some(Item {
            id,
            extra: Some([1; 8]),
            magic: false,
        }),
    }
}

#[test]
fn set_group_qty_skips_per_copy_and_forged() {
    let n = synth();
    let mut c = blank(300);
    put(&mut c, 20 + OFFSET, 300, 2); // kind 9 stacks (row 30; two neighbours not needed to set)
    put(&mut c, 21 + OFFSET, 300, 3);
    c.slots[40] = forged(300);
    put(&mut c, 0, 100, 1);
    put(&mut c, 1, 100, 1);
    let (d, r) = set_group_qty(&c, &n, GroupKey::Kind(9), 7).unwrap();
    assert_eq!(r, GroupSetReport { set: 2, skipped: 1 });
    assert_eq!(d.slots[20 + OFFSET].qty, 7);
    assert_eq!(d.slots[21 + OFFSET].qty, 7);
    assert_eq!(d.slots[40].qty, 1);
    let (d, r) = set_group_qty(&c, &n, GroupKey::Kind(1), 7).unwrap();
    assert_eq!(r, GroupSetReport { set: 0, skipped: 2 });
    assert_eq!(d, c);
    assert!(set_group_qty(&c, &n, GroupKey::Kind(9), 0).is_err());
    assert!(set_group_qty(&c, &n, GroupKey::Kind(9), 1000).is_err());
    assert!(set_group_qty(&c, &Names::ids_only("test"), GroupKey::Kind(9), 5).is_err());
}

#[test]
fn give_all_per_copy_tops_up() {
    let n = synth();
    let mut c = blank(300);
    put(&mut c, 3, 100, 1);
    let (d, r) = give_all(&c, &n, &GEAR, 3).unwrap();
    let have = |d: &Convoy, id: u32| {
        d.slots
            .iter()
            .filter(|s| s.qty > 0 && s.item.as_ref().is_some_and(|i| i.id == id))
            .count()
    };
    assert_eq!((have(&d, 100), have(&d, 101), have(&d, 102)), (3, 3, 3));
    assert_eq!((r.added_copies, r.copies_needed), (8, 8));
    let (d2, r2) = give_all(&d, &n, &GEAR, 3).unwrap();
    assert_eq!(d2, d);
    assert_eq!((r2.added_copies, r2.copies_needed), (0, 0));
    // never removes: asking for fewer changes nothing
    let (d3, _) = give_all(&d, &n, &GEAR, 1).unwrap();
    assert_eq!(d3, d);
}

#[test]
fn give_all_no_room_counts_per_item() {
    let n = synth();
    let mut c = blank(300);
    for k in 0..GEAR_POOL_END - 4 {
        put(&mut c, k, 102, 1);
    }
    let (d, r) = give_all(&c, &n, &[100, 101], 3).unwrap();
    let have = |id: u32| {
        d.slots
            .iter()
            .filter(|s| s.qty > 0 && s.item.as_ref().is_some_and(|i| i.id == id))
            .count()
    };
    assert_eq!((have(100), have(101)), (3, 0));
    assert_eq!((r.no_room, r.copies_needed, r.pool_free), (1, 6, 4));
    assert_eq!(r.refused(), 1);
}

#[test]
fn give_all_unknown_home_is_counted_not_fatal() {
    let n = synth();
    let mut c = blank(300);
    put(&mut c, 15 + OFFSET, 205, 1);
    let ids: Vec<u32> = STACKS.iter().copied().filter(|i| *i != 205).collect();
    let (d, r) = give_all(&c, &n, &ids, 4).unwrap();
    assert_eq!((r.no_home, r.added_stacks, r.set), (9, 0, 0));
    assert_eq!(d, c);
}

#[test]
fn preview_equals_apply() {
    let Some(n) = dump_names() else { return };
    let Some((_t, mut st)) = state_with(n.clone()) else { return };
    let slot = st.slot;
    let ids = group_items(&n, GroupKey::Materials);
    let c = engine::read(&st.session.slots()[slot].payload).unwrap().unwrap();
    let (_, dry) = give_all(&c, &n, &ids, 5).unwrap();
    let mut applied = None;
    let before = st.session.undo_len();
    apply_convoy(&mut st, slot, |c| {
        let (d, r) = give_all(c, &n, &ids, 5)?;
        applied = Some(r);
        Ok(d)
    })
    .unwrap();
    assert_eq!(applied, Some(dry));
    if dry.set + dry.added_stacks + dry.added_copies == 0 {
        assert_eq!(st.session.undo_len(), before);
    }
}
