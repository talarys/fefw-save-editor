mod common;
use common::*;
use fefw_app::model::player::*;
use fefw_app::model::state::{AppState, Loaded};
use fefw_data::Names;
use fefw_save::player as engine;

fn state() -> Option<(tempfile::TempDir, AppState)> {
    let (t, s) = fixture_session()?;
    Some((
        t,
        AppState::new(Loaded {
            session: s,
            names: Names::ids_only("test"),
        }),
    ))
}

#[test]
fn view_has_route_and_wallet() {
    let Some((_t, st)) = state() else { return };
    let v = player_view(&st.session, st.slot);
    let r = engine::route(&st.session.slots()[st.slot].payload).unwrap();
    assert!(v.wallet.is_some() && v.settings.is_some());
    assert_eq!((v.part, v.chapter), (Some(r.part), Some(r.chapter)));
}

#[test]
fn wallet_edits() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    set_wallet_field(&mut st, slot, WalletField::Gold, "123456").unwrap();
    assert_eq!(player_view(&st.session, slot).wallet.unwrap().gold, 123456);
    let n = st.session.undo_len();
    for bad in ["-1", "4294967296", "abc", ""] {
        assert!(set_wallet_field(&mut st, slot, WalletField::Renown, bad).is_err());
    }
    assert_eq!(st.session.undo_len(), n);
    // same value: no step
    set_wallet_field(&mut st, slot, WalletField::Gold, "123456").unwrap();
    assert_eq!(st.session.undo_len(), n);
    st.undo();
    assert_ne!(player_view(&st.session, slot).wallet.unwrap().gold, 123456);
}

#[test]
fn wallet_other_fields_untouched() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let before = player_view(&st.session, slot).wallet.unwrap();
    set_wallet_field(&mut st, slot, WalletField::Karma, "77").unwrap();
    let after = player_view(&st.session, slot).wallet.unwrap();
    assert_eq!((after.gold, after.renown, after.karma), (before.gold, before.renown, 77));
}

#[test]
fn settings_every_copy() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let cur = player_view(&st.session, slot).settings.unwrap();
    let new = if cur.difficulty == 1 { 0 } else { 1 };
    set_settings_field(&mut st, slot, SettingsField::Difficulty, new).unwrap();
    let s = player_view(&st.session, slot).settings.unwrap();
    assert_eq!((s.difficulty, s.mode, s.playthrough), (new, cur.mode, cur.playthrough));
    st.undo();
    assert_eq!(player_view(&st.session, slot).settings.unwrap(), cur);
}

#[test]
fn playthrough_checked() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let cur = player_view(&st.session, slot).settings.unwrap();
    let new = cur.playthrough.wrapping_add(1);
    match set_settings_field(&mut st, slot, SettingsField::Playthrough, new) {
        Ok(()) => assert_eq!(player_view(&st.session, slot).settings.unwrap().playthrough, new),
        Err(_) => assert_eq!(player_view(&st.session, slot).settings.unwrap(), cur),
    }
}

#[test]
fn unknown_values_shown() {
    assert_eq!(label_of(DIFFICULTIES, 1), "Hard");
    assert_eq!(label_of(DIFFICULTIES, 9), "unknown (9)");
    let o = options(MODES, Some(7));
    assert_eq!(o.last().unwrap(), &(7, "unknown (7)".to_string()));
    assert_eq!(options(MODES, Some(1)).len(), MODES.len());
    assert!(parse_playthrough("256").is_err());
}

#[test]
fn rollback_only_undoes_a_recorded_step() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    set_wallet_field(&mut st, slot, WalletField::Gold, "777").unwrap();
    let before = st.session.undo_len();
    // nothing recorded since `before`: the earlier edit must stay
    assert!(!undo_if_recorded(&mut st.session, before));
    assert_eq!(st.session.undo_len(), before);
    assert_eq!(player_view(&st.session, slot).wallet.unwrap().gold, 777);
    // a recorded step is undone
    set_wallet_field(&mut st, slot, WalletField::Gold, "888").unwrap();
    assert!(undo_if_recorded(&mut st.session, before));
    assert_eq!(player_view(&st.session, slot).wallet.unwrap().gold, 777);
}
