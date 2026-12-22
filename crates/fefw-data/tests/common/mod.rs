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
