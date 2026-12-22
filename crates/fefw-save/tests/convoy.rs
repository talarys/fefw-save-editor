mod common;
use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::convoy::{self, Convoy, Slot};
use fefw_save::error::SaveError;
use fefw_save::units;

fn load(raw: &[u8]) -> Payload {
    Payload::parse(SlotFile::read(raw).unwrap().payload).unwrap()
}

fn auto() -> Option<(Payload, Convoy)> {
    let (_, raw) = fixture_slots().into_iter().find(|(n, _)| n == "Auto")?;
    let p = load(&raw);
    let c = convoy::read(&p).unwrap()?;
    Some((p, c))
}

fn reload(p: &Payload, bytes: Vec<u8>) -> Payload {
    let _ = p;
    Payload::parse(bytes).unwrap()
}

#[test]
fn convoy_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let o = oracle(&name);
        let got = convoy::read(&load(&raw)).unwrap_or_else(|e| panic!("{name}: {e}"));
        if o["convoy"].is_null() {
            assert!(got.is_none(), "{name}: oracle has no convoy");
            continue;
        }
        let c = got.unwrap_or_else(|| panic!("{name}: no convoy"));
        let want = o["convoy"]["slots"].as_array().unwrap();
        assert_eq!(
            c.at as u64,
            o["convoy"]["at"].as_u64().unwrap(),
            "{name} at"
        );
        assert_eq!(c.slots.len(), want.len(), "{name} slot count");
        for (i, (s, w)) in c.slots.iter().zip(want).enumerate() {
            assert_eq!(u64::from(s.qty), w[0].as_u64().unwrap(), "{name} #{i} qty");
            match &s.item {
                None => assert!(w[1].is_null(), "{name} #{i}"),
                Some(it) => {
                    assert_eq!(u64::from(it.id), w[1].as_u64().unwrap(), "{name} #{i} id");
                    let hex: String = it
                        .extra
                        .map(|e| e.iter().map(|b| format!("{b:02x}")).collect())
                        .unwrap_or_default();
                    assert_eq!(hex, w[2].as_str().unwrap(), "{name} #{i} extra");
                }
            }
        }
    }
}

#[test]
fn convoy_set_quantity() {
    let Some((p, mut c)) = auto() else { return };
    let i = c
        .slots
        .iter()
        .position(|s| s.qty > 0 && s.qty < 60000)
        .unwrap();
    let before = c.clone();
    c.slots[i].qty += 5;
    let q = reload(&p, convoy::write(&p, &c).unwrap());
    let after = convoy::read(&q).unwrap().unwrap();
    assert_eq!(after.slots.len(), before.slots.len());
    for (k, (a, b)) in after.slots.iter().zip(&before.slots).enumerate() {
        if k == i {
            assert_eq!(a.qty, b.qty + 5);
            assert_eq!(a.item, b.item);
        } else {
            assert_eq!(a, b, "slot {k}");
        }
    }
    assert_eq!(p.bytes.len(), q.bytes.len());
}

#[test]
fn convoy_fill_empty_slot_grows() {
    let Some((p, mut c)) = auto() else { return };
    let n = c.slots.len();
    let i = c.slots.iter().position(|s| s.qty == 0).unwrap();
    let id = c.slots.iter().find_map(|s| s.item.as_ref()).unwrap().id;
    let units_before = units::list(&p).unwrap();
    c.slots[i] = Slot {
        qty: 3,
        item: Some(units::Item {
            id,
            extra: None,
            magic: false,
        }),
    };
    let q = reload(&p, convoy::write(&p, &c).unwrap());
    let after = convoy::read(&q).unwrap().unwrap();
    assert_eq!(after.slots.len(), n);
    assert_eq!(after.slots[i], c.slots[i]);
    // bodies are padded to a multiple of 4
    let grew = q.bytes.len() - p.bytes.len();
    assert!((4..=8).contains(&grew) && grew.is_multiple_of(4));
    let ua = units::list(&q).unwrap();
    assert_eq!(ua.len(), units_before.len());
    for (a, b) in ua.iter().zip(&units_before) {
        let (mut a, mut b) = (a.clone(), b.clone());
        (a.start, a.end, b.start, b.end) = (0, 0, 0, 0);
        assert_eq!(a, b);
    }
    assert_eq!(q.blocks.len(), p.blocks.len());
}

#[test]
fn convoy_clear_slot_shrinks() {
    let Some((p, mut c)) = auto() else { return };
    let i = c.slots.iter().position(|s| s.qty > 0).unwrap();
    let was = if c.slots[i].item.as_ref().unwrap().extra.is_some() {
        13
    } else {
        5
    };
    c.slots[i] = Slot { qty: 0, item: None };
    let q = reload(&p, convoy::write(&p, &c).unwrap());
    let after = convoy::read(&q).unwrap().unwrap();
    assert_eq!(after.slots, c.slots);
    let shrank = p.bytes.len() - q.bytes.len();
    assert!((was - 1..=was + 3).contains(&shrank) && shrank.is_multiple_of(4));
}

#[test]
fn convoy_rejects_resize() {
    let Some((p, mut c)) = auto() else { return };
    c.slots.pop();
    assert!(matches!(convoy::write(&p, &c), Err(SaveError::Rejected(_))));
}
