#![allow(dead_code)]
use fefw_data::Sources;

/// The user's dump (`FEFW_INI`, `FEFW_ROMFS`, or the default ini of this PC), or `None`
/// (with a skip note) when it is not available.
pub fn dump() -> Option<Sources> {
    let found = Sources::find(Some(std::path::Path::new(
        r"S:\Recomps\Fire Emblem Fortune's Weave\fefw.ini",
    )));
    if found.is_none() {
        println!("skip: no dump (set FEFW_INI)");
    }
    found
}

/// A string cell for `tiny_table` rows: the text and a NUL.
pub fn str_cell(s: &str) -> Vec<u8> {
    let mut v = s.as_bytes().to_vec();
    v.push(0);
    v
}

/// A little-endian integer cell of `size` bytes.
pub fn int_cell(n: u64, size: usize) -> Vec<u8> {
    n.to_le_bytes()[..size].to_vec()
}

/// A minimal valid table. `fields` are `(name, type, size)` laid out from offset 32 in order.
/// Each row is `(key, cells)`: the cells of its fields concatenated in field order, where a
/// field of type `string` takes a NUL-terminated string (`str_cell`) and any other field takes
/// exactly its size in bytes (`int_cell`).
pub fn tiny_table(fields: &[(&str, &str, usize)], rows: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut offsets = Vec::new();
    let mut at = 32usize;
    for f in fields {
        offsets.push(at);
        at += f.2;
    }
    let record_size = (at + 7) & !7;
    let strings_at = 32 + fields.len() * 32 + rows.len() * record_size;
    let mut pool: Vec<u8> = Vec::new();
    let add = |s: &[u8], pool: &mut Vec<u8>| -> u64 {
        let ptr = (strings_at - 32 + pool.len()) as u64;
        pool.extend_from_slice(s);
        pool.push(0);
        ptr
    };
    let mut out = vec![0u8; 32];
    for (f, off) in fields.iter().zip(&offsets) {
        let n = add(f.0.as_bytes(), &mut pool);
        let t = add(f.1.as_bytes(), &mut pool);
        let mut d = vec![0u8; 32];
        d[0..8].copy_from_slice(&n.to_le_bytes());
        d[8..16].copy_from_slice(&t.to_le_bytes());
        d[24..28].copy_from_slice(&(f.2 as i32).to_le_bytes());
        d[28..32].copy_from_slice(&(*off as i32).to_le_bytes());
        out.extend_from_slice(&d);
    }
    for (i, (key, cells)) in rows.iter().enumerate() {
        let mut rec = vec![0u8; record_size];
        let k = add(key.as_bytes(), &mut pool);
        rec[8..16].copy_from_slice(&k.to_le_bytes());
        rec[16..18].copy_from_slice(&(i as u16).to_le_bytes());
        let mut c = 0usize;
        for (f, off) in fields.iter().zip(&offsets) {
            if f.1 == "string" {
                let end = cells[c..].iter().position(|&b| b == 0).unwrap() + c;
                let p = add(&cells[c..end], &mut pool);
                rec[*off..*off + 8].copy_from_slice(&p.to_le_bytes());
                c = end + 1;
            } else {
                rec[*off..*off + f.2].copy_from_slice(&cells[c..c + f.2]);
                c += f.2;
            }
        }
        out.extend_from_slice(&rec);
    }
    assert_eq!(out.len(), strings_at);
    out.extend_from_slice(&pool);
    out
}

pub fn msbt_section(magic: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut s = magic.to_vec();
    s.extend((body.len() as u32).to_le_bytes());
    s.extend([0u8; 8]);
    s.extend_from_slice(body);
    while !s.len().is_multiple_of(16) {
        s.push(0xAB);
    }
    s
}

fn build_msbt(entries: &[(&str, &str)], utf16: bool) -> Vec<u8> {
    let texts: Vec<Vec<u8>> = entries
        .iter()
        .map(|(_, t)| {
            if utf16 {
                t.encode_utf16()
                    .chain([0u16])
                    .flat_map(u16::to_le_bytes)
                    .collect()
            } else {
                let mut v = t.as_bytes().to_vec();
                v.push(0);
                v
            }
        })
        .collect();
    let mut txt = (texts.len() as u32).to_le_bytes().to_vec();
    let mut off = 4 + texts.len() * 4;
    for t in &texts {
        txt.extend((off as u32).to_le_bytes());
        off += t.len();
    }
    for t in &texts {
        txt.extend_from_slice(t);
    }
    // two buckets: label i goes to bucket i % 2
    let mut buckets: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
    let mut counts = [0u32; 2];
    for (i, (name, _)) in entries.iter().enumerate() {
        let b = &mut buckets[i % 2];
        b.push(name.len() as u8);
        b.extend_from_slice(name.as_bytes());
        b.extend((i as u32).to_le_bytes());
        counts[i % 2] += 1;
    }
    let mut lbl = 2u32.to_le_bytes().to_vec();
    let first = 4 + 16;
    lbl.extend(counts[0].to_le_bytes());
    lbl.extend((first as u32).to_le_bytes());
    lbl.extend(counts[1].to_le_bytes());
    lbl.extend(((first + buckets[0].len()) as u32).to_le_bytes());
    lbl.extend_from_slice(&buckets[0]);
    lbl.extend_from_slice(&buckets[1]);
    let mut out = b"MsgStdBn".to_vec();
    out.extend([0xFF, 0xFE, 0, 0, u8::from(utf16), 3, 2, 0, 0, 0]);
    out.extend([0u8; 4]); // file size, patched below
    out.resize(0x20, 0);
    out.extend(msbt_section(b"LBL1", &lbl));
    out.extend(msbt_section(b"TXT2", &txt));
    let len = out.len() as u32;
    out[0x12..0x16].copy_from_slice(&len.to_le_bytes());
    out
}

/// A minimal valid UTF-8 message file with the given `(label, text)` entries. Tags can be
/// written as control characters in the text: `\u{e}` group(2) type(2) size(2) params.
pub fn tiny_msbt(entries: &[(&str, &str)]) -> Vec<u8> {
    build_msbt(entries, false)
}

/// The same file in UTF-16 (tag fields are one unit each).
pub fn tiny_msbt_utf16(entries: &[(&str, &str)]) -> Vec<u8> {
    build_msbt(entries, true)
}

/// Two different keys `<prefix><n>` with the same `id_hash` (brute force, about 80k tries).
pub fn colliding_keys(prefix: &str) -> (String, String) {
    let mut seen: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for n in 0..2_000_000u32 {
        let id = fefw_save::hash::id_hash(&format!("{prefix}{n}"));
        if let Some(&first) = seen.get(&id) {
            return (format!("{prefix}{first}"), format!("{prefix}{n}"));
        }
        seen.insert(id, n);
    }
    panic!("no collision found");
}
