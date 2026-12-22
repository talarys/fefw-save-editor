//! Reader for the game's `GameData/*.bin` tables (first sheet only).
use crate::error::{DataError, Result};

const HEADER: usize = 32;
const DESCRIPTOR: usize = 32;
/// Hard stop so a bad file cannot make the field list or row list endless.
const MAX_FIELDS: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub size: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub key: String,
    pub index: u16,
    /// Byte offset of the record in the file.
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub fields: Vec<Field>,
    pub record_size: usize,
    pub rows: Vec<Row>,
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let end = at.checked_add(8)?;
    Some(u64::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    let end = at.checked_add(4)?;
    Some(i32::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    Some(u16::from_le_bytes(bytes.get(at..end)?.try_into().ok()?))
}

/// NUL-terminated string at `ptr` (relative to the 32-byte header).
fn cstr(bytes: &[u8], ptr: u64) -> Option<String> {
    let start = usize::try_from(ptr).ok()?.checked_add(HEADER)?;
    let tail = bytes.get(start..)?;
    let len = tail.iter().position(|&b| b == 0)?;
    Some(String::from_utf8_lossy(&tail[..len]).into_owned())
}

impl Table {
    pub fn read(bytes: &[u8]) -> Result<Table> {
        let bad = |detail: &str| DataError::malformed("table", detail);
        if bytes.len() < HEADER {
            return Err(bad("shorter than the header"));
        }
        let mut fields = Vec::new();
        let mut at = HEADER;
        while fields.len() < MAX_FIELDS {
            let (Some(name), Some(ty), Some(size), Some(offset)) = (
                u64_at(bytes, at),
                u64_at(bytes, at + 8),
                i32_at(bytes, at + 24),
                i32_at(bytes, at + 28),
            ) else {
                break;
            };
            if name == 0 || ty == 0 || !(1..=4096).contains(&size) || offset < 0 {
                break;
            }
            let (Some(name), Some(ty)) = (cstr(bytes, name), cstr(bytes, ty)) else {
                break;
            };
            fields.push(Field {
                name,
                ty,
                size: size as usize,
                offset: offset as usize,
            });
            at += DESCRIPTOR;
        }
        if fields.is_empty() {
            return Err(bad("no field descriptors"));
        }
        let end = fields.iter().map(|f| f.offset + f.size).max().unwrap_or(0);
        let record_size = (end + 7) & !7;
        let mut rows = Vec::new();
        while let Some(record_end) = at.checked_add(record_size) {
            if record_end > bytes.len() || u64_at(bytes, at) != Some(0) {
                break;
            }
            let (Some(key_ptr), Some(index)) = (u64_at(bytes, at + 8), u16_at(bytes, at + 16))
            else {
                break;
            };
            if usize::from(index) != rows.len() {
                break;
            }
            let Some(key) = cstr(bytes, key_ptr) else {
                break;
            };
            rows.push(Row { key, index, at });
            at = record_end;
        }
        Ok(Table {
            fields,
            record_size,
            rows,
        })
    }

    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }

    fn cell<'a>(&self, bytes: &'a [u8], row: &Row, field: &str) -> Option<(&Field, &'a [u8])> {
        let f = self.fields.get(self.field_index(field)?)?;
        let start = row.at.checked_add(f.offset)?;
        let end = start.checked_add(f.size)?;
        Some((f, bytes.get(start..end)?))
    }

    /// The string a `string` field points at; `None` for a null pointer or a bad one.
    pub fn str_field(&self, bytes: &[u8], row: &Row, field: &str) -> Option<String> {
        let (f, cell) = self.cell(bytes, row, field)?;
        if f.ty != "string" || f.size < 8 {
            return None;
        }
        let ptr = u64::from_le_bytes(cell.get(..8)?.try_into().ok()?);
        if ptr == 0 {
            return None;
        }
        cstr(bytes, ptr)
    }

    /// An integer field of size 1, 2, 4 or 8; signed when the type starts with `s` or `i`.
    pub fn int_field(&self, bytes: &[u8], row: &Row, field: &str) -> Option<i64> {
        let (f, cell) = self.cell(bytes, row, field)?;
        let signed = f.ty.starts_with('s') || f.ty.starts_with('i');
        Some(match (cell.len(), signed) {
            (1, false) => i64::from(cell[0]),
            (1, true) => i64::from(cell[0] as i8),
            (2, false) => i64::from(u16::from_le_bytes(cell.try_into().ok()?)),
            (2, true) => i64::from(i16::from_le_bytes(cell.try_into().ok()?)),
            (4, false) => i64::from(u32::from_le_bytes(cell.try_into().ok()?)),
            (4, true) => i64::from(i32::from_le_bytes(cell.try_into().ok()?)),
            (8, false) => u64::from_le_bytes(cell.try_into().ok()?) as i64,
            (8, true) => i64::from_le_bytes(cell.try_into().ok()?),
            _ => return None,
        })
    }
}
