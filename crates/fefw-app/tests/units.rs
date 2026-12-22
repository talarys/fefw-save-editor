mod common;
use common::*;
use fefw_app::model::state::{AppState, Loaded, SaveOutcome};
use fefw_app::model::stats::{Budget, points};
use fefw_app::model::units::*;
use fefw_data::Names;
use fefw_save::units::{self, Unit};

fn state_with(names: Names) -> Option<(tempfile::TempDir, AppState)> {
    let (t, s) = fixture_session()?;
    Some((
        t,
        AppState::new(Loaded {
            session: s,
            names,
        }),
    ))
}

fn state() -> Option<(tempfile::TempDir, AppState)> {
    state_with(Names::ids_only("test"))
}

fn raw(st: &AppState, slot: usize) -> Vec<Unit> {
    units::list(&st.session.slots()[slot].payload).unwrap()
}

fn active(st: &AppState) -> Vec<Unit> {
    raw(st, st.slot)
        .into_iter()
        .filter(|u| !u.withdrawn)
        .collect()
}

#[test]
fn rows_cover_party() {
    let Some((_t, st)) = state() else { return };
    let rows = unit_rows(&st, st.slot);
    assert_eq!(rows.len(), raw(&st, st.slot).len());
    let first_withdrawn = rows.iter().position(|r| r.withdrawn).unwrap_or(rows.len());
    assert!(rows[first_withdrawn..].iter().all(|r| r.withdrawn));
    assert!(rows.iter().all(|r| r.name.text.starts_with("unknown 0x")));
}

/// Everything but level and EXP, to prove a level edit leaves the rest alone.
fn rest(u: &Unit) -> String {
    format!(
        "{:?}",
        (u.person, u.class, u.max_hp, u.stats, &u.classes, &u.items, &u.skill_lists, u.growth_seed, u.withdrawn)
    )
}

fn others(st: &AppState, slot: usize, person: u32) -> Vec<String> {
    raw(st, slot).iter().filter(|x| x.person != person).map(rest).collect()
}

fn unit(st: &AppState, slot: usize, person: u32) -> Unit {
    raw(st, slot).into_iter().find(|x| x.person == person).unwrap()
}

#[test]
fn level_change_rebases_exp_in_one_step() {
    let Some((t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let keep = units::exp_in_level(&u);
    let new = if u.level < 90 { u.level + 3 } else { u.level - 3 };
    let before_others = others(&st, slot, u.person);
    let n = st.session.undo_len();
    set_level(&mut st, slot, u.person, &new.to_string()).unwrap();
    assert_eq!(st.session.undo_len(), n + 1, "level and EXP are one undo step");
    let now = unit(&st, slot, u.person);
    assert_eq!(now.level, new);
    assert_eq!(now.exp, units::raw_exp(new, keep));
    assert_eq!(units::exp_in_level(&now), keep);
    assert!(!unit_detail(&st, slot, u.person).unwrap().exp_mismatch);
    assert_eq!(rest(&now), rest(&u));
    // Other units are untouched.
    assert_eq!(others(&st, slot, u.person), before_others);
    // Re-read after writing: the file on disk holds the same level and EXP.
    assert!(matches!(st.save(false), SaveOutcome::Saved(_)));
    let disk = fefw_save::session::Session::open(t.path()).unwrap();
    let back = units::list(&disk.slots()[slot].payload).unwrap().into_iter().find(|x| x.person == u.person).unwrap();
    assert_eq!((back.level, back.exp), (new, units::raw_exp(new, keep)));
    assert_eq!(rest(&back), rest(&u));
}

#[test]
fn level_change_undo_restores_level_and_exp() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let new = if u.level < 90 { u.level + 1 } else { u.level - 1 };
    set_level(&mut st, slot, u.person, &new.to_string()).unwrap();
    st.session.undo();
    let back = unit(&st, slot, u.person);
    assert_eq!((back.level, back.exp), (u.level, u.exp));
    st.session.redo();
    assert_eq!(unit(&st, slot, u.person).level, new);
}

#[test]
fn exp_edit_after_level_change_stays_in_level() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let new = if u.level < 90 { u.level + 1 } else { u.level - 1 };
    set_level(&mut st, slot, u.person, &new.to_string()).unwrap();
    set_exp_in_level(&mut st, slot, u.person, "42").unwrap();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!((d.level, d.exp_in_level), (new, 42));
    assert_eq!(unit(&st, slot, u.person).exp, units::raw_exp(new, 42));
}

