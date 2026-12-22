mod common;
use common::{fixture_slots, oracle};
use fefw_save::blocks::Payload;
use fefw_save::container::SlotFile;
use fefw_save::error::SaveError;
use fefw_save::tree::Tree;

fn payload_of(raw: &[u8]) -> Vec<u8> {
    SlotFile::read(raw).unwrap().payload
}

#[test]
fn blocks_match_oracle() {
    for (name, raw) in fixture_slots() {
        let o = oracle(&name);
        let p = Payload::parse(payload_of(&raw)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            p.version as u64,
            o["version"].as_u64().unwrap(),
            "{name} version"
        );
        let want = o["blocks"].as_array().unwrap();
        assert_eq!(p.blocks.len(), want.len(), "{name} block count");
        for (b, w) in p.blocks.iter().zip(want) {
            assert_eq!(b.name, w["name"].as_str().unwrap(), "{name}");
            assert_eq!(
                b.hash as u64,
                w["hash"].as_u64().unwrap(),
                "{name} {}",
                b.name
            );
            assert_eq!(
                b.start as u64,
                w["start"].as_u64().unwrap(),
                "{name} {}",
                b.name
            );
            assert_eq!(
                b.end as u64,
                w["end"].as_u64().unwrap(),
                "{name} {}",
                b.name
            );
        }
        assert!(p.block("UnitPool").is_some(), "{name}");
        assert!(p.block("Nope").is_none());
    }
}

#[test]
fn tree_matches_oracle() {
    for (name, raw) in fixture_slots() {
        let o = oracle(&name);
        let payload = payload_of(&raw);
        let t = Tree::read(&payload).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            t.nodes.len() as u64,
            o["tree_nodes"].as_u64().unwrap(),
            "{name} nodes"
        );
        assert_eq!(
            t.refs.len() as u64,
            o["tree_refs"].as_u64().unwrap(),
            "{name} refs"
        );
        for (i, n) in t.nodes.iter().enumerate() {
            assert_eq!(
                t.node_at(n.start).map(|j| t.nodes[j].start),
                Some(n.start),
                "{name} {i}"
            );
        }
    }
}

/// The first unit's item section (start, end) found through the +72 pointer chain.
fn item_section(name: &str, payload: &[u8]) -> Option<(usize, usize)> {
    let o = oracle(name);
    let unit = o["units"].get(0)?["start"].as_u64()? as usize;
    let u32_at = |at: usize| u32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
    let ptr = |at: usize| (u32_at(at) & 0xFFFFFF) as usize - 32;
    let sec = ptr(unit + 72) + 8;
    Some((sec, ptr(sec)))
}

#[test]
fn splice_noop_is_identity() {
    for (name, raw) in fixture_slots() {
        let payload = payload_of(&raw);
        let t = Tree::read(&payload).unwrap();
        let Some((sec, end)) = item_section(&name, &payload) else {
            continue;
        };
        let owner = t.node_at(sec).expect("section node");
        let out = t
            .splice(owner, sec + 4, end - sec - 4, &payload[sec + 4..end])
            .unwrap();
        assert_eq!(out, payload, "{name}");
        let out = t.replace_content(sec, &payload[sec + 4..end]).unwrap();
        assert_eq!(out, payload, "{name} replace_content");
    }
}

#[test]
fn splice_grow_then_shrink() {
    for (name, raw) in fixture_slots() {
        let payload = payload_of(&raw);
        let t = Tree::read(&payload).unwrap();
        let Some((sec, end)) = item_section(&name, &payload) else {
            continue;
        };
        let owner = t.node_at(sec).unwrap();
        let grown = t.splice(owner, end, 0, &[0; 4]).unwrap();
        assert_eq!(grown.len(), payload.len() + 4, "{name}");
        let t2 = Tree::read(&grown).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(t2.nodes.len(), t.nodes.len(), "{name}");
        let owner2 = t2.node_at(sec).unwrap();
        let back = t2.splice(owner2, end, 4, &[]).unwrap();
        assert_eq!(back, payload, "{name}");
    }
}

#[test]
fn splice_rejects_cut() {
    let slots = fixture_slots();
    let Some((name, raw)) = slots.iter().find(|(n, _)| n == "Auto") else {
        return;
    };
    let payload = payload_of(raw);
    let t = Tree::read(&payload).unwrap();
    let (sec, end) = item_section(name, &payload).unwrap();
    let owner = t.node_at(sec).unwrap();
    // not a multiple of 4
    assert!(t.splice(owner, end, 0, &[0; 3]).is_err());
    // outside the object's content
    assert!(matches!(
        t.splice(owner, sec, 4, &[0; 4]),
        Err(SaveError::Rejected(_))
    ));
    // a range that cuts through a child object: the unit holds its sections
    let unit = oracle(name)["units"][0]["start"].as_u64().unwrap() as usize;
    let un = t.node_at(unit).unwrap();
    let sec2 = t.nodes[owner].end; // the next section starts here
    let r = t.splice(un, sec + 8, sec2 - sec, &[]);
    assert!(matches!(r, Err(SaveError::Rejected(_))), "{r:?}");
    // an object that holds others cannot have its content replaced
    assert!(t.replace_content(unit, &[0; 4]).is_err());
}

#[test]
fn reading_the_largest_fixture_is_fast() {
    let slots = fixture_slots();
    let Some((_, raw)) = slots.iter().max_by_key(|(_, r)| r.len()) else {
        return;
    };
    let payload = payload_of(raw);
    let start = std::time::Instant::now();
    Tree::read(&payload).unwrap();
    let took = start.elapsed();
    eprintln!("Tree::read of {} bytes: {took:?}", payload.len());
    #[cfg(not(debug_assertions))]
    assert!(took.as_millis() < 100, "{took:?}");
}

#[test]
fn deeply_nested_slot_parses_on_a_small_stack() {
    let Some((name, raw)) = fixture_slots().into_iter().find(|(n, _)| n == "Manual1") else {
        return;
    };
    let payload = payload_of(&raw);
    let h = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || Tree::read(&payload).map(|t| t.nodes.len()))
        .unwrap();
    let n = h
        .join()
        .unwrap_or_else(|_| panic!("{name}: overflowed"))
        .unwrap();
    assert!(n > 0);
}
