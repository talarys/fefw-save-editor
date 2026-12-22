//! The block table at the end of a decompressed payload.
use crate::bytes::{get_u32, ptr_of};
use crate::error::{Result, SaveError};
use crate::hash::fnv1_32;

pub const BLOCK_NAMES: [&str; 20] = [
    "Header",
    "GameSound",
    "GameSchedule",
    "GameUserData",
    "HubData",
    "GmapSpotMgr",
    "GmapTroopMgr",
    "GameGmapData",
    "GameRestartData",
    "SubquestData",
    "SideStoryData",
    "Calendar",
    "RecommendData",
    "Random",
    "UnitPool",
    "RidePool",
    "LegionPool",
    "Transporter",
    "HubSeq",
    "Data",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub hash: u32,
    /// Where the (hash, pointer) pair sits in the block table.
    pub table_at: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct Payload {
    pub bytes: Vec<u8>,
    pub version: u8,
    /// Sorted by `start` (stable for equal starts).
    pub blocks: Vec<Block>,
}

impl Payload {
    pub fn parse(bytes: Vec<u8>) -> Result<Payload> {
        let n = bytes.len();
        if n < 12 {
            return Err(SaveError::Corrupt("payload too small".into()));
        }
        let ver = get_u32(&bytes, 0)?;
        let table = ptr_of(ver);
        if table <= 0 || table >= n as i64 {
            return Err(SaveError::Corrupt("no block table".into()));
        }
        let mut blocks = Vec::new();
        let mut i = table as usize;
        while i + 8 <= n {
            let nh = get_u32(&bytes, i)?;
            let start = ptr_of(get_u32(&bytes, i + 4)?);
            if !(4 <= start && start < n as i64 - 4) {
                i += 8;
                continue;
            }
            let start = start as usize;
            let end = ptr_of(get_u32(&bytes, start)?);
            if !((start as i64) < end && end <= n as i64) {
                i += 8;
                continue;
            }
            let name = BLOCK_NAMES
                .iter()
                .find(|b| fnv1_32(b.as_bytes()) == nh)
                .map_or_else(|| format!("#{nh:08X}"), |b| (*b).to_string());
            blocks.push(Block {
                name,
                hash: nh,
                table_at: i,
                start,
                end: end as usize,
            });
            i += 8;
        }
        if blocks.is_empty() {
            return Err(SaveError::Corrupt("empty block table".into()));
        }
        blocks.sort_by_key(|b| b.start);
        Ok(Payload {
            bytes,
            version: (ver >> 24) as u8,
            blocks,
        })
    }

    pub fn block(&self, name: &str) -> Option<&Block> {
        self.blocks.iter().find(|b| b.name == name)
    }
}
