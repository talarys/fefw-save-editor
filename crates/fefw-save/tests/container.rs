mod common;
use common::fixture_slots;
use fefw_save::container::SlotFile;
use fefw_save::error::SaveError;
use fefw_save::hash::{fnv1_32, id_hash};

#[test]
fn hash_known_values() {
    assert_eq!(fnv1_32(b""), 0x811C9DC5);
    assert_eq!(fnv1_32(b"UnitPool"), 0x69c819e9);
    assert_eq!(id_hash("PID_イシュマール"), 0x99408c08);
}

#[test]
fn reads_every_fixture() {
    for (name, raw) in fixture_slots() {
        let slot = SlotFile::read(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!slot.payload.is_empty(), "{name}");
    }
}

#[test]
fn round_trip_payload() {
    for (name, raw) in fixture_slots() {
        let slot = SlotFile::read(&raw).unwrap();
        let again =
            SlotFile::read(&slot.to_bytes().unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(again.payload, slot.payload, "{name}");
    }
}

#[test]
fn rejects_damage() {
    let slots = fixture_slots();
    let Some((_, auto)) = slots.iter().find(|(n, _)| n == "Auto") else {
        return;
    };
    assert!(SlotFile::read(&auto[..0x200]).is_err());

    let mut flipped = auto.clone();
    flipped[0x50] ^= 0xFF;
    assert!(matches!(
        SlotFile::read(&flipped),
        Err(SaveError::Checksum { .. })
    ));

    let mut tail = auto.clone();
    let last = tail.len() - 1;
    tail[last] ^= 0xFF;
    assert!(SlotFile::read(&tail).is_err());

    assert!(matches!(SlotFile::read(b"hello"), Err(SaveError::NotASave)));
}

#[test]
fn hashed_payload_is_what_is_written() {
    for (name, raw) in fixture_slots() {
        let f = SlotFile::read(&raw).unwrap();
        // an unedited save already carries correct embedded hashes
        assert_eq!(f.hashed_payload(), f.payload, "{name}");
        let back = SlotFile::read(&f.to_bytes().unwrap()).unwrap();
        assert_eq!(back.payload, f.hashed_payload(), "{name}");
    }
}

#[test]
fn oversized_decompression_is_refused() {
    // a valid slot whose payload is a few hundred MiB of zeros compresses to almost nothing
    let f = SlotFile {
        header: SlotFile::read(&fixture_slots().first().map(|s| s.1.clone()).unwrap_or_default())
            .map(|f| f.header)
            .unwrap_or([0u8; 0x100]),
        payload: vec![0u8; 300 << 20],
    };
    let raw = f.to_bytes().unwrap();
    assert!(raw.len() < 1 << 20);
    assert!(matches!(
        SlotFile::read(&raw),
        Err(SaveError::Corrupt(_))
    ));
}
