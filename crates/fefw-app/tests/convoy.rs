mod common;
use common::*;
use fefw_app::model::convoy::*;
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

/// Three gear items (rows 0-2) and ten stacking materials (rows 10-19).
fn synth() -> Names {
    let mut t = NameTables::default();
    for (i, id) in GEAR.iter().enumerate() {
        t.items.insert(*id, entry(&format!("G{i}")));
        t.item_info.insert(*id, info(1, 1, true, i as u32));
    }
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
    assert!(all_materials(&c, &n, 5).is_err());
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
    // all_materials counts it as blocked, and does not report it as set
    let (d, r) = all_materials(&c, &n, 5).unwrap();
    assert_eq!(r.blocked, 1);
    assert_eq!(r.set, 6);
    assert_eq!(r.added, 3);
    assert_eq!(d.slots[10 + 1 + OFFSET + 50].qty, 3);
}

#[test]
fn all_materials_synthetic() {
    let n = synth();
    assert_eq!(materials(&n).len(), 10);
    let c = with_stacks();
    let (d, r) = all_materials(&c, &n, 5).unwrap();
    assert_eq!((r.set, r.added, r.blocked), (7, 3, 0));
    for (i, id) in STACKS.iter().enumerate() {
        let k = 10 + i + OFFSET;
        assert_eq!(d.slots[k].qty, 5);
        assert_eq!(d.slots[k].item.as_ref().unwrap().id, *id);
    }
    assert!(all_materials(&c, &n, 0).is_err());
    assert!(all_materials(&c, &n, 1000).is_err());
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
        let (d, r) = all_materials(c, &n, 5)?;
        println!("set {} added {} blocked {}", r.set, r.added, r.blocked);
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
