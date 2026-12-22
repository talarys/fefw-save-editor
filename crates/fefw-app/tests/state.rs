mod common;
use common::*;
use fefw_app::model::messages::{status_names, unsaved_text, user_message};
use fefw_app::model::slots::slot_entries;
use fefw_app::model::state::*;
use fefw_data::Names;
use fefw_save::error::SaveError;
use fefw_save::player::{self, Wallet};
use fefw_save::session::{Session, SlotKind};
use std::fs::{self, FileTimes};
use std::time::{Duration, SystemTime};

fn is_send<T: Send>() {}

fn state() -> Option<(tempfile::TempDir, AppState)> {
    let (t, s) = fixture_session()?;
    let l = Loaded {
        session: s,
        names: Names::ids_only("test"),
    };
    Some((t, AppState::new(l)))
}

fn bump_mtime(p: &std::path::Path) {
    let f = fs::OpenOptions::new().write(true).open(p).unwrap();
    f.set_times(
        FileTimes::new().set_modified(SystemTime::now() + Duration::from_secs(30)),
    )
    .unwrap();
}

fn edit_wallet(st: &mut AppState, slot: usize) {
    let mut w: Wallet = player::wallet(&st.session.slots()[slot].payload).unwrap();
    w.gold = w.gold.wrapping_add(7) % 1_000_000;
    let r = st.session.edit_wallet(slot, w);
    st.apply(r, "Changed wallet").unwrap();
}

#[test]
fn session_and_names_are_send() {
    is_send::<Session>();
    is_send::<Names>();
    is_send::<Loaded>();
}

#[test]
fn auto_opens_first_and_entries_ordered() {
    let Some((_t, st)) = state() else { return };
    assert_eq!(st.session.slots()[st.slot].name, "Auto");
    let e = slot_entries(&st.session);
    assert_eq!(e[0].index, st.slot);
    assert!(e[0].star);
    assert_eq!(e[0].hint, "The game continues from this save");
    for x in &e {
        let slot = &st.session.slots()[x.index];
        match &slot.kind {
            SlotKind::Chapter { lord, .. } => {
                assert_eq!(&x.group, lord);
                assert_eq!(x.hint, "Used when you go back in time to this chapter");
            }
            SlotKind::Manual(_) => assert_eq!(x.hint, "A manual save"),
            SlotKind::Route { .. } => assert_eq!(x.hint, "Used when you switch back to this lord"),
            _ => {}
        }
    }
    // manual slots come before the lords' slots
    let pos = |f: fn(&SlotKind) -> bool| {
        e.iter()
            .position(|x| f(&st.session.slots()[x.index].kind))
    };
    assert!(
        pos(|k| matches!(k, SlotKind::Manual(_))) < pos(|k| matches!(k, SlotKind::Chapter { .. }))
    );
    // within a lord: Route, then chapters by part and chapter
    let chap: Vec<(u8, u8)> = e
        .iter()
        .filter_map(|x| match &st.session.slots()[x.index].kind {
            SlotKind::Chapter { lord, part, chapter } if lord == "Kai" => Some((*part, *chapter)),
            _ => None,
        })
        .collect();
    let mut sorted = chap.clone();
    sorted.sort();
    assert_eq!(chap, sorted);
}

#[test]
fn undo_redo_status() {
    let Some((_t, mut st)) = state() else { return };
    let i = st.slot;
    edit_wallet(&mut st, i);
    assert_eq!(st.dirty_count(), 1);
    assert!(st.undo().is_some());
    assert!(st.status.starts_with("Undid"));
    assert_eq!(st.dirty_count(), 0);
    assert!(st.redo().is_some());
    assert!(st.status.starts_with("Redid"));
}

