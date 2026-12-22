mod common;
use common::*;
use fefw_app::model::flags::*;
use fefw_app::model::search::Query;
use fefw_app::model::state::{AppState, Loaded};
use fefw_data::{Label, Names};
use fefw_save::flags::maps;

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
fn rows_cover_all_maps() {
    let Some((_t, st)) = state() else { return };
    let rows = flag_rows(&st.session, st.slot, &st.names);
    let n: usize = maps(&st.session.slots()[st.slot].payload)
        .iter()
        .map(|m| m.flags.len())
        .sum();
    assert_eq!(rows.len(), n);
    assert!(rows.iter().all(|r| r.label.text.starts_with("unknown 0x")));
    assert!(rows.iter().all(|r| !r.changed()));
}

#[test]
fn set_and_filter_changed() {
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let rows = flag_rows(&st.session, slot, &st.names);
    let r = rows.iter().find(|r| r.value < 200).unwrap();
    let (map, hash, v) = (r.map, r.hash, r.value);
    set_flag(&mut st, slot, map, hash, &(v + 1).to_string()).unwrap();
    let rows = flag_rows(&st.session, slot, &st.names);
    let ch = filter(&rows, &Query::default(), true);
    assert_eq!(ch.len(), 1);
    assert_eq!((rows[ch[0]].map, rows[ch[0]].hash, rows[ch[0]].value), (map, hash, v + 1));
    assert_eq!(rows[ch[0]].saved, Some(v));
    st.undo();
    let rows = flag_rows(&st.session, slot, &st.names);
    assert!(filter(&rows, &Query::default(), true).is_empty());
    // a wide value reads back (the engine widens the entry)
    set_flag(&mut st, slot, map, hash, "300").unwrap();
    let rows = flag_rows(&st.session, slot, &st.names);
    assert_eq!(rows.iter().find(|r| r.hash == hash && r.map == map).unwrap().value, 300);
}

#[test]
fn parse_rules() {
    assert_eq!(parse_value("-5"), Ok(-5));
    assert_eq!(parse_value("0x10"), Ok(16));
    assert!(parse_value("2147483648").is_err());
    assert!(parse_value("x").is_err());
    let Some((_t, mut st)) = state() else { return };
    let slot = st.slot;
    let r = flag_rows(&st.session, slot, &st.names)[0].clone();
    let n = st.session.undo_len();
    for bad in ["2147483648", "x", "", "-5"] {
        assert!(set_flag(&mut st, slot, r.map, r.hash, bad).is_err(), "{bad}");
    }
    set_flag(&mut st, slot, r.map, r.hash, &r.value.to_string()).unwrap();
    assert_eq!(st.session.undo_len(), n);
    set_flag(&mut st, slot, r.map, r.hash, &format!("0x{:x}", r.value + 1)).unwrap();
    assert_eq!(st.session.undo_len(), n + 1);
}

#[test]
fn filter_by_hex_and_text() {
    let Some((_t, st)) = state() else { return };
    let rows = flag_rows(&st.session, st.slot, &st.names);
    let r = &rows[rows.len() / 2];
    let q = Query::parse(&format!("0x{:08X}", r.hash));
    let hit = filter(&rows, &q, false);
    assert!(hit.iter().any(|&i| rows[i].hash == r.hash));
    assert!(filter(&rows, &Query::parse("zzzzzz-no-such"), false).is_empty());
}

#[test]
#[ignore]
fn filter_is_fast() {
    let rows: Vec<FlagRow> = (0..60_000u32)
        .map(|i| FlagRow {
            map: 0,
            hash: i,
            label: Label::unknown(i),
            value: 0,
            saved: Some(0),
            search_text: format!("unknown 0x{i:08x} {i:08x}"),
        })
        .collect();
    let q = Query::parse("unknown 00ea");
    let t = std::time::Instant::now();
    let n = filter(&rows, &q, false);
    let el = t.elapsed();
    println!("{} hits in {el:?}", n.len());
    assert!(el.as_millis() < 30);
}
