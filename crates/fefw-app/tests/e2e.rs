mod common;
use common::*;
use fefw_app::model::state::{AppState, Loaded, SaveOutcome, save_flow};
use fefw_app::model::{convoy, flags, player, supports, units};
use fefw_data::Names;
use fefw_save::session::Session;
use std::collections::BTreeMap;
use std::path::Path;

fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_file())
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn edit_every_page_then_save() {
    let Some((tmp, s)) = fixture_session() else { return };
    let mut st = AppState::new(Loaded {
        session: s,
        names: names(),
    });
    let slot = st.slot;
    let name = st.session.slots()[slot].name.clone();
    let before = files(tmp.path());

    // Units: level of the first active unit.
    let u = units::unit_rows(&st, slot)
        .into_iter()
        .find(|r| !r.withdrawn)
        .expect("an active unit");
    let new_level = if u.level < 90 { u.level + 1 } else { u.level - 1 };
    units::set_level(&mut st, slot, u.person, &new_level.to_string()).unwrap();

    // Convoy: quantity of an unforged row.
    let (_, rows, ..) = convoy::view(&st.session, slot, &st.names);
    let mut convoy_edit = None;
    for r in rows.iter().filter(|r| r.qty >= 1 && r.qty < 999 && r.forge == 0) {
        let (idx, id, q) = (r.index, r.id, r.qty + 1);
        let res = convoy::apply_convoy(&mut st, slot, |c| {
            convoy::set_qty(c, &Names::ids_only("t"), idx, q)
        });
        if res.is_ok() {
            convoy_edit = Some((idx, id, q));
            break;
        }
    }

    // Player: gold.
    let gold = player::player_view(&st.session, slot).wallet.unwrap().gold;
    let new_gold = if gold == 424242 { 424243 } else { 424242 };
    player::set_wallet_field(&mut st, slot, player::WalletField::Gold, &new_gold.to_string())
        .unwrap();

    // Supports: only when the pair table was found.
    let sv = supports::support_rows(&st.session, slot, &st.names);
    let mut support_edit = None;
    if sv.table_found && !sv.rows.is_empty() {
        let pair = sv.rows[0].pair;
        let target = if sv.rows[0].points == 400 { 401 } else { 400 };
        supports::set_points(&mut st, slot, pair, &target.to_string()).unwrap();
        support_edit = Some((pair, target));
    } else if st.names.tables.is_some() {
        panic!("dump names are present but the support pair table was not found");
    } else {
        eprintln!("SKIP supports: no name tables (dump absent), support edit not tested");
    }

    // Flags: first flag.
    let fr = flags::flag_rows(&st.session, slot, &st.names);
    let f = fr.first().expect("a flag").clone();
    let new_flag = f.value.wrapping_add(7);
    flags::set_flag(&mut st, slot, f.map, f.hash, &new_flag.to_string()).unwrap();

    assert!(convoy_edit.is_some(), "no convoy edit was possible");
    let out = save_flow(&mut st, false, false, false);
    let SaveOutcome::Saved(rep) = out else { panic!("not saved: {out:?}") };
    assert_eq!(rep.saved.len(), 1);
    assert_eq!(rep.saved[0].0, name);

    // Reopen and re-read each value.
    let s2 = Session::open(tmp.path()).unwrap();
    let st2 = AppState::new(Loaded {
        session: s2,
        names: names(),
    });
    let slot2 = st2.session.slots().iter().position(|x| x.name == name).unwrap();
    let u2 = units::unit_rows(&st2, slot2)
        .into_iter()
        .find(|r| r.person == u.person)
        .unwrap();
    assert_eq!(u2.level, new_level);
    if let Some((idx, id, q)) = convoy_edit {
        let (_, rows, ..) = convoy::view(&st2.session, slot2, &st2.names);
        let r = rows.iter().find(|r| r.index == idx).unwrap();
        assert_eq!((r.id, r.qty), (id, q));
    }
    assert_eq!(
        player::player_view(&st2.session, slot2).wallet.unwrap().gold,
        new_gold
    );
    if let Some((pair, pts)) = support_edit {
        let v = supports::support_rows(&st2.session, slot2, &st2.names);
        assert_eq!(v.rows.iter().find(|r| r.pair == pair).unwrap().points, pts);
    }
    let f2 = flags::flag_rows(&st2.session, slot2, &st2.names)
        .into_iter()
        .find(|r| r.map == f.map && r.hash == f.hash)
        .unwrap();
    assert_eq!(f2.value, new_flag);

    // Files: backup for the saved slot; every other original file byte-identical.
    let after = files(tmp.path());
    let bak = rep.saved[0].1.clone().expect("a backup name");
    assert!(after.contains_key(&bak), "backup {bak} missing");
    assert_eq!(after[&bak], before[&name], "backup holds the original");
    assert_ne!(after[&name], before[&name]);
    for (k, v) in &before {
        if *k != name {
            assert_eq!(&after[k], v, "{k} changed");
        }
    }
}