#[test]
fn changed_on_disk_blocks_save() {
    let Some((t, mut st)) = state() else { return };
    let i = st.slot;
    edit_wallet(&mut st, i);
    let path = t.path().join("Auto");
    let before = fs::read(&path).unwrap();
    bump_mtime(&path);
    match save_flow(&mut st, false, false, false) {
        SaveOutcome::ChangedOnDisk(n) => assert_eq!(n, vec!["Auto".to_string()]),
        o => panic!("{o:?}"),
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(matches!(
        save_flow(&mut st, false, false, true),
        SaveOutcome::Saved(_)
    ));
    assert!(t.path().join("Auto.bak").exists());
    assert_ne!(fs::read(&path).unwrap(), before);
}

#[test]
fn reload_changed_keeps_edits_in_other_slots() {
    let Some((t, mut st)) = state() else { return };
    let a = st.slot;
    let Some(o) = (0..st.session.slots().len()).find(|&i| i != a) else {
        return;
    };
    edit_wallet(&mut st, a);
    edit_wallet(&mut st, o);
    bump_mtime(&t.path().join("Auto"));
    assert_eq!(st.reload_changed().unwrap(), vec!["Auto".to_string()]);
    assert!(!st.session.slots()[a].dirty);
    assert!(st.session.slots()[o].dirty);
    assert_eq!(st.dirty_count(), 1);
}

#[test]
fn game_running_asks_first() {
    let Some((t, mut st)) = state() else { return };
    let i = st.slot;
    edit_wallet(&mut st, i);
    let before = fs::read(t.path().join("Auto")).unwrap();
    assert!(matches!(
        save_flow(&mut st, true, false, false),
        SaveOutcome::GameRunning
    ));
    assert_eq!(fs::read(t.path().join("Auto")).unwrap(), before);
    assert!(matches!(
        save_flow(&mut st, true, true, false),
        SaveOutcome::Saved(_)
    ));
}

#[test]
fn nothing_to_save() {
    let Some((_t, mut st)) = state() else { return };
    assert!(matches!(
        save_flow(&mut st, false, false, false),
        SaveOutcome::NothingToSave
    ));
}

#[test]
fn focus_reloads_unedited() {
    let Some((t, mut st)) = state() else { return };
    let auto = st.slot;
    let other = st
        .session
        .slots()
        .iter()
        .position(|s| s.name.starts_with("Manual"))
        .unwrap();
    let other_name = st.session.slots()[other].name.clone();
    // put Auto's file over the unedited slot
    fs::copy(t.path().join("Auto"), t.path().join(&other_name)).unwrap();
    bump_mtime(&t.path().join(&other_name));
    assert!(st.on_focus().is_empty());
    assert_eq!(
        st.session.slots()[other].payload.bytes,
        st.session.slots()[auto].payload.bytes
    );
    // an edited slot that changed is reported and keeps its edits
    edit_wallet(&mut st, auto);
    bump_mtime(&t.path().join("Auto"));
    assert_eq!(st.on_focus(), vec!["Auto".to_string()]);
    assert!(st.session.slots()[auto].dirty);
    assert!(matches!(st.banner, Some(Banner::ChangedOnDisk(_))));
}

#[test]
fn load_errors_banner() {
    let Some((t, _)) = fixture_session() else { return };
    fs::write(t.path().join("Manual2"), [0u8; 10]).unwrap();
    let l = load(t.path(), None, None).unwrap();
    assert!(l.session.errors.iter().any(|(n, _)| n == "Manual2"));
    let st = AppState::new(l);
    match st.banner {
        Some(Banner::LoadErrors(v)) => assert!(v.iter().any(|(n, _)| n == "Manual2")),
        b => panic!("{b:?}"),
    }
}

#[test]
fn messages_cover_variants() {
    let all = [
        SaveError::NotASave,
        SaveError::Checksum { what: "x" },
        SaveError::Corrupt("c".into()),
        SaveError::Rejected("r".into()),
        SaveError::Partial {
            written: vec!["A".into()],
            source: Box::new(SaveError::NotASave),
        },
        SaveError::Io(std::io::Error::other("io")),
    ];
    for e in &all {
        assert!(!user_message(e).is_empty());
    }
    assert_eq!(user_message(&all[3]), "r");
    assert_eq!(status_names(&Names::ids_only("x")), "names: ids only");
}

#[test]
fn status_names_has_thousands_separator() {
    use fefw_data::tables::{Entry, NameTables};
    use fefw_data::Origin;
    let mut t = NameTables::default();
    for id in 0..12_431u32 {
        t.items.insert(
            id,
            Entry {
                key: format!("IID_T{id}"),
                name: None,
                inferred: false,
            },
        );
    }
    let n = Names {
        tables: Some(t),
        origin: Origin::Built,
    };
    assert_eq!(status_names(&n), "names: 12,431 \u{2713}");
}

#[test]
fn set_names_updates_banner() {
    let Some((_t, mut st)) = state() else { return };
    assert!(matches!(st.banner, Some(Banner::IdsOnly(_))));
    st.set_names(Names::ids_only("other"));
    assert_eq!(st.banner, Some(Banner::IdsOnly("other".into())));
}

/// Times one edit through the session on the largest fixture slot (run in release).
#[test]
#[ignore]
fn edit_latency() {
    use fefw_save::{convoy, units};
    use std::time::Instant;
    let Some((_t, mut st)) = state() else { return };
    let big = (0..st.session.slots().len())
        .max_by_key(|&i| st.session.slots()[i].payload.bytes.len())
        .unwrap();
    let all = units::list(&st.session.slots()[big].payload).unwrap();
    let u = all.iter().find(|u| !u.items.is_empty()).unwrap_or(&all[0]);
    let mut items = u.items.clone();
    items.reverse();
    let t = Instant::now();
    st.session
        .edit_unit(big, u.start, units::UnitEdit::Items(items))
        .unwrap();
    let unit_ms = t.elapsed().as_secs_f64() * 1000.0;
    if let Some(mut c) = convoy::read(&st.session.slots()[big].payload).unwrap() {
        if let Some(s) = c.slots.iter_mut().find(|s| s.item.is_some()) {
            s.qty = s.qty.saturating_sub(1).max(1);
        }
        let t = Instant::now();
        st.session.edit_convoy(big, &c).unwrap();
        println!("edit_convoy: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
        assert!(t.elapsed().as_millis() < 100);
    }
    println!("edit_unit(items): {unit_ms:.2} ms");
    assert!(unit_ms < 100.0);
}

#[test]
fn unsaved_text_counts() {
    assert_eq!(unsaved_text(0), "");
    assert_eq!(unsaved_text(1), "1 slot unsaved");
    assert_eq!(unsaved_text(3), "3 slots unsaved");
}
