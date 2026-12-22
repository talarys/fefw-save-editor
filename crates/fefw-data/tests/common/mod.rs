#![allow(dead_code)]
use fefw_data::Sources;

/// The user's dump, or `None` (with a skip note) when it is not available.
pub fn dump() -> Option<Sources> {
    let found = Sources::find();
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
