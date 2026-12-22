/// FNV-1 (multiply, then xor), 32 bit.
pub fn fnv1_32(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in data {
        h = h.wrapping_mul(0x0100_0193) ^ u32::from(b);
    }
    h
}

/// FNV-1 (multiply, then xor), 64 bit.
pub fn fnv1_64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in data {
        h = h.wrapping_mul(0x0000_0100_0000_01B3) ^ u64::from(b);
    }
    h
}

/// Id hash used by the game: low 32 bits of the 64-bit hash of the UTF-8 text.
pub fn id_hash(key: &str) -> u32 {
    (fnv1_64(key.as_bytes()) & 0xFFFF_FFFF) as u32
}
