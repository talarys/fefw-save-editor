mod common;
use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::player::{self, Settings, Wallet};

fn load(raw: &[u8]) -> (SlotFile, Payload) {
    let s = SlotFile::read(raw).unwrap();
    let p = Payload::parse(s.payload.clone()).unwrap();
    (s, p)
}

#[test]
fn route_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let (_, p) = load(&raw);
        let want = &oracle(&name)["route"];
        let r = player::route(&p).unwrap();
        let got = [r.code, r.part, r.chapter].map(u64::from);
        let w: Vec<u64> = want
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        assert_eq!(got.to_vec(), w, "{name}");
    }
}

#[test]
fn settings_match_oracle() {
    for (name, raw) in fixture_slots() {
        let (_, p) = load(&raw);
        let s = player::settings(&p).unwrap();
        let w: Vec<u64> = oracle(&name)["settings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap())
            .collect();
        // oracle order: playthrough, difficulty, mode
        assert_eq!(
            [s.playthrough, s.difficulty, s.mode]
                .map(u64::from)
                .to_vec(),
            w,
            "{name}"
        );
    }
}

#[test]
fn wallet_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let (_, p) = load(&raw);
        let w = player::wallet(&p).unwrap();
        let o = &oracle(&name)["player"];
        assert_eq!(u64::from(w.gold), o["gold"].as_u64().unwrap(), "{name}");
        assert_eq!(u64::from(w.renown), o["renown"].as_u64().unwrap(), "{name}");
        assert_eq!(u64::from(w.karma), o["karma"].as_u64().unwrap(), "{name}");
    }
}

#[test]
fn set_wallet_round_trip() {
    for (name, raw) in fixture_slots() {
        if name != "Auto" {
            continue;
        }
        let (slot, mut p) = load(&raw);
        let before = player::wallet(&p).unwrap();
        player::set_wallet(
            &mut p,
            Wallet {
                gold: 123456,
                ..before
            },
        )
        .unwrap();
        let out = SlotFile {
            header: slot.header,
            payload: p.bytes.clone(),
        }
        .to_bytes()
        .unwrap();
        let (_, q) = load(&out);
        let after = player::wallet(&q).unwrap();
        assert_eq!(after.gold, 123456);
        assert_eq!((after.renown, after.karma), (before.renown, before.karma));
        let diff = slot
            .payload
            .iter()
            .zip(&q.bytes)
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(slot.payload.len(), q.bytes.len());
        assert!(diff <= 4 && diff > 0, "{diff} bytes differ");
    }
}

#[test]
fn set_settings_round_trip() {
    for (name, raw) in fixture_slots() {
        let (slot, mut p) = load(&raw);
        let cur = player::settings(&p).unwrap();
        let new = Settings {
            difficulty: (cur.difficulty + 1) % 3,
            mode: 1 - cur.mode.min(1),
            ..cur
        };
        player::set_settings(&mut p, new).unwrap();
        let out = SlotFile {
            header: slot.header,
            payload: p.bytes.clone(),
        }
        .to_bytes()
        .unwrap();
        let (_, q) = load(&out);
        assert_eq!(player::settings(&q).unwrap(), new, "{name}");
        let again = SlotFile::read(&out).unwrap();
        assert_eq!(again.header[0x26], new.mode, "{name}");
        assert_eq!(again.header[0x27], new.difficulty, "{name}");
        for at in player::settings_offsets(&q).unwrap() {
            assert_eq!(
                (q.bytes[at], q.bytes[at + 1]),
                (new.mode, new.difficulty),
                "{name} @{at}"
            );
        }
        assert!(
            player::set_settings(
                &mut p,
                Settings {
                    playthrough: cur.playthrough + 1,
                    ..new
                }
            )
            .is_err()
        );
    }
}

#[test]
fn settings_offsets_include_header_and_user_data() {
    for (name, raw) in fixture_slots() {
        let (_, p) = load(&raw);
        let offs = player::settings_offsets(&p).unwrap();
        assert!(offs.contains(&14), "{name}");
        eprintln!("{name}: settings offsets {offs:?}");
    }
}