#[test]
fn inline_refusals() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let p = active(&st)[0].person;
    let n = st.session.undo_len();
    for r in [
        set_level(&mut st, slot, p, "0"),
        set_level(&mut st, slot, p, "100"),
        set_level(&mut st, slot, p, "abc"),
        set_level(&mut st, slot, p, ""),
        set_exp_in_level(&mut st, slot, p, "100"),
        set_stat(&mut st, slot, p, 1, 256),
        set_stat(&mut st, slot, p, 1, -1),
        set_stat(&mut st, slot, p, 9, 1),
        parse_stat("abc").map(|_| ()),
    ] {
        assert!(r.is_err());
    }
    assert_eq!(st.session.undo_len(), n);
}

#[test]
fn hp_stat_moves_max_hp() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let n = st.session.undo_len();
    let r = set_stat(&mut st, slot, u.person, 0, i32::from(u.level));
    let d = unit_detail(&st, slot, u.person).unwrap();
    match r {
        Ok(()) => assert_eq!(
            i64::from(d.max_hp),
            i64::from(u.max_hp) + i64::from(u.level) - i64::from(u.stats[0])
        ),
        Err(_) => assert_eq!(st.session.undo_len(), n),
    }
}

/// First active unit with a non-HP stat index satisfying `pick`.
fn find_stat(st: &AppState, pick: impl Fn(&Unit, usize) -> bool) -> Option<(Unit, usize)> {
    active(st).into_iter().find_map(|u| {
        (1..9).find(|&i| pick(&u, i)).map(|i| (u.clone(), i))
    })
}

#[test]
fn budget_off_level_cap() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let Some((u, i)) = find_stat(&st, |u, i| i32::from(u.stats[i]) < i32::from(u.level)) else {
        println!("skip: no unit with a stat below its level");
        return;
    };
    set_stat(&mut st, slot, u.person, i, i32::from(u.level)).unwrap();
    let n = st.session.undo_len();
    assert!(set_stat(&mut st, slot, u.person, i, i32::from(u.level) + 1).is_err());
    assert_eq!(st.session.undo_len(), n);
}

#[test]
fn budget_on_refuses_raise_allows_lower() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    st.budget = Budget { on: true, per_level: 1 };
    let Some((u, up)) = active(&st).into_iter().find_map(|u| {
        if points(&u.stats) <= i32::from(u.level) {
            return None;
        }
        let up = (1..9).find(|&i| i32::from(u.stats[i]) < i32::from(u.level))?;
        (1..9).any(|i| i != up && u.stats[i] >= 1).then_some((u.clone(), up))
    }) else {
        println!("skip: no unit over a one-point-per-level budget");
        return;
    };
    let n = st.session.undo_len();
    let e = set_stat(&mut st, slot, u.person, up, i32::from(u.stats[up]) + 1).unwrap_err();
    assert!(e.contains("over its stat budget"), "{e}");
    assert_eq!(st.session.undo_len(), n);
    let down = (1..9).find(|&i| i != up && u.stats[i] >= 1).unwrap();
    set_stat(&mut st, slot, u.person, down, i32::from(u.stats[down]) - 1).unwrap();
    assert_eq!(st.session.undo_len(), n + 1);
    st.budget = Budget { on: true, per_level: 50 };
    set_stat(&mut st, slot, u.person, up, i32::from(u.stats[up]) + 1).unwrap();
}

#[test]
fn same_value_no_step_even_when_over() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    st.budget = Budget { on: true, per_level: 1 };
    let n = st.session.undo_len();
    for u in active(&st) {
        for i in 1..9 {
            set_stat(&mut st, slot, u.person, i, i32::from(u.stats[i])).unwrap();
        }
    }
    assert_eq!(st.session.undo_len(), n);
}

#[test]
fn level_drop_leaves_stats() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let Some((u, i)) = find_stat(&st, |u, i| {
        u.level > 1 && u.stats[i] >= 2 && i32::from(u.stats[i]) <= i32::from(u.level)
    }) else {
        println!("skip: no suitable unit");
        return;
    };
    let s = u.stats[i];
    set_level(&mut st, slot, u.person, &(s - 1).to_string()).unwrap();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!(d.stats, u.stats);
    assert!(set_stat(&mut st, slot, u.person, i, i32::from(s) + 1).is_err());
    set_stat(&mut st, slot, u.person, i, i32::from(s) - 1).unwrap();
}

