mod common;
use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::error::SaveError;
use fefw_save::flags::{self, FlagMap};

fn load(raw: &[u8]) -> Payload {
    Payload::parse(SlotFile::read(raw).unwrap().payload).unwrap()
}

fn auto() -> Option<Payload> {
    fixture_slots()
        .into_iter()
        .find(|(n, _)| n == "Auto")
        .map(|(_, raw)| load(&raw))
}

fn first_compact(maps: &[FlagMap], value: i32) -> (usize, u32) {
    maps.iter()
        .find_map(|m| {
            m.flags
                .iter()
                .find(|f| !f.wide && f.value == value)
                .map(|f| (m.index, f.hash))
        })
        .unwrap()
}

#[test]
fn flag_maps_match_oracle() {
    for (name, raw) in fixture_slots() {
        let want = oracle(&name)["flag_maps"].as_array().unwrap().clone();
        let got = flags::maps(&load(&raw));
        assert_eq!(got.len(), want.len(), "{name} map count");
        for (m, w) in got.iter().zip(&want) {
            assert_eq!(m.index as u64, w["index"].as_u64().unwrap(), "{name}");
            assert_eq!(m.start as u64, w["start"].as_u64().unwrap(), "{name}");
            let wf = w["flags"].as_array().unwrap();
            assert_eq!(m.flags.len(), wf.len(), "{name} map {}", m.index);
            for (f, x) in m.flags.iter().zip(wf) {
                assert_eq!(u64::from(f.hash), x[0].as_u64().unwrap(), "{name}");
                assert_eq!(f.offset as u64, x[1].as_u64().unwrap(), "{name}");
                assert_eq!(f.wide, x[2].as_bool().unwrap(), "{name}");
                assert_eq!(i64::from(f.value), x[3].as_i64().unwrap(), "{name}");
            }
        }
    }
}

#[test]
fn set_compact_in_place() {
    let Some(p) = auto() else { return };
    let before = flags::maps(&p);
    let (map, hash) = first_compact(&before, 0);
    let q = Payload::parse(flags::set(&p, map, hash, 1).unwrap()).unwrap();
    assert_eq!(q.bytes.len(), p.bytes.len());
    let after = flags::maps(&q);
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        for (x, y) in a.flags.iter().zip(&b.flags) {
            if a.index == map && x.hash == hash {
                assert_eq!(x.value, 1);
            } else {
                assert_eq!(x, y);
            }
        }
    }
}

#[test]
fn set_promotes_to_wide() {
    let Some(p) = auto() else { return };
    let before = flags::maps(&p);
    let (map, hash) = first_compact(&before, 0);
    let q = Payload::parse(flags::set(&p, map, hash, 300).unwrap()).unwrap();
    assert_eq!(q.bytes.len(), p.bytes.len() + 4);
    let after = flags::maps(&q);
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(a.flags.len(), b.flags.len());
        for (x, y) in a.flags.iter().zip(&b.flags) {
            assert_eq!(x.hash, y.hash);
            if a.index == map && x.hash == hash {
                assert!(x.wide);
                assert_eq!(x.value, 300);
            } else {
                assert_eq!((x.wide, x.value), (y.wide, y.value));
            }
        }
    }
}

#[test]
fn set_rejects_negative() {
    let Some(p) = auto() else { return };
    let (map, hash) = first_compact(&flags::maps(&p), 0);
    assert!(matches!(
        flags::set(&p, map, hash, -1),
        Err(SaveError::Rejected(_))
    ));
}
