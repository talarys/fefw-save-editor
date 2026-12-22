//! Name tables for Fire Emblem: Fortune's Weave save ids, built from the game dump.
pub mod error;
pub mod msbt;
pub mod sources;
pub mod table;

pub use error::{DataError, Result};
pub use sources::Sources;