#[test]
fn detail_has_points_and_budget() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!(d.points, points(&d.stats));
    assert_eq!(d.budget, None);
    st.budget = Budget { on: true, per_level: 5 };
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!(d.budget, Some(u32::from(u.level) * 5));
}

#[test]
fn selection_survives_resize() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let all = active(&st);
    if all.len() < 2 {
        return;
    }
    let (a, b) = (all[0].clone(), all[all.len() - 1].clone());
    assert_ne!(a.person, b.person);
    add_item(&mut st, slot, a.person, 0x1234_5678).unwrap();
    let d = unit_detail(&st, slot, b.person).unwrap();
    assert_eq!((d.person, d.level), (b.person, b.level));
    let new = if b.level < 90 { b.level + 1 } else { b.level - 1 };
    set_level(&mut st, slot, b.person, &new.to_string()).unwrap();
    let a_now = raw(&st, slot).into_iter().find(|u| u.person == a.person).unwrap();
    let b_now = raw(&st, slot).into_iter().find(|u| u.person == b.person).unwrap();
    assert_eq!(a_now.level, a.level);
    assert_eq!(b_now.level, new);
}

#[test]
fn item_edits_change_the_list() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st).into_iter().find(|u| !u.items.is_empty());
    let Some(u) = u else { return };
    let n = u.items.len();
    set_item(&mut st, slot, u.person, 0, 0x0102_0304).unwrap();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!(d.items[0].id, 0x0102_0304);
    assert_eq!(d.items.len(), n);
    remove_item(&mut st, slot, u.person, 0).unwrap();
    assert_eq!(unit_detail(&st, slot, u.person).unwrap().items.len(), n - 1);
    assert!(remove_item(&mut st, slot, u.person, 99).is_err());
    st.undo();
    st.undo();
    assert_eq!(raw(&st, slot).into_iter().find(|x| x.person == u.person).unwrap().items, u.items);
}

#[test]
fn commands_carry_their_target() {
    let Some((_t, mut st)) = state() else { return };
    let x = st.slot;
    let y = (0..st.session.slots().len()).find(|&i| i != x);
    let Some(y) = y else { return };
    let u = active(&st)[0].clone();
    let new = if u.level < 90 { u.level + 1 } else { u.level - 1 };
    st.slot = y;
    let y_before: Vec<u8> = raw(&st, y).iter().map(|u| u.level).collect();
    set_level(&mut st, x, u.person, &new.to_string()).unwrap();
    assert_eq!(
        raw(&st, y).iter().map(|u| u.level).collect::<Vec<_>>(),
        y_before
    );
    let got = raw(&st, x).into_iter().find(|v| v.person == u.person).unwrap();
    assert_eq!(got.level, new);
    assert!(st.session.slots()[x].dirty);
    assert!(!st.session.slots()[y].dirty);
}

#[test]
fn withdrawn_read_only() {
    let Some((_t, mut st)) = state() else { return };
    let n = st.session.undo_len();
    for slot in 0..st.session.slots().len() {
        let Some(w) = raw(&st, slot).into_iter().find(|u| u.withdrawn) else {
            continue;
        };
        assert!(unit_detail(&st, slot, w.person).unwrap().read_only || !w.withdrawn);
        assert_eq!(
            set_level(&mut st, slot, w.person, "5").unwrap_err(),
            READ_ONLY
        );
        assert!(add_item(&mut st, slot, w.person, 1).is_err());
        assert!(set_class(&mut st, slot, w.person, 1).is_err());
        assert_eq!(st.session.undo_len(), n);
        return;
    }
    println!("skip: no withdrawn unit in the fixtures");
}

#[test]
fn same_value_is_no_step() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let n = st.session.undo_len();
    set_level(&mut st, slot, u.person, &u.level.to_string()).unwrap();
    assert_eq!(st.session.undo_len(), n);
}

#[test]
fn unknown_person_is_an_error() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    assert!(set_level(&mut st, slot, 0xDEAD_BEEF, "5").is_err());
    assert!(unit_detail(&st, slot, 0xDEAD_BEEF).is_none());
}

