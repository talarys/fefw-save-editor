//! Bounds-checked little-endian reads and writes on byte slices.
use crate::error::{Result, SaveError};

fn oob(at: usize, len: usize) -> SaveError {
    SaveError::Corrupt(format!(
        "read of {len} bytes at 0x{at:X} is outside the data"
    ))
}

fn get<const N: usize>(b: &[u8], at: usize) -> Result<[u8; N]> {
    at.checked_add(N)
        .and_then(|end| b.get(at..end))
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| oob(at, N))
}

fn put<const N: usize>(b: &mut [u8], at: usize, v: [u8; N]) -> Result<()> {
    let slot = at
        .checked_add(N)
        .and_then(|end| b.get_mut(at..end))
        .ok_or_else(|| oob(at, N))?;
    slot.copy_from_slice(&v);
    Ok(())
}

pub fn get_u8(b: &[u8], at: usize) -> Result<u8> {
    b.get(at).copied().ok_or_else(|| oob(at, 1))
}
pub fn get_u16(b: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(get(b, at)?))
}
pub fn get_u32(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(get(b, at)?))
}
pub fn get_i16(b: &[u8], at: usize) -> Result<i16> {
    Ok(i16::from_le_bytes(get(b, at)?))
}
pub fn get_i32(b: &[u8], at: usize) -> Result<i32> {
    Ok(i32::from_le_bytes(get(b, at)?))
}

pub fn put_u8(b: &mut [u8], at: usize, v: u8) -> Result<()> {
    *b.get_mut(at).ok_or_else(|| oob(at, 1))? = v;
    Ok(())
}
pub fn put_u16(b: &mut [u8], at: usize, v: u16) -> Result<()> {
    put(b, at, v.to_le_bytes())
}
pub fn put_u32(b: &mut [u8], at: usize, v: u32) -> Result<()> {
    put(b, at, v.to_le_bytes())
}
pub fn put_i16(b: &mut [u8], at: usize, v: i16) -> Result<()> {
    put(b, at, v.to_le_bytes())
}
pub fn put_i32(b: &mut [u8], at: usize, v: i32) -> Result<()> {
    put(b, at, v.to_le_bytes())
}

/// Pointer target of a stored value: low 24 bits minus 32 (may be negative).
pub fn ptr_of(v: u32) -> i64 {
    i64::from(v & 0xFF_FFFF) - 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_bounds() {
        let mut b = [0u8; 6];
        put_u32(&mut b, 2, 0xAABBCCDD).unwrap();
        assert_eq!(get_u32(&b, 2).unwrap(), 0xAABBCCDD);
        assert_eq!(get_u16(&b, 2).unwrap(), 0xCCDD);
        put_i16(&mut b, 0, -2).unwrap();
        assert_eq!(get_i16(&b, 0).unwrap(), -2);
        assert!(get_u32(&b, 3).is_err());
        assert!(get_u8(&b, 6).is_err());
        assert!(put_i32(&mut b, usize::MAX, 1).is_err());
        assert!(get_u16(&b, usize::MAX).is_err());
    }
}
