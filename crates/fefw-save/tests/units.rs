mod common;
use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::error::SaveError;
use fefw_save::units::{self, Item, Unit, UnitEdit};
use serde_json::Value;

fn load(raw: &[u8]) -> Payload {
    Payload::parse(SlotFile::read(raw).unwrap().payload).unwrap()
}

fn u(v: &Value) -> u64 {
    v.as_u64().unwrap()
}

fn auto() -> Option<Payload> {
    fixture_slots()
        .into_iter()
        .find(|(n, _)| n == "Auto")
        .map(|(_, raw)| load(&raw))
}

/// Everything about a unit except where it sits.
fn same_but_place(a: &Unit, b: &Unit) -> bool {
    let (mut a, mut b) = (a.clone(), b.clone());
    (a.start, a.end, b.start, b.end) = (0, 0, 0, 0);
    a == b
}

#[test]
fn units_match_oracle() {
    for (name, raw) in fixture_slots() {
        let o = oracle(&name);
        let want = o["units"].as_array().unwrap();
        if want.is_empty() {
            eprintln!("{name}: no units, skipped");
            continue;
        }
        let got = units::list(&load(&raw)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got.len(), want.len(), "{name} count");
        let withdrawn: Vec<u64> = o["withdrawn"].as_array().unwrap().iter().map(u).collect();
        let mut got_w: Vec<u64> = got
            .iter()
            .filter(|x| x.withdrawn)
            .map(|x| x.start as u64)
            .collect();
        let mut want_w = withdrawn.clone();
        got_w.sort();
        want_w.sort();
        assert_eq!(got_w, want_w, "{name} withdrawn");
        for (g, w) in got.iter().zip(want) {
            let ctx = format!("{name} @{}", g.start);
            assert_eq!(g.start as u64, u(&w["start"]), "{ctx}");
            assert_eq!(g.end as u64, u(&w["end"]), "{ctx}");
            assert_eq!(u64::from(g.flags), u(&w["flags"]), "{ctx} flags");
            assert_eq!(u64::from(g.person), u(&w["person"]), "{ctx} person");
            assert_eq!(u64::from(g.class), u(&w["klass"]), "{ctx} class");
            assert_eq!(u64::from(g.level), u(&w["level"]), "{ctx} level");
            assert_eq!(u64::from(units::exp_in_level(g)), u(&w["exp"]), "{ctx} exp");
            assert_eq!(u64::from(g.max_hp), u(&w["max_hp"]), "{ctx} max_hp");
            assert_eq!(u(&w["u16_at_66"]), 0, "{ctx}");
            let stats: Vec<i64> = w["stats"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            assert_eq!(
                g.stats.iter().map(|&s| i64::from(s)).collect::<Vec<_>>(),
                stats,
                "{ctx} stats"
            );
            let m: Vec<(u64, u64)> = w["masteries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (u(&p[0]), u(&p[1])))
                .collect();
            assert_eq!(
                g.masteries
                    .iter()
                    .map(|&(a, b)| (u64::from(a), u64::from(b)))
                    .collect::<Vec<_>>(),
                m,
                "{ctx} masteries"
            );
            let c: Vec<(u64, u64, u64)> = w["classes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (u(&p[0]), u(&p[1]), u(&p[2])))
                .collect();
            assert_eq!(
                g.classes
                    .iter()
                    .map(|&(a, b, d)| (u64::from(a), u64::from(b), u64::from(d)))
                    .collect::<Vec<_>>(),
                c,
                "{ctx} classes"
            );
            let items: Vec<(u64, String, bool)> = w["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        u(&p[0]),
                        p[1].as_str().unwrap().to_string(),
                        p[2].as_bool().unwrap(),
                    )
                })
                .collect();
            let got_items: Vec<(u64, String, bool)> = g
                .items
                .iter()
                .map(|i| {
                    let hex = i
                        .extra
                        .map(|e| e.iter().map(|b| format!("{b:02x}")).collect())
                        .unwrap_or_default();
                    (u64::from(i.id), hex, i.magic)
                })
                .collect();
            assert_eq!(got_items, items, "{ctx} items");
            let sl: Vec<Vec<u64>> = w["skill_lists"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_array().unwrap().iter().map(u).collect())
                .collect();
            let got_sl: Vec<Vec<u64>> = g
                .skill_lists
                .iter()
                .map(|l| l.iter().map(|&x| u64::from(x)).collect())
                .collect();
            assert_eq!(got_sl, sl, "{ctx} skill lists");
            assert_eq!(
                g.growth_seed.map(u64::from),
                w["growth_seed"].as_u64(),
                "{ctx} growth seed"
            );
        }
    }
}

#[test]
fn exp_conversion() {
    for (name, raw) in fixture_slots() {
        for x in units::list(&load(&raw)).unwrap() {
            let inl = units::exp_in_level(&x);
            assert!(inl < 100, "{name}");
            assert_eq!(units::raw_exp(x.level, inl), x.exp, "{name}");
        }
    }
}

#[test]
fn edit_level_and_stat() {
    let Some(p) = auto() else { return };
    let before = units::list(&p).unwrap();
    let first = before.iter().find(|x| !x.withdrawn).unwrap();
    let s1 = first.stats[1];
    let b = units::apply(&p, first.start, UnitEdit::Level(20)).unwrap();
    let p2 = Payload::parse(b).unwrap();
    let b = units::apply(&p2, first.start, UnitEdit::Stat(1, s1 + 3)).unwrap();
    let after = units::list(&Payload::parse(b).unwrap()).unwrap();
    assert_eq!(after.len(), before.len());
    assert_eq!(after[0].level, 20);
    assert_eq!(after[0].stats[1], s1 + 3);
    let mut expect = first.clone();
    expect.level = 20;
    expect.stats[1] = s1 + 3;
    assert_eq!(after[0], expect);
    assert_eq!(&after[1..], &before[1..]);
}

#[test]
fn edit_hp_stat_moves_max_hp() {
    let Some(p) = auto() else { return };
    let first = units::list(&p).unwrap().remove(0);
    let b = units::apply(&p, first.start, UnitEdit::Stat(0, first.stats[0] + 5)).unwrap();
    let after = units::list(&Payload::parse(b).unwrap()).unwrap().remove(0);
    assert_eq!(after.max_hp, first.max_hp + 5);
    assert_eq!(after.stats[0], first.stats[0] + 5);
}

#[test]
fn edit_class_exp_and_classes() {
    let Some(p) = auto() else { return };
    let before = units::list(&p).unwrap();
    let first = &before[0];
    let b = units::apply(&p, first.start, UnitEdit::Class(first.class ^ 1)).unwrap();
    let p2 = Payload::parse(b).unwrap();
    let b = units::apply(
        &p2,
        first.start,
        UnitEdit::Exp(units::raw_exp(first.level, 42)),
    )
    .unwrap();
    let mut cl = first.classes.clone();
    cl.push((0xDEADBEEF, 3, 4));
    let p3 = Payload::parse(b).unwrap();
    let b = units::apply(&p3, first.start, UnitEdit::Classes(cl.clone())).unwrap();
    let after = units::list(&Payload::parse(b).unwrap()).unwrap();
    assert_eq!(after[0].class, first.class ^ 1);
    assert_eq!(units::exp_in_level(&after[0]), 42);
    assert_eq!(after[0].classes, cl);
    for (a, b) in after[1..].iter().zip(&before[1..]) {
        assert!(same_but_place(a, b));
    }
    assert_eq!(after.len(), before.len());
}

#[test]
fn edit_items_grows_record() {
    let Some(p) = auto() else { return };
    let before = units::list(&p).unwrap();
    let ui = before.iter().rposition(|x| !x.withdrawn).unwrap();
    let last = &before[ui];
    let donor = before[0].items[0].clone();
    let mut items = last.items.clone();
    items.push(Item {
        id: donor.id,
        extra: None,
        magic: false,
    });
    let b = units::apply(&p, last.start, UnitEdit::Items(items.clone())).unwrap();
    assert!(b.len() > p.bytes.len());
    let q = Payload::parse(b).unwrap();
    assert_eq!(q.blocks.len(), p.blocks.len());
    let after = units::list(&q).unwrap();
    assert_eq!(after.len(), before.len());
    // look the edited unit up by its start, not by position in the list
    let edited = after.iter().find(|x| x.start == last.start).unwrap();
    assert_eq!(edited.items.len(), last.items.len() + 1);
    assert_eq!(edited.items.last().unwrap().id, donor.id);
    for (a, b) in after[..ui].iter().zip(&before[..ui]) {
        assert_eq!(a, b);
    }
    for (a, b) in after[ui + 1..].iter().zip(&before[ui + 1..]) {
        assert!(same_but_place(a, b));
    }
    // only that unit's own fields moved
    let mut expect = last.clone();
    expect.items = items;
    assert!(same_but_place(edited, &expect));
}

#[test]
fn edit_skill_list_shrinks() {
    let Some(p) = auto() else { return };
    let before = units::list(&p).unwrap();
    let (ui, li) = before
        .iter()
        .enumerate()
        .find_map(|(i, x)| {
            x.skill_lists
                .iter()
                .position(|l| !l.is_empty())
                .map(|l| (i, l))
        })
        .unwrap();
    let mut ids = before[ui].skill_lists[li].clone();
    ids.pop();
    let b = units::apply(&p, before[ui].start, UnitEdit::SkillList(li, ids.clone())).unwrap();
    let after = units::list(&Payload::parse(b).unwrap()).unwrap();
    assert_eq!(after[ui].skill_lists[li], ids);
    let mut expect = before[ui].clone();
    expect.skill_lists[li] = ids;
    assert!(same_but_place(&after[ui], &expect));
    assert_eq!(&after[..ui], &before[..ui]);
    assert!(units::apply(&p, before[ui].start, UnitEdit::SkillList(99, vec![])).is_err());
    assert!(units::apply(&p, before[ui].start, UnitEdit::Stat(9, 0)).is_err());
    assert!(units::apply(&p, 3, UnitEdit::Level(1)).is_err());
}

#[test]
fn withdrawn_is_read_only() {
    let mut any = false;
    for (name, raw) in fixture_slots() {
        let p = load(&raw);
        for x in units::list(&p).unwrap().iter().filter(|x| x.withdrawn) {
            any = true;
            assert!(
                matches!(
                    units::apply(&p, x.start, UnitEdit::Level(5)),
                    Err(SaveError::Rejected(m)) if m.contains("withdrawn")
                ),
                "{name}"
            );
        }
    }
    if !any {
        eprintln!("note: no fixture has a withdrawn unit, test skipped");
    }
}