#[test]
fn names_come_through_labels() {
    let Some((_t, st)) = state_with(names()) else { return };
    let rows = unit_rows(&st, st.slot);
    assert!(!rows.is_empty());
    // with the dump present, at least one unit has a known label
    if st.names.count() > 0 {
        assert!(rows.iter().any(|r| r.name.known));
    }
}

fn synth_unit(person: u32, start: usize) -> Unit {
    Unit {
        start,
        end: start + 10,
        flags: 0,
        person,
        class: 0,
        level: 1,
        exp: 0,
        max_hp: 10,
        stats: [0; 9],
        masteries: vec![],
        classes: vec![],
        items: vec![],
        skill_lists: vec![],
        growth_seed: None,
        withdrawn: false,
    }
}

#[test]
fn duplicate_person_ids_are_refused() {
    let list = vec![synth_unit(1, 0), synth_unit(2, 10), synth_unit(1, 20)];
    assert_eq!(find_unit(&list, 2).unwrap().start, 10);
    assert_eq!(find_unit(&list, 1).unwrap_err(), DUPLICATE);
    assert!(find_unit(&list, 9).is_err());
}

/// Moves stat `i` of a unit by one inside 0..=level (so the budget-off rules accept it).
fn bump(st: &mut AppState, slot: usize, u: &Unit, i: usize) {
    let s = i32::from(u.stats[i]);
    let new = if s == 0 { 1 } else { s - 1 };
    set_stat(st, slot, u.person, i, new).unwrap();
}

#[test]
fn reset_restores_loaded_stats_in_one_step() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    bump(&mut st, slot, &u, 1);
    bump(&mut st, slot, &u, 2);
    let n = st.session.undo_len();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_ne!(d.baseline, Some(d.stats));
    reset_stats(&mut st, slot, u.person).unwrap();
    assert_eq!(unit_detail(&st, slot, u.person).unwrap().stats, u.stats);
    assert_eq!(st.session.undo_len(), n + 1);
    st.undo().unwrap();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_ne!(d.stats[1], u.stats[1]);
    assert_ne!(d.stats[2], u.stats[2]);
}

#[test]
fn reset_keeps_other_fields() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    bump(&mut st, slot, &u, 0);
    let new = if u.level < 90 { u.level + 1 } else { u.level - 1 };
    set_level(&mut st, slot, u.person, &new.to_string()).unwrap();
    reset_stats(&mut st, slot, u.person).unwrap();
    let d = unit_detail(&st, slot, u.person).unwrap();
    assert_eq!(d.stats, u.stats);
    assert_eq!(d.level, new);
    assert_eq!(d.max_hp, u.max_hp);
}

#[test]
fn reset_no_change_no_step() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    let n = st.session.undo_len();
    reset_stats(&mut st, slot, u.person).unwrap();
    assert_eq!(st.session.undo_len(), n);
}

#[test]
fn baseline_moves_on_save() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    bump(&mut st, slot, &u, 1);
    let saved = unit_detail(&st, slot, u.person).unwrap().stats;
    assert!(matches!(st.save(false), SaveOutcome::Saved(_)));
    assert_eq!(unit_detail(&st, slot, u.person).unwrap().baseline, Some(saved));
    let now = i32::from(saved[1]);
    set_stat(&mut st, slot, u.person, 1, if now == 0 { 1 } else { now - 1 }).unwrap();
    reset_stats(&mut st, slot, u.person).unwrap();
    assert_eq!(unit_detail(&st, slot, u.person).unwrap().stats, saved);
    assert_ne!(saved[1], u.stats[1]);
}

#[test]
fn baseline_survives_other_slot_edits() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let u = active(&st)[0].clone();
    bump(&mut st, slot, &u, 1);
    st.on_focus();
    st.reload_changed().unwrap();
    assert_eq!(st.baseline_stats(slot, u.person), Some(u.stats));
    assert_eq!(unit_detail(&st, slot, u.person).unwrap().baseline, Some(u.stats));
}

#[test]
fn reset_withdrawn_refused() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let Some(w) = raw(&st, slot).into_iter().find(|u| u.withdrawn) else {
        println!("skip: no withdrawn unit in the fixtures");
        return;
    };
    assert_eq!(reset_stats(&mut st, slot, w.person), Err(READ_ONLY.to_string()));
}
