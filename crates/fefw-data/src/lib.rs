//! Name tables for Fire Emblem: Fortune's Weave save ids, built from the game dump.
pub mod base;
pub mod cache;
pub mod error;
pub mod flags;
pub mod mods;
pub mod msbt;
pub mod names;
pub mod raw;
pub mod sources;
pub mod supports;
pub mod table;
pub mod tables;

pub use error::{DataError, Result};
pub use names::{Category, Names, Origin};
pub use sources::Sources;
pub use supports::{PointOrder, SupportNames};
pub use tables::{ItemInfo, Label};
