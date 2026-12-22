mod common;
use common::*;
use fefw_app::model::state::{AppState, Loaded};
use fefw_app::model::supports::*;
use fefw_data::Names;
use fefw_save::supports::{LEVEL_POINTS, level_of, next_level_at};

fn state(n: Names) -> Option<(tempfile::TempDir, AppState)> {
    let (t, s) = fixture_session()?;
    Some((t, AppState::new(Loaded { session: s, names: n })))
}

/// A state whose names locate the point table, else `None` (skip).
fn with_table() -> Option<(tempfile::TempDir, AppState)> {
    let (t, st) = state(names())?;
    let v = support_rows(&st.session, st.slot, &st.names);
    if v.table_found {
        Some((t, st))
    } else {
        println!("skip: no name tables or no table");
        None
    }
}

#[test]
fn rows_have_levels() {
    let Some((_t, st)) = with_table() else { return };
    let v = support_rows(&st.session, st.slot, &st.names);
    assert!(!v.rows.is_empty());
    for r in &v.rows {
        assert_eq!(r.level, level_of(r.points));
        assert_eq!(r.next_at, next_level_at(r.points));
        assert!(!letter(r.level).is_empty());
    }
}

#[test]
fn set_points_and_level() {
    let Some((_t, mut st)) = with_table() else { return };
    let slot = st.slot;
    let pair = support_rows(&st.session, slot, &st.names).rows[0].pair;
    let get = |st: &AppState| {
        support_rows(&st.session, slot, &st.names)
            .rows
            .into_iter()
            .find(|r| r.pair == pair)
            .unwrap()
    };
    let before = get(&st).points;
    let n0 = st.session.undo_len();
    let target = if before == 400 { "401" } else { "400" };
    set_points(&mut st, slot, pair, target).unwrap();
    assert_eq!(get(&st).points, target.parse::<u32>().unwrap());
    assert!(get(&st).level >= 2);
    set_level(&mut st, slot, pair, 4).unwrap();
    assert_eq!(get(&st).points, LEVEL_POINTS[4]);
    let n = st.session.undo_len();
    assert!(set_points(&mut st, slot, pair, "3201").is_err());
    assert!(set_points(&mut st, slot, pair, "x").is_err());
    assert!(set_level(&mut st, slot, pair, 5).is_err());
    assert_eq!(st.session.undo_len(), n);
    set_level(&mut st, slot, pair, 4).unwrap(); // same value: no step
    assert_eq!(st.session.undo_len(), n);
    st.undo();
    st.undo();
    assert_eq!(get(&st).points, before);
    assert_eq!(st.session.undo_len(), n0);
}

#[test]
fn other_rows_untouched() {
    let Some((_t, mut st)) = with_table() else { return };
    let slot = st.slot;
    let before = support_rows(&st.session, slot, &st.names).rows;
    let pair = before[0].pair;
    set_points(&mut st, slot, pair, "1400").unwrap();
    let after = support_rows(&st.session, slot, &st.names).rows;
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(&after) {
        if b.pair != pair {
            assert_eq!((b.pair, b.points), (a.pair, a.points));
        }
    }
}

#[test]
fn ids_only_no_table() {
    let Some((_t, st)) = state(Names::ids_only("test")) else { return };
    let v = support_rows(&st.session, st.slot, &st.names);
    assert!(!v.table_found && v.rows.is_empty() && v.recorded.is_empty());
}

#[test]
fn talks_marked_inferred() {
    let Some((_t, st)) = with_table() else { return };
    let v = support_rows(&st.session, st.slot, &st.names);
    for r in v.rows.iter().filter(|r| r.names_inferred) {
        assert!(r.talks.iter().all(|t| t.inferred));
    }
    // row talks reference flags of their own pair only
    for r in &v.rows {
        let mut f: Vec<u32> = r.talks.iter().map(|t| t.flag).collect();
        f.sort_unstable();
        f.dedup();
        assert_eq!(f.len(), r.talks.len());
    }
}
